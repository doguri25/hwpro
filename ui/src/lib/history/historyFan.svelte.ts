// 기록 부채 상태(M3g). 탭마다 하나(`DocsStore`가 docId로 들고 있다). 순수 상태 + 백엔드 호출만, DOM은 그리지 않는다.
import { SvelteMap } from 'svelte/reactivity';
import { BackendError, type AppBackend } from '../backend';
import type { DocId, HistoryDiff, HistoryEntry, HistoryRestored } from '../protocol';
import { sanitizeSvg } from '../view/sanitize';
import { prefixSvgIds } from '../view/svgIds';
import { fanWindow } from './fanLayout';
import { HISTORY_TEXT, timeLabel } from './historyText';

/**
 * 부채가 위쪽에 알리는 것. `restored`는 돌아간 뒤의 알림(위쪽이 `되돌리기` 단추를 단다),
 * `text`는 글만(되돌린 뒤, 목록을 못 받음 등).
 */
export type FanNotice = { kind: 'restored'; text: string; undo: true } | { kind: 'text'; text: string };

export type FanKey = 'ArrowLeft' | 'ArrowRight' | 'ArrowUp' | 'ArrowDown' | 'Home' | 'End';

/** 화면 쪽이 창 너비를 알기 전의 펼친 장수(`visible`). */
export const DEFAULT_VISIBLE = 7;

export class HistoryFan {
  readonly docId: DocId;

  /** 펼쳐졌는가(목록을 기다리는 동안도 true). */
  open = $state(false);
  /** 목록을 기다리는 중. */
  loading = $state(false);
  /** 새것부터, 끝이 0번(받은 그대로). 접히면 비운다. */
  entries = $state<HistoryEntry[]>([]);
  /** 글쇠 초점이 있는 모습 번호(옮기기만으로는 고르지 않는다). 빈 목록이면 null. */
  focus = $state<number | null>(null);
  /** 고른 모습 번호(견주기·돌아가기의 대상). */
  selected = $state<number | null>(null);
  /** 고른 모습과 지금 문서의 견주기 답. 견주는 중·읽을 수 없음이면 null. */
  diff = $state<HistoryDiff | null>(null);
  diffState = $state<'idle' | 'busy' | 'unreadable'>('idle');
  /** 모습 번호 → 정리한 SVG 글(`sanitizeSvg`를 거친 것), 또는 읽을 수 없음. 오지 않은 것은 없다. */
  thumbs = new SvelteMap<number, string | 'unreadable'>();
  /** 모습 번호 → 그 축소 그림이 그린 쪽(0부터). 지금 쪽이 넘쳐 마지막 쪽을 그렸으면 그 번호. */
  thumbPage = new SvelteMap<number, number>();
  /** 축소 그림을 받는 중(한 번에 하나). */
  thumbsBusy = $state(false);
  /** 펼친 부채에 그리는 장수(창 크기). 화면이 `visibleCount(창 너비)`로 정한다. */
  visible = $state(DEFAULT_VISIBLE);
  /** 마지막 돌아가기(되돌리기 단추·Ctrl+Z가 `before`로 돌아간다). 편집이 생기면 지운다. */
  lastRestore = $state<{ before: number; atMs: number } | null>(null);

  /** 목록이 왔고 비었다(`아직 지난 모습이 없습니다.`). */
  readonly empty = $derived(this.open && !this.loading && this.entries.length === 0);
  /** 초점의 목록 차례. 없으면 -1. */
  readonly focusIndex = $derived(this.focus === null ? -1 : this.entries.findIndex((e) => e.version === this.focus));
  /** 지금 그릴 창(목록 차례, 양 끝 포함). */
  readonly window = $derived(fanWindow(this.entries.length, Math.max(0, this.focusIndex), this.visible));

  private backend: AppBackend;
  private page: () => number;
  private onNotice: (n: FanNotice) => void;
  private now: () => number;
  /** 펼칠 때마다 는다. 접힌 뒤 늦게 온 답(목록·축소 그림)을 버리는 데 쓴다. */
  private gen = 0;
  /** 고를 때마다 는다. 앞서 고른 것의 늦은 견주기 답을 버린다. */
  private diffGen = 0;
  /** 이번에 펼친 동안 축소 그림을 묻다 실패한(읽을 수 없음 말고) 모습. 다시 묻지 않는다. */
  private thumbFailed = new Set<number>();
  /** 모습 번호 → 쪽 수(쪽 그림 답에서 안다). */
  private pageCounts = new Map<number, number>();

  constructor(
    backend: AppBackend,
    docId: DocId,
    opts: { page: () => number; onNotice: (n: FanNotice) => void; now?: () => number },
  ) {
    this.backend = backend;
    this.docId = docId;
    this.page = opts.page;
    this.onNotice = opts.onNotice;
    this.now = opts.now ?? (() => Date.now());
  }

  /** 목록을 받아 펼치고 가장 최근 모습에 초점을 둔다. 축소 그림 줄을 시작한다. 목록을 못 받으면 접고 알린다. */
  openFan = async (): Promise<void> => {
    const gen = this.reset();
    this.open = true;
    this.loading = true;
    let entries: HistoryEntry[];
    try {
      entries = (await this.backend.historyList(this.docId)).entries;
    } catch (e) {
      if (gen !== this.gen) return;
      this.reset();
      this.onNotice({ kind: 'text', text: messageOf(e) });
      return;
    }
    if (gen !== this.gen) return;
    this.entries = entries;
    this.focus = entries[0]?.version ?? null;
    this.loading = false;
    this.pumpThumbs();
  };

  /** 접는다: 상태를 비우고, 펼쳐져 있었으면 `history_close`로 미리 보기를 내린다. 실패는 삼킨다. */
  close = async (): Promise<void> => {
    const was = this.open;
    this.reset();
    if (!was) return;
    try {
      await this.backend.historyClose(this.docId);
    } catch {
      // 내릴 것이 없을 뿐이다(문서가 이미 닫혔다 등).
    }
  };

  /** 모습 하나를 고른다(초점도 옮긴다). 견주기를 묻고, 그 사이 다른 것을 고르면 앞 답은 버린다. */
  select = async (version: number): Promise<void> => {
    const entry = this.entries.find((e) => e.version === version);
    if (!this.open || !entry) return;
    const gen = ++this.diffGen;
    this.focus = version;
    this.selected = version;
    this.diff = null;
    this.pumpThumbs();
    if (!entry.readable) {
      this.diffState = 'unreadable';
      return;
    }
    this.diffState = 'busy';
    try {
      const d = await this.backend.historyDiff(this.docId, version);
      if (gen !== this.diffGen) return;
      this.diff = d;
      this.diffState = 'idle';
    } catch (e) {
      if (gen !== this.diffGen) return;
      if (e instanceof BackendError && e.code === 'HISTORY_UNREADABLE') {
        this.diffState = 'unreadable';
        this.thumbs.set(version, 'unreadable');
        return;
      }
      this.diffState = 'idle';
      this.onNotice({ kind: 'text', text: messageOf(e) });
    }
  };

  /** 글쇠로 초점을 옮긴다: ←·↑ 더 최근, →·↓ 더 옛것, Home 가장 최근, End 받은 그대로. 끝에서 멈춘다. */
  move = (key: FanKey): void => {
    const n = this.entries.length;
    if (!this.open || n === 0) return;
    const i = Math.max(0, this.focusIndex);
    let j = i;
    if (key === 'ArrowLeft' || key === 'ArrowUp') j = i - 1;
    else if (key === 'ArrowRight' || key === 'ArrowDown') j = i + 1;
    else if (key === 'Home') j = 0;
    else if (key === 'End') j = n - 1;
    j = Math.max(0, Math.min(n - 1, j));
    this.focus = this.entries[j].version;
    this.pumpThumbs();
  };

  /** 고른 모습으로 돌아간다. 고른 것이 없거나 지금 파일과 같은 모습(`current`)이면 null. 실패는 던진다(부채는 열린 채). */
  restoreSelected = async (): Promise<HistoryRestored | null> => {
    const v = this.selected;
    if (v === null) return null;
    const entry = this.entries.find((e) => e.version === v);
    if (!entry || entry.current) return null;
    return this.restoreTo(v);
  };

  /** 마지막 돌아가기를 되돌린다(`lastRestore.before`로 돌아간다). 없으면 null. 실패는 던진다. */
  undoRestore = async (): Promise<HistoryRestored | null> => {
    const last = this.lastRestore;
    if (!last) return null;
    const r = await this.go(last.before);
    this.lastRestore = null;
    this.onNotice({ kind: 'text', text: HISTORY_TEXT.restored(this.label(last.before, r.targetAtMs)) });
    return r;
  };

  /**
   * 그 모습으로 돌아간다(부채가 접혀 있어도 된다). 성공하면 접고 `lastRestore`를 두고 알린다(되돌리기 단추).
   * 요약 갱신은 부른 쪽(`DocsStore.restoreTo`)이 한다. 실패는 던진다(상태 그대로).
   */
  restoreTo = async (version: number): Promise<HistoryRestored> => {
    const r = await this.go(version);
    this.lastRestore = { before: r.before, atMs: r.targetAtMs };
    this.onNotice({ kind: 'restored', text: HISTORY_TEXT.restored(this.label(version, r.targetAtMs)), undo: true });
    return r;
  };

  /** 문서를 파일에서 다시 열었다: 되돌리기 거리를 지우고 펼친 목록은 접는다. */
  reloaded = (): void => {
    this.lastRestore = null;
    void this.close();
  };

  /** 편집이 생겼다: 되돌리기 거리를 지운다. */
  edited = (): void => {
    this.lastRestore = null;
  };

  private async go(version: number): Promise<HistoryRestored> {
    const r = await this.backend.historyRestore(this.docId, version);
    // 다시 연 문서의 모습 목록이 바뀌었다: 펼쳐져 있었으면 접는다(미리 보기도 내린다).
    await this.close();
    return r;
  }

  /** 알림에 쓰는 모습 이름: 0번은 `받은 그대로`, 그 밖은 시각 글. */
  private label(version: number, atMs: number): string {
    return version === 0 ? HISTORY_TEXT.originalSheet : timeLabel(atMs, this.now());
  }

  /** 상태를 비우고 진행 중인 일의 답을 버리게 한다. 새 세대 번호를 준다. */
  private reset(): number {
    this.gen++;
    this.diffGen++;
    this.open = false;
    this.loading = false;
    this.entries = [];
    this.focus = null;
    this.selected = null;
    this.diff = null;
    this.diffState = 'idle';
    this.thumbs.clear();
    this.thumbPage.clear();
    this.thumbFailed.clear();
    this.pageCounts.clear();
    this.thumbsBusy = false;
    return this.gen;
  }

  /** 창 안에서 아직 없는 축소 그림 하나(초점에 가까운 차례, 같은 거리면 더 최근 것). 없으면 null. */
  private nextThumb(): HistoryEntry | null {
    const { first, last } = this.window;
    const f = Math.max(0, this.focusIndex);
    let best: HistoryEntry | null = null;
    let bestD = Infinity;
    for (let i = first; i <= last; i++) {
      const e = this.entries[i];
      if (!e || this.thumbs.has(e.version) || this.thumbFailed.has(e.version)) continue;
      const d = Math.abs(i - f);
      if (d < bestD) {
        best = e;
        bestD = d;
      }
    }
    return best;
  }

  /** 축소 그림 줄을 돌린다(이미 돌고 있으면 아무것도 하지 않는다). 한 번에 하나씩, 접히면 멈춘다. */
  private pumpThumbs(): void {
    if (this.thumbsBusy || !this.open || this.loading) return;
    const gen = this.gen;
    const next = this.nextThumb();
    if (!next) return;
    this.thumbsBusy = true;
    void this.fetchThumb(next).then(() => {
      if (gen !== this.gen) return;
      this.thumbsBusy = false;
      this.pumpThumbs();
    });
  }

  /** 모습 하나의 축소 그림을 받는다. 지금 쪽이 그 모습 쪽 수를 넘으면 마지막 쪽을 그린다. */
  private async fetchThumb(entry: HistoryEntry): Promise<void> {
    const gen = this.gen;
    const v = entry.version;
    if (!entry.readable) {
      this.thumbs.set(v, 'unreadable');
      return;
    }
    const want = Math.max(0, Math.floor(this.page()));
    try {
      const known = this.pageCounts.get(v);
      let page = known !== undefined ? Math.min(want, known - 1) : want;
      // 핵심부가 아직 여는 중(`NOT_READY`)이면 그 자리에서 한 번만 더 묻는다.
      const ask = (n: number) =>
        this.backend.historyPageSvg(this.docId, v, n).catch((e: unknown) => {
          if (e instanceof BackendError && e.code === 'NOT_READY' && gen === this.gen) return this.backend.historyPageSvg(this.docId, v, n);
          throw e;
        });
      let res;
      try {
        res = await ask(page);
      } catch (e) {
        if (!(e instanceof BackendError && e.code === 'PAGE_OUT_OF_RANGE') || page === 0 || gen !== this.gen) throw e;
        // 쪽 수를 몰라 넘쳤다: 첫 쪽으로 쪽 수를 알고, 마지막 쪽이 첫 쪽이 아니면 그것을 다시 묻는다.
        res = await ask(0);
        if (gen !== this.gen) return;
        this.pageCounts.set(v, res.pageCount);
        page = res.pageCount - 1;
        if (page > 0) res = await ask(page);
      }
      if (gen !== this.gen) return;
      this.pageCounts.set(v, res.pageCount);
      const out = sanitizeSvg(res.svg);
      if (!out) {
        this.thumbs.set(v, 'unreadable');
        return;
      }
      // 여러 축소 그림이 한 화면에 놓여도 id가 겹치지 않게 한다.
      prefixSvgIds(out.node, `h-${String(this.docId).replace(/[^A-Za-z0-9_-]/g, '_')}-v${v}-p${res.page}-`);
      this.thumbs.set(v, out.node.outerHTML);
      this.thumbPage.set(v, res.page);
    } catch (e) {
      if (gen !== this.gen) return;
      if (e instanceof BackendError && e.code === 'HISTORY_UNREADABLE') this.thumbs.set(v, 'unreadable');
      else this.thumbFailed.add(v);
    }
  }
}

function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

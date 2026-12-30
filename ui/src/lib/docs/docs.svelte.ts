// 열린 문서(탭) 상태. 여는 중인 문서는 pollMs마다 doc_status로 묻는다.
import { AI_TEXT } from '../ai/aiText';
import { BackendError, type AppBackend } from '../backend';
import { COPY_TEXT } from '../chrome/copyText';
import { NEW_DOC_TEXT } from '../chrome/newDocText';
import { SESSION_TEXT } from './outsideText';
import { HistoryFan, type FanNotice } from '../history/historyFan.svelte';
import { HISTORY_TEXT } from '../history/historyText';
import type { ConvertReport, DocFormat, DocId, DocStatus, DocSummary, ErrorCode, HistoryRestored, NewDocFormat, NewDocInfo, PageBox, SavedCopy, SessionRestore, TabRef } from '../protocol';

export interface DocTab {
  docId: DocId;
  name: string;
  /** 문서 형식(요약에서 옮김). 형식별로 되는 일은 `docCaps`가 정한다. */
  format: DocFormat | null;
  status: DocStatus;
  /** 이 앱에서 만든 문서면 있다(요약에서 옮김, 요약을 받을 때마다 갱신). 받은 문서는 null. */
  newDoc: NewDocInfo | null;
  pages: PageBox[] | null;
  /** 문서를 다시 읽은 횟수(다시 불러오기, 원본·지난 모습으로 되돌리기). 다시 읽으면 수정 번호가 처음부터 센다. */
  load?: number;
  /** 한 번이라도 준비됐거나 지난 탭에서 되살린 문서. 아닌 것은 여는 중에 탭 목록에 적지 않는다(앱을 죽이는 문서를 다시 열지 않게). */
  proven?: boolean;
  /** 바깥에서 바뀐 파일을 다시 읽는 중: 그동안 이 탭의 글을 받지 않는다. */
  reloading?: boolean;
  /** 시킨 대로 파일이 바뀌었는지 확인하는 중: 이때도 글을 받지 않는다. `slow`면 길어져 화면에 알린다. */
  asking?: 'quick' | 'slow';
  /** 편집으로 바뀐 지금 쪽 수(편집 응답에서 온다). null이면 `pages`(문서를 연 때의 값)를 따른다. */
  livePageCount: number | null;
  /** bar: 이 탭의 입력 막대 글(탭을 바꾸면 그 탭의 글이 돌아온다). */
  /** restorePage: 다시 켜서 되살린 탭이 처음 보일 때 갈 쪽(0부터). 가고 나면 지운다. */
  view: { zoom: number | null; scrollTop: number; page: number; bar: string; restorePage?: number };
}

/**
 * 닫기 요청의 결과. `ask`면 닫지 않았다(위쪽이 닫기 확인 카드를 연다). `busy`는 이미 닫는 중이거나 그 사이 그만뒀다.
 * `late`면 하던 일이나 저장이 늦을 뿐이다: 끝난 뒤 다시 청하면 닫힐 수 있다.
 * `used`면 저장은 했지만 닫으라고 한 뒤에도 그 문서를 쓰고 있어 닫지 않았다.
 * 이름 없는 문서(M3f)의 `ask`는 `untitled: true`를 단다: `failed`면 되살리다 열지 못한 문서(버리기·취소만),
 * 아니면 고친 이름 없는 문서(이름 정하기·버리기·취소). 받은 문서의 `ask`에는 이 키가 없다.
 */
export type CloseOutcome =
  | { kind: 'closed' }
  | { kind: 'busy' }
  | { kind: 'ask'; timedOut: boolean; late?: true; used?: true }
  | { kind: 'ask'; timedOut: boolean; late?: true; untitled: true; failed: boolean };

/** 도는 닫기. `wanted`가 없으면 사용자가 시킨 것이다. `taken`: 뒤에 온 사용자의 청이 결과(`outcome`)를 받는다. */
interface CloseRun {
  wanted?: () => boolean;
  taken: boolean;
  outcome?: Promise<CloseOutcome>;
}

/**
 * 닫기가 물어보는 것. `owes`: 화면에 아직 보내지 못한 일이 있는가. `wanted`: 아직 닫으려 하는가. `used`: 닫으라고 한 뒤에도 그
 * 문서를 쓰고 있는가(닫으면 이어 치는 글이 다른 문서로 간다).
 */
export interface CloseChecks {
  owes?: () => boolean;
  wanted?: () => boolean;
  used?: () => boolean;
}

/** 지금 저장의 결과. `viewOnly`면 위쪽이 "보기만" 이유를 보인다. */
export type SaveNowOutcome = 'done' | 'viewOnly' | 'skipped';

/** 화면 쪽 고침(조합 중 글·편집 대기 줄·내려간 편집 세션)을 모두 핵심부에 보낼 때까지 기다리는 함수. */
export type Settle = () => Promise<void>;

/**
 * 저장 상태를 묻는 간격(ms). 자동 저장이 끝난 뒤 알약이 "저장됨"으로 바뀌기까지 이만큼까지 더 걸린다.
 * 자동 저장은 마지막 고침 뒤 1.5초 조용하면 시작하므로, PRD의 "마지막 글자 뒤 2초 안에 저장됨"을 지키려면 짧아야 한다.
 */
export const SAVE_POLL_MS = 250;
/** 닫으려는 문서를 계속 고치면 여기까지만 되풀이해 저장하고, 그래도 남은 일이 있으면 묻는다(ms). */
export const CLOSE_AGAIN_MS = 10_000;
/** 파일을 확인하는 것이 이만큼(ms) 길어지면 화면에 알린다. */
const ASK_SHOW_MS = 200;

export class DocsStore {
  tabs = $state<DocTab[]>([]);
  #activeId = $state<DocId | null>(null);
  /** 지금 탭. 바뀌면 앞 탭의 기록 부채를 접는다. */
  get activeId(): DocId | null {
    return this.#activeId;
  }
  set activeId(id: DocId | null) {
    const prev = this.#activeId;
    if (prev === id) return;
    this.#activeId = id;
    if (prev !== null) void this.fans.get(prev)?.close();
  }
  readonly active = $derived(this.tabs.find((t) => t.docId === this.activeId) ?? null);

  /** 닫으려고 저장을 기다리는 중인 문서(알약이 "저장하는 중…"을 보인다). */
  closingIds = $state<DocId[]>([]);
  private readonly closes = new Map<DocId, CloseRun>();

  private backend: AppBackend;
  private pollMs: number;
  private timers = new Map<DocId, ReturnType<typeof setTimeout>>();
  private off: (() => void) | null = null;
  private disposed = false;
  private askedFatal = new Set<DocId>();
  /** 저장 상태 묻기: 저장되지 않은 문서가 있을 때만 걸리는 타이머 하나. */
  private saveTimer: ReturnType<typeof setTimeout> | null = null;
  private saveMs = SAVE_POLL_MS;
  /** 편집 쪽이 알려 준 문서별 마지막 수정 번호(낡은 "저장됨" 답을 가리는 데 쓴다). 다시 열면 지운다. */
  private editedRev = new Map<DocId, number>();
  /** 보기가 본 문서별 마지막 수정 번호. 조합하는 글도 번호를 올리므로 고친 번호보다 클 수 있다. 다시 열면 지운다. */
  private seenRev = new Map<DocId, number>();
  /** 첫 찾기 결과 뒤 상태를 다시 물은 문서(탭마다 한 번). 다시 열면 지운다. */
  private findAsked = new Set<DocId>();

  /** 탭마다 기록 부채 상태(M3g). 탭을 만들 때 생기고 탭을 치울 때 접고 버린다. */
  private fans = new Map<DocId, HistoryFan>();
  /** 탭마다 마지막으로 본 `historyFailed`와 `aiOffLost`(준비된 상태에서만 바꾼다: 다시 여는 동안 내려간 것으로 치지 않는다). */
  private failed = new Map<DocId, { history: boolean; aiOff: boolean }>();

  /** 사용자에게 보일 알림 글(새 문서 만들기 실패, 되살린 수, 지난 모습 남기기나 AI 끔 적기 실패). 위쪽이 알림 줄에 보인다. */
  private onNotice: (text: string, ms?: number, docId?: DocId, tail?: boolean) => void;
  /** 기록 부채의 알림(돌아간 뒤의 `되돌리기` 단추 등). 없으면 글만 `onNotice`로 보낸다. */
  private onFanNotice: (docId: DocId, n: FanNotice) => void;
  /** 보고 있는 탭을 막 빼려 한다(그 보기가 초점을 잃기 앞이다). */
  private onLeaving: (docId: DocId) => void;
  private onReopened: (docId: DocId) => void;

  constructor(
    backend: AppBackend,
    opts: {
      pollMs?: number;
      /** `docId`: 그 문서의 일이다. `tail`: 읽기 전에 다른 답에 밀려나면 그 뒤에 이어 보인다. */
      onNotice?: (text: string, ms?: number, docId?: DocId, tail?: boolean) => void;
      onFanNotice?: (docId: DocId, n: FanNotice) => void;
      onLeaving?: (docId: DocId) => void;
      /** 같은 번호의 문서를 다시 열었다(불러오기·돌아가기·되돌리기): 그 문서에 딸린 것을 비운다. */
      onReopened?: (docId: DocId) => void;
    } = {},
  ) {
    this.backend = backend;
    this.pollMs = opts.pollMs ?? 100;
    this.onNotice = opts.onNotice ?? (() => {});
    this.onFanNotice = opts.onFanNotice ?? ((_docId, n) => this.onNotice(n.text));
    this.onLeaving = opts.onLeaving ?? (() => {});
    this.onReopened = opts.onReopened ?? (() => {});
  }

  /**
   * 처음 목록을 불러 탭을 만든다. 현재 탭은 받은 문서(`newDoc === null`) 중 마지막 것(인자로 연 문서),
   * 없으면 첫 이름 없는 문서. 되살린 이름 없는 문서(손댄 것)가 있으면 그 수를 알린다.
   */
  start = async (): Promise<void> => {
    // 이벤트를 먼저 받아 두고 목록을 불러, 그 사이에 생긴 문서를 놓치지 않는다.
    this.off = this.backend.onDocsAdded((docs) => this.add(docs));
    const list = await this.backend.docList();
    if (this.disposed) return;
    this.add(list);
    const pick = list.findLast((s) => s.newDoc === null) ?? list.find((s) => s.newDoc?.untitled);
    if (pick && this.tab(pick.docId)) this.activeId = pick.docId;
    const restored = list.filter((s) => s.newDoc?.untitled && !s.newDoc.blank).length;
    if (restored > 0) this.onNotice(NEW_DOC_TEXT.restored(restored));
    await this.restoreTabs(list);
  };

  /** 탭 목록을 적어도 되는가: 지난번 탭을 되살린 뒤부터(먼저 적으면 되살릴 목록을 덮는다). */
  private sessionReady = $state(false);
  /** 적을 탭이 한 번이라도 있었는가(켜자마자 빈 목록으로 지난 목록을 지우지 않는다). */
  private hadTabs = false;

  /**
   * 지난번에 열어 둔 탭을 연다. 탭은 그때 차례로 앞에 서고 보던 탭이 앞에 온다. 파일을 눌러 켰거나(받은 문서가 이미
   * 있다) 그 사이 탭을 바꿨으면 지금 탭을 둔다.
   */
  private async restoreTabs(list: DocSummary[]): Promise<void> {
    const before = this.activeId;
    let last: SessionRestore;
    try {
      last = await this.backend.sessionRestore();
    } catch {
      return; // 되살리지 못했으면 적지도 않는다(지난 목록을 덮지 않는다).
    }
    if (this.disposed) return;
    const own = this.activeId !== before || list.some((s) => s.newDoc === null);
    const pick = own ? this.activeId : (last.active ?? this.activeId);
    this.add(last.tabs.map((t) => t.doc));
    const rank = new Map(last.tabs.map((t, i) => [t.doc.docId, i]));
    for (const t of last.tabs) {
      const tab = this.tab(t.doc.docId);
      if (tab) tab.proven = true;
      if (tab && t.page > 0 && tab.view.page === 0) tab.view.restorePage = t.page;
    }
    this.tabs.sort((a, b) => (rank.get(a.docId) ?? rank.size) - (rank.get(b.docId) ?? rank.size));
    if (pick !== null && this.tab(pick)) this.activeId = pick;
    this.hadTabs = last.tabs.length > 0;
    if (last.waiting > 0) this.onNotice(SESSION_TEXT.waiting(last.waiting));
    this.sessionReady = true;
  }

  /**
   * 지금 적어 둘 탭 목록의 글(바뀌었는지 견주는 데도 쓴다). 아직 되살리기 전이면 빈 글. 여는 중인 탭(되살리는 중이거나 다시
   * 여는 중)이 있으면 자리 잡지 않았다고 함께 적는다. 이번에 새로 열어 아직 준비된 적 없는 문서는 넣지도 세지도 않는다. 이름을 넣어 다른 곳에 저장하면 다시 적힌다.
   */
  sessionKey(): string {
    if (!this.sessionReady) return '';
    const listed = this.tabs.filter((t) => t.status.state === 'ready' || (t.status.state === 'opening' && t.proven));
    const tabs = listed.map((t) => [t.docId, t.view.restorePage ?? t.view.page, t.name]);
    return JSON.stringify([tabs, this.activeId, !listed.some((t) => t.status.state === 'opening')]);
  }

  /** `sessionKey`의 글대로 핵심부에 적는다. 적지 못해도 알리지 않는다(다음 바뀜에 다시 적는다). */
  remember = (key: string): void => {
    if (!key) return;
    const [rows, active, settled] = JSON.parse(key) as [[DocId, number, string][], DocId | null, boolean];
    if (rows.length === 0 && !this.hadTabs) return;
    this.hadTabs = true;
    const tabs: TabRef[] = rows.map(([docId, page]) => ({ docId, page }));
    void this.backend.sessionRemember(tabs, active, settled).catch(() => {});
  };

  add = (summaries: DocSummary[]): void => {
    for (const s of summaries) {
      const known = this.tabs.some((t) => t.docId === s.docId);
      if (!known) {
        this.tabs.push({
          docId: s.docId,
          name: s.name,
          format: s.format,
          status: s.status,
          proven: s.status.state === 'ready',
          newDoc: s.newDoc,
          pages: null,
          livePageCount: null,
          view: { zoom: null, scrollTop: 0, page: 0, bar: '' },
        });
        this.fans.set(s.docId, this.makeFan(s.docId));
        this.afterStatus(s.docId);
      }
      // 새로 열렸거나, 이미 열린 같은 파일이면 그 탭을 앞으로 가져온다.
      if (!known || s.existing) this.activeId = s.docId;
    }
  };

  openDialog = async (): Promise<void> => {
    const docs = await this.backend.openDialog();
    this.add(docs);
  };

  /**
   * 빈 문서를 새 탭으로 만들어 끝에 더하고 고른다. 받은 요약은 열기와 같은 길(`add`: opening이면 묻기 → ready면 쪽)을 탄다.
   * 실패하면 탭을 만들지 않고 현재 탭도 그대로 두며, 오류 코드와 상관없이 `createFailed` 글을 알린다(던지지 않는다).
   */
  newDoc = async (format?: NewDocFormat): Promise<void> => {
    let s: DocSummary;
    try {
      s = await this.backend.docNew(format);
    } catch {
      if (!this.disposed) this.onNotice(NEW_DOC_TEXT.createFailed);
      return;
    }
    if (this.disposed) return;
    // 여는 중 요약에는 형식이 없다. 청한 형식을 바로 적어 그 사이에도 한글 문서로 여기지 않게 한다(`docCaps`).
    this.add([{ ...s, format: s.format ?? format ?? null }]);
    this.activeId = s.docId;
  };

  /**
   * 이름 없는 문서를 저장하지 않고 닫는다(`doc_discard`가 그 파일을 지운다). 성공하면 탭을 뺀다.
   * 실패하면 탭을 남기고 던진다(문서가 이미 없으면(UNKNOWN_DOC) 다른 명령처럼 탭을 치운다).
   */
  discard = async (docId: DocId): Promise<void> => {
    try {
      await this.backend.docDiscard(docId);
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
    this.removeTab(docId);
  };

  close = async (docId: DocId): Promise<void> => {
    const i = this.tabs.findIndex((t) => t.docId === docId);
    if (i < 0) return;
    this.removeTab(docId);
    try {
      await this.backend.docClose(docId);
    } catch (e) {
      if (!(e instanceof BackendError && e.code === 'UNKNOWN_DOC')) throw e;
    }
  };

  /**
   * 지금 저장(Ctrl/Cmd+S). 준비 안 된 탭이면 아무 일도 없고(`skipped`), 보기 전용이면 `viewOnly`.
   * `settle`(편집기의 조합 확정·대기 줄 비우기)을 먼저 기다린 뒤 `doc_flush`를 부르고 돌아온 요약으로 탭을 갱신한다.
   * 실패는 던진다(문서가 사라졌으면 탭을 치운다).
   */
  saveNow = async (docId: DocId, settle?: Settle): Promise<SaveNowOutcome> => {
    const t = this.tab(docId);
    if (!t || t.status.state !== 'ready') return 'skipped';
    if (!t.status.editable.editable) return 'viewOnly';
    await settle?.();
    try {
      this.applySummary(await this.backend.docFlush(docId), false);
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
    return 'done';
  };

  isClosing = (docId: DocId): boolean => this.closingIds.includes(docId);

  /**
   * 잃지 않는 닫기(알약 ×, Mod+W). 준비 안 됨·보기 전용·저장됨이면 바로 닫는다. 고치는 중·저장 중이면 조합을 확정하고
   * 지금 저장을 기다려 저장됨이면 닫는다. 저장할 곳 필요·문제(저장 뒤 그리 됐거나 처음부터)면 닫지 않고 `ask`,
   * 기다려도 아직 고치는 중·저장 중이거나 오류면 `ask{timedOut:true}`. 이미 기다리는 중인 탭이면 `busy`.
   * 이름 없는 문서(M3f): 되살리다 열지 못했으면 `ask{untitled, failed:true}`. 준비된 것은 확정·지금 저장 뒤 손대지
   * 않았으면(`blank`) 묻지 않고 닫고, 손댔으면(저장됐어도) `ask{untitled, failed:false}`.
   * 저장하는 사이에 더 친 것이 있으면(`owes`) 그것까지 보내고 저장한 뒤에 닫는다. 그 문서를 아직 쓰고 있으면(`used`) 저장만
   * 하고 `ask{used:true}`(물을 까닭이 따로 있으면 그 까닭으로 묻는다).
   */
  requestClose = async (docId: DocId, settle?: Settle, checks: CloseChecks = {}): Promise<CloseOutcome> => {
    const going = this.closes.get(docId);
    if (going) {
      if (!going.wanted || checks.wanted || !going.outcome) return { kind: 'busy' };
      // 저절로 닫던 것(`wanted`)을 사용자가 다시 닫으라고 했다: 돌던 닫기가 그 청을 이어받는다.
      going.wanted = undefined;
      going.taken = true;
      return going.outcome;
    }
    const run: CloseRun = { wanted: checks.wanted, taken: false };
    this.closes.set(docId, run);
    run.outcome = this.runClose(docId, run, settle, checks);
    try {
      const r = await run.outcome;
      return run.taken ? { kind: 'busy' } : r;
    } catch (e) {
      if (run.taken) return { kind: 'busy' };
      throw e;
    } finally {
      this.closes.delete(docId);
    }
  };

  private async runClose(docId: DocId, run: CloseRun, settle: Settle | undefined, { owes, used }: CloseChecks): Promise<CloseOutcome> {
    const t = this.tab(docId);
    if (!t) return { kind: 'closed' };
    const first = t.status;
    if (first.state === 'failed' && t.newDoc?.untitled) {
      return { kind: 'ask', timedOut: false, untitled: true, failed: true };
    }
    if (first.state !== 'ready' || !first.editable.editable) {
      await this.close(docId);
      return { kind: 'closed' };
    }

    this.closingIds.push(docId);
    let failed = false;
    let settling = true;
    let stays = false;
    try {
      const until = Date.now() + CLOSE_AGAIN_MS;
      for (;;) {
        // 편집기 줄에 남은 고침(아직 답이 오지 않은 편집)이 있을 수 있어 "저장됨"을 믿기 전에 먼저 확정·비우기를 기다린다.
        settling = true;
        await settle?.();
        settling = false;
        if (run.wanted && !run.wanted()) return { kind: 'busy' };
        const st = this.tab(docId)?.status;
        if (!st) return { kind: 'closed' };
        const untitled = this.tab(docId)?.newDoc?.untitled === true;
        if (!untitled && st.state === 'ready' && (st.save.state === 'needsLocation' || st.save.state === 'problem')) {
          return { kind: 'ask', timedOut: false };
        }
        // 화면이 아는 "저장됨"은 낡았을 수 있다(상태를 묻는 사이에 고친 경우). 닫기 전에는 늘 핵심부에 묻는다.
        // 고친 것이 없으면 `doc_flush`는 바로 답한다.
        const s = await this.backend.docFlush(docId);
        if (run.wanted && !run.wanted()) return { kind: 'busy' };
        stays = !!used?.();
        if (stays || (!owes?.() && !this.stale(s))) {
          if (!this.stale(s)) this.applySummary(s, false);
          break;
        }
        // 늘 남은 일이 있으면 늦은 것으로 치고 묻는다. 되풀이하는 사이에도 화면은 움직여야 한다.
        settling = true;
        if (Date.now() > until) throw new Error('닫기를 마치지 못했습니다');
        await new Promise((r) => setTimeout(r, 10));
      }
    } catch (e) {
      if (e instanceof BackendError && e.code === 'UNKNOWN_DOC') {
        this.removeTab(docId);
        return { kind: 'closed' };
      }
      failed = true;
    } finally {
      this.closingIds = this.closingIds.filter((x) => x !== docId);
    }
    const after = this.tab(docId);
    if (!after) return { kind: 'closed' };
    const late = settling ? { late: true as const } : {};
    if (after.newDoc?.untitled) {
      if (!failed && !stays && after.newDoc.blank) {
        await this.close(docId);
        return { kind: 'closed' };
      }
      return { kind: 'ask', timedOut: failed, ...late, untitled: true, failed: false };
    }
    const now = after.status;
    if (!failed && !stays && now.state === 'ready' && now.save.state === 'saved') {
      await this.close(docId);
      return { kind: 'closed' };
    }
    const attention = now.state === 'ready' && (now.save.state === 'needsLocation' || now.save.state === 'problem');
    if (stays && !attention) return { kind: 'ask', timedOut: false, used: true };
    // 저장이 한도까지 끝나지 않은 것도 늦을 뿐이다. 저장이 거절됐으면(`failed`) 기다려도 같다.
    return { kind: 'ask', timedOut: failed || !attention, ...(!failed && !attention ? { late: true as const } : late) };
  };

  activate = (docId: DocId): void => {
    if (this.tabs.some((t) => t.docId === docId)) this.activeId = docId;
  };

  /**
   * 쪽 하나를 그리다(또는 편집하다) 난 오류를 알린다. 엔진이 죽었다는 오류(ENGINE_PANIC·ENGINE_GONE)나 문서가 없어졌다는
   * 오류(UNKNOWN_DOC: 다시 물으면 탭이 치워진다)면 핵심부는 이미 문서를 failed로
   * 바꿨으므로 doc_status를 한 번만 다시 물어 탭 상태에 반영한다(열기 실패 카드가 뜬다). 문서당 한 번.
   * PAGE_OUT_OF_RANGE·RENDER_FAILED 같은 쪽 하나의 문제는 그 쪽에만 표시하고 여기서는 아무것도 하지 않는다.
   */
  pageError = async (docId: DocId, code: ErrorCode): Promise<void> => {
    if (code !== 'ENGINE_PANIC' && code !== 'ENGINE_GONE' && code !== 'UNKNOWN_DOC') return;
    if (this.askedFatal.has(docId) || !this.tab(docId)) return;
    this.askedFatal.add(docId);
    try {
      const s = await this.backend.docStatus(docId);
      const t = this.tab(docId);
      if (!t || this.disposed) return;
      this.take(t, s);
    } catch (e) {
      this.onError(docId, e);
    }
  };

  /**
   * 고침이 거절됐다고 알린다(문서는 그대로). NOT_EDITABLE이면 핵심부가 첫 고침에서 문서를 보기만(NOT_PRESERVABLE)으로
   * 바꿨을 수 있다: doc_status를 다시 물어 탭 상태(알약 "보기만", 편집 세션)가 따르게 한다. 다른 코드(PART_LOCKED 등)는
   * 문서 상태가 그대로라 묻지 않는다.
   */
  editRejected = async (docId: DocId, code: ErrorCode): Promise<void> => {
    if (code !== 'NOT_EDITABLE' || !this.tab(docId)) return;
    try {
      const s = await this.backend.docStatus(docId);
      const t = this.tab(docId);
      if (!t || this.disposed) return;
      this.take(t, s);
    } catch (e) {
      this.onError(docId, e);
    }
  };

  /**
   * 찾기 결과를 받았다고 알린다. 핵심부는 고칠 수 있는 문서의 첫 찾기에서 보존 기준을 만들고, 못 만들면 그때 문서를
   * 보기만으로 바꾼다(첫 고침과 같은 일). 그래서 고칠 수 있는 탭이면 탭마다 한 번 doc_status를 다시 물어 알약·편집 세션이
   * 따르게 한다. 보기만 문서는 묻지 않는다.
   */
  findSeen = async (docId: DocId): Promise<void> => {
    const t = this.tab(docId);
    if (!t || this.findAsked.has(docId) || t.status.state !== 'ready' || !t.status.editable.editable) return;
    this.findAsked.add(docId);
    try {
      const s = await this.backend.docStatus(docId);
      const now = this.tab(docId);
      if (!now || this.disposed || now.status.state !== 'ready') return;
      this.take(now, s);
    } catch (e) {
      this.onError(docId, e);
    }
  };

  /** 편집 응답이 알려 준 지금 쪽 수를 탭에 둔다(쪽 수 표시용). */
  setPageCount = (docId: DocId, count: number): void => {
    const t = this.tab(docId);
    if (t) t.livePageCount = count;
  };

  /** 편집 쪽이 문서를 고쳤다고 알린다: 저장 상태를 "고치는 중"으로 두고 저장 상태 묻기를 건다. 돌아가기를 되돌릴 거리는 지운다. */
  markEdited = (docId: DocId, revision?: number): void => {
    const t = this.tab(docId);
    if (!t || t.status.state !== 'ready') return;
    this.fans.get(docId)?.edited();
    if (revision !== undefined) this.editedRev.set(docId, Math.max(revision, this.editedRev.get(docId) ?? 0));
    if (t.status.save.state === 'saved') t.status.save = { state: 'pending' };
    this.armSavePoll();
  };

  /** 이 문서의 가장 최근 수정 번호. 다시 띄운 보기의 편집 세션이 여기서 이어 센다. */
  revisionOf = (docId: DocId): number => {
    const st = this.tab(docId)?.status;
    return Math.max(st?.state === 'ready' ? st.revision : 0, this.editedRev.get(docId) ?? 0, this.seenRev.get(docId) ?? 0);
  };

  /** 보기가 새 수정 번호를 보았다. 고쳤다는 뜻은 아니다(`markEdited`). */
  noteRevision = (docId: DocId, revision: number): void => {
    if (this.tab(docId)?.status.state === 'ready') this.seenRev.set(docId, Math.max(revision, this.seenRev.get(docId) ?? 0));
  };

  /**
   * 받은 원본으로 되돌린다. 돌아온 요약(다시 여는 중 → 준비)으로 같은 탭을 갱신한다. 실패는 던진다.
   * `settle`(화면에 남은 고침 보내기)을 먼저 기다린다: 되돌린 뒤 옛 고침이 다시 연 문서에 들어가면 안 된다.
   */
  revertOriginal = async (docId: DocId, settle?: Settle): Promise<void> => {
    await settle?.();
    try {
      this.applySummary(await this.backend.docRevertOriginal(docId), true);
      this.fans.get(docId)?.reloaded();
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /** 그 탭의 기록 부채 상태. 없는 탭이면 null. */
  fan = (docId: DocId): HistoryFan | null => this.fans.get(docId) ?? null;

  /**
   * 지난 모습으로 돌아간다. `settle`(화면에 남은 고침 보내기)을 먼저 기다린다(`revertOriginal`과 같다).
   * 성공하면 그 탭의 부채를 접고 `lastRestore`를 두며(되돌리기 단추·Ctrl+Z), 돌아온 요약(다시 여는 중 → 준비)으로 탭을 갱신한다.
   * 실패는 던진다(부채는 열린 채, 문서가 사라졌으면(UNKNOWN_DOC) 탭을 치운다).
   */
  restoreTo = async (docId: DocId, version: number, settle?: Settle): Promise<HistoryRestored> => {
    await settle?.();
    const fan = this.fans.get(docId);
    try {
      const r = fan ? await fan.restoreTo(version) : await this.backend.historyRestore(docId, version);
      this.applySummary(r.summary, true);
      return r;
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /**
   * 마지막 돌아가기를 되돌린다(그 탭 부채의 `lastRestore.before`로 돌아간다). 되돌릴 것이 없으면 null(settle도 부르지 않는다).
   * 성공하면 요약으로 탭을 갱신한다. 실패는 던진다.
   */
  undoRestore = async (docId: DocId, settle?: Settle): Promise<HistoryRestored | null> => {
    const fan = this.fans.get(docId);
    if (!fan?.lastRestore) return null;
    await settle?.();
    try {
      const r = await fan.undoRestore();
      if (r) this.applySummary(r.summary, true);
      return r;
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /**
   * "다른 곳에 저장"(이름 없는 문서는 "이름 정하기"). 선택을 취소했거나 브라우저(null)면 아무것도 하지 않고 false.
   * 저장했으면 돌아온 요약(이름·`newDoc`)으로 탭을 갱신하고 true. 실패는 던진다(탭·`newDoc`은 그대로).
   */
  saveAs = async (docId: DocId): Promise<boolean> => {
    try {
      const s = await this.backend.saveAsDialog(docId);
      if (!s) return false;
      this.applySummary(s, false);
      if (s.picturesLeft) this.onNotice(COPY_TEXT.picturesLeft(s.picturesLeft).trim(), 8000, docId);
      return true;
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /**
   * 사본으로 저장. `settle`(조합 확정·편집 줄 비우기)을 먼저 기다린다. 원본 탭은 바뀌지 않는다.
   * 취소했거나 브라우저면 null. 실패는 던진다.
   */
  saveCopy = async (docId: DocId, settle?: Settle): Promise<SavedCopy | null> => {
    try {
      await settle?.();
      return await this.backend.saveCopyDialog(docId);
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /** 다른 형식으로 바꿔 보고 달라지는 것을 준다. `settle`을 먼저 기다린다. 파일은 쓰지 않는다. 실패는 던진다. */
  convert = async (docId: DocId, to: DocFormat, settle?: Settle): Promise<ConvertReport> => {
    try {
      await settle?.();
      return await this.backend.docConvert(docId, to);
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /** 바꿔 둔 것을 저장한다. `settle`이 고침을 넣었으면 핵심부가 `CONVERT_STALE`로 막는다. */
  saveConvert = async (docId: DocId, ticket: number, settle?: Settle): Promise<SavedCopy | null> => {
    try {
      await settle?.();
      return await this.backend.saveConvertDialog(docId, ticket);
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    }
  };

  /** 저장한 사본을 새 탭으로 연다. */
  openCopy = async (copy: number): Promise<void> => {
    this.add([await this.backend.docOpenCopy(copy)]);
  };

  /** 최근 문서를 연다(이미 열려 있으면 그 탭으로). 실패는 던진다. */
  openRecent = async (id: number): Promise<void> => {
    this.add([await this.backend.recentOpen(id)]);
  };

  /**
   * 파일이 바뀌었는지 확인하는 동안(`ask`) 그 탭은 글을 받지 않는다: 그 사이 고치면 바뀐 것을 불러올 수 없게 된다. `ask`가 `reload`로
   * 이어져도 사이가 벌어지지 않고, 어느 길로 끝나든 풀린다. `ASK_SHOW_MS`를 넘기면 `onslow`를 부른다. 이미 확인하거나 읽는 중이면 아무 일도 없다.
   */
  whileAsking = async (docId: DocId, settle: Settle, ask: () => Promise<void>, onslow: () => void): Promise<void> => {
    const t = this.tab(docId);
    if (!t || t.asking || t.reloading) return;
    // `reload`와 같다: 조합 글을 확정한 바로 뒤에 막는다.
    const settled = settle();
    t.asking = 'quick';
    const slow = setTimeout(() => {
      t.asking = 'slow';
      onslow();
    }, ASK_SHOW_MS);
    try {
      await settled;
      await ask();
    } finally {
      clearTimeout(slow);
      t.asking = undefined;
    }
  };

  /**
   * 바깥에서 바뀐 파일을 다시 읽는다. `settle`(화면에 남은 고침 보내기)을 먼저 기다린다: 남은 고침이 있으면 핵심부가
   * 거절하고(RESTORE_BLOCKED), 다시 읽은 문서에 옛 고침이 들어가지 않는다. 실패는 던진다.
   * 답이 올 때까지 그 탭은 `reloading`이라 글을 받지 않는다. 이미 읽는 중이면 아무 일도 없다.
   */
  reload = async (docId: DocId, settle?: Settle): Promise<void> => {
    const t = this.tab(docId);
    if (!t || t.reloading) return;
    try {
      // `settle`은 부르는 그 자리에서 조합 글을 확정한다. 막는 것은 그 바로 뒤다(먼저 막으면 확정 글이 버려진다).
      const settled = settle?.();
      t.reloading = true;
      await settled;
      this.applySummary(await this.backend.docReload(docId), true);
      this.fans.get(docId)?.reloaded();
    } catch (e) {
      this.dropIfUnknown(docId, e);
      throw e;
    } finally {
      t.reloading = false;
    }
  };

  next = (): void => this.step(1);
  prev = (): void => this.step(-1);

  activateIndex = (i: number): void => {
    if (this.tabs.length === 0) return;
    // Ctrl+9는 늘 마지막 탭.
    const idx = i >= 8 ? this.tabs.length - 1 : Math.min(i, this.tabs.length - 1);
    this.activeId = this.tabs[Math.max(0, idx)].docId;
  };

  dispose = (): void => {
    this.disposed = true;
    this.off?.();
    this.off = null;
    for (const t of this.timers.values()) clearTimeout(t);
    this.timers.clear();
    for (const f of this.fans.values()) void f.close();
    this.fans.clear();
    if (this.saveTimer !== null) clearTimeout(this.saveTimer);
    this.saveTimer = null;
  };

  private step(d: number) {
    const n = this.tabs.length;
    if (n === 0) return;
    const i = this.tabs.findIndex((t) => t.docId === this.activeId);
    this.activeId = this.tabs[(((i < 0 ? 0 : i + d) % n) + n) % n].docId;
  }

  /** 핵심부가 화면 모르게 닫은 문서(모두 제거)의 탭을 치운다. 묻지 못하면 그대로 둔다. */
  dropClosed = async (): Promise<void> => {
    const had = this.tabs.map((t) => t.docId);
    let open: Set<DocId>;
    try {
      open = new Set((await this.backend.docList()).map((d) => d.docId));
    } catch {
      return;
    }
    for (const id of had) if (!open.has(id)) this.removeTab(id);
  };

  private removeTab(docId: DocId) {
    const i = this.tabs.findIndex((t) => t.docId === docId);
    if (i < 0) return;
    this.stopPoll(docId);
    this.editedRev.delete(docId);
    this.seenRev.delete(docId);
    this.findAsked.delete(docId);
    this.failed.delete(docId);
    // 펼친 채 닫히면 부채 상태를 버리고 미리 보기를 내린다(history_close).
    const fan = this.fans.get(docId);
    this.fans.delete(docId);
    void fan?.close();
    const wasActive = this.activeId === docId;
    if (wasActive) this.onLeaving(docId);
    this.tabs.splice(i, 1);
    if (wasActive) {
      // 오른쪽 이웃(제거 뒤 같은 자리), 없으면 왼쪽.
      this.activeId = (this.tabs[i] ?? this.tabs[i - 1])?.docId ?? null;
    }
  }

  private applySummary(s: DocSummary, reload: boolean) {
    const t = this.tab(s.docId);
    if (!t || this.disposed) return;
    t.name = s.name;
    this.take(t, s);
    if (reload) {
      t.load = (t.load ?? 0) + 1;
      t.pages = null;
      t.livePageCount = null;
      this.askedFatal.delete(s.docId);
      this.editedRev.delete(s.docId);
      this.seenRev.delete(s.docId);
      this.findAsked.delete(s.docId);
      this.onReopened(s.docId);
    }
    this.afterStatus(s.docId);
  }

  private dropIfUnknown(docId: DocId, e: unknown) {
    if (e instanceof BackendError && e.code === 'UNKNOWN_DOC') this.removeTab(docId);
  }

  private unsaved(): DocTab[] {
    return this.tabs.filter((t) => t.status.state === 'ready' && t.status.save.state !== 'saved');
  }

  /** 저장되지 않은 문서가 있고 타이머가 없으면 건다. 없으면 아무것도 하지 않는다. */
  private armSavePoll() {
    if (this.disposed || this.saveTimer !== null || this.unsaved().length === 0) return;
    this.saveTimer = setTimeout(() => void this.saveTick(), this.saveMs);
  }

  private async saveTick() {
    this.saveTimer = null;
    const targets = this.unsaved().map((t) => t.docId);
    await Promise.all(
      targets.map(async (docId) => {
        try {
          const s = await this.backend.docStatus(docId);
          const t = this.tab(docId);
          if (!t || this.disposed) return;
          // 여는 중 폴링과 겹치지 않게, 준비된 문서의 상태만 이 길로 받는다.
          if (t.status.state !== 'ready') return;
          // 묻는 사이에 더 고쳤으면 이 "저장됨"은 앞선 수정 번호의 것이다. 받으면 알약이 거짓으로 "저장됨"이 되고
          // 묻기도 멈춘다. 버리고 다음 묻기를 기다린다.
          if (!this.stale(s)) this.take(t, s);
        } catch (e) {
          this.onError(docId, e);
        }
      }),
    );
    this.armSavePoll();
  }

  /** 이 "저장됨"이 더 고치기 전의 것인가. */
  private stale(s: DocSummary): boolean {
    return s.status.state === 'ready' && s.status.save.state === 'saved' && s.status.revision < (this.editedRev.get(s.docId) ?? 0);
  }

  private stopPoll(docId: DocId) {
    const t = this.timers.get(docId);
    if (t !== undefined) clearTimeout(t);
    this.timers.delete(docId);
  }

  /**
   * 받은 요약의 상태와 새 문서 표시(`blank`는 고칠 때마다 바뀐다)를 탭에 옮긴다.
   * 지난 모습 남기기 실패(`historyFailed`)와 AI 끔 적기 실패(`aiOffLost`)가 false에서 true로 오르는 때 한 번 알린다(내려갔다 다시 오르면 또).
   */
  private take(t: DocTab, s: DocSummary) {
    t.status = s.status;
    t.newDoc = s.newDoc;
    if (s.format !== null) t.format = s.format;
    if (s.status.state !== 'ready') return;
    t.proven = true;
    const was = this.failed.get(t.docId);
    const now = { history: s.status.historyFailed, aiOff: s.status.aiOffLost };
    this.failed.set(t.docId, now);
    if (this.disposed) return;
    if (now.history && !was?.history) this.onNotice(HISTORY_TEXT.saveFailed, undefined, t.docId);
    // 알림은 한 자리라 나중 것이 남는다. 글이 나갈 수 있게 되는 일이 먼저다.
    if (now.aiOff && !was?.aiOff) this.onNotice(AI_TEXT.offLost, 8000, t.docId, true);
  }

  private makeFan(docId: DocId): HistoryFan {
    return new HistoryFan(this.backend, docId, {
      page: () => this.tab(docId)?.view.page ?? 0,
      onNotice: (n) => {
        if (!this.disposed) this.onFanNotice(docId, n);
      },
    });
  }

  private tab(docId: DocId): DocTab | undefined {
    return this.tabs.find((t) => t.docId === docId);
  }

  /** 지금 상태에 맞게 폴링을 걸거나 쪽 정보를 가져온다. */
  private afterStatus(docId: DocId) {
    const t = this.tab(docId);
    if (!t || this.disposed) return;
    this.armSavePoll();
    if (t.status.state === 'opening') {
      this.stopPoll(docId);
      this.timers.set(docId, setTimeout(() => void this.poll(docId), this.pollMs));
    } else if (t.status.state === 'ready') {
      if (!t.pages) void this.loadPages(docId);
    }
  }

  private async poll(docId: DocId) {
    this.timers.delete(docId);
    try {
      const s = await this.backend.docStatus(docId);
      const t = this.tab(docId);
      if (!t || this.disposed) return;
      this.take(t, s);
      this.afterStatus(docId);
    } catch (e) {
      this.onError(docId, e);
    }
  }

  /**
   * 형식은 문서가 다 열려야 알려진다(여는 중의 요약은 null). 준비가 되면 목록에서 한 번 알아 와 탭에 옮긴다.
   * 쪽 그림이 뜨기 전에 알아 두므로, 형식별로 되는 일(`docCaps`)은 글을 고칠 수 있게 되기 전에 정해져 있다. 실패해도 조용히 둔다(한글 문서와 같게 본다).
   */
  private async learnFormat(docId: DocId) {
    try {
      const s = (await this.backend.docList()).find((x) => x.docId === docId);
      const t = this.tab(docId);
      if (t && s && s.format !== null) t.format = s.format;
    } catch {
      // 목록을 못 받아도 쪽 보기는 이어 간다.
    }
  }

  private async loadPages(docId: DocId) {
    if (this.tab(docId)?.format === null) await this.learnFormat(docId);
    try {
      const info = await this.backend.docPages(docId);
      const t = this.tab(docId);
      if (t) {
        t.pages = info.pages;
        t.livePageCount = null;
      }
    } catch (e) {
      this.onError(docId, e);
    }
  }

  private onError(docId: DocId, e: unknown) {
    if (e instanceof BackendError && e.code === 'UNKNOWN_DOC') {
      this.removeTab(docId);
      return;
    }
    const t = this.tab(docId);
    if (t && e instanceof BackendError) t.status = { state: 'failed', error: { code: e.code, message: e.message } };
  }
}

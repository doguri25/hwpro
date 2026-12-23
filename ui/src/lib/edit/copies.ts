// 앱 전체의 복사 차례. 클립보드는 하나뿐인데 늦은 복사는 문서마다의 편집 줄에서 끝난다. 그래서 늦게 끝난 앞 복사가 뒤 복사를 덮지
// 않게 하고, 어느 문서에서 붙이든 쓰는 중인 복사를 기다리게 한다. 그 사이 다른 프로그램에서 복사했으면 그것이 가장 새 것이다.
// 클립보드 글은 기록에 남기지 않는다(마지막 것만 메모리에 둔다).
import { clipChanges } from '../native';
import type { LastCopy } from '../table/cellClip';
import { inTime } from './clipboard';

export const COPIES_TEXT = { notReady: '앞서 복사한 글이 아직 준비되지 않아 붙이지 않았습니다. 잠시 뒤 다시 붙여 주세요.' } as const;

/** 사건 안에서 쓴 글이 운영체제 클립보드에 닿기까지. */
const LANDS_MS = 50;

/** 이 앱이 마지막으로 클립보드에 쓴 것. */
let last: LastCopy | null = null;
/** 붙여넣기가 마지막으로 본 클립보드의 글. */
let seen = '';
/** 지금까지 시작한 복사의 수. 시작한 차례가 그 복사의 번호다. */
let started = 0;
/** 클립보드에 쓴 복사 가운데 가장 늦게 시작한 것의 번호. */
let written = 0;
/** 이 번호까지의 복사는 밖에서 복사한 글보다 옛것이다: 붙이지도 쓰지도 않는다. */
let outdated = 0;
/** 쓰는 중인 마지막 쓰기(거절돼도 풀린다). */
let putting: Promise<void> | null = null;
/** 아직 다 쓰지 못한 복사(시작한 차례대로). */
let waiting: Pending[] = [];

/** 클립보드가 밖에서 바뀐 횟수. 셀 수 없으면 null. */
const count = (): Promise<number | null> => clipChanges().catch(() => null);
// 맥은 이 앱의 쓰기도 센다. 그래서 이 앱이 쓴 뒤에는 그때의 횟수부터 견준다.
/** 늦은 복사가 쓴 뒤의 횟수. `order`는 복사를 시작한 때와 견주는 차례. */
let ours: { count: Promise<number | null>; order: number } | null = null;
let order = 0;
function wrote(done: Promise<void>): void {
  ours = { count: done.then(count, count), order: ++order };
}
/** 사건 안에서 쓴 글이 클립보드에 닿는 중이면 닿을 때 풀린다. */
let landing: Promise<void> | null = null;

export const lastCopy = (): LastCopy | null => last;

/** 복사 사건 안에서 곧바로 썼다. */
export function noteCopy(text: string, cells: boolean): void {
  written = ++started;
  last = { text, cells };
  const land: Promise<void> = new Promise<void>((r) => setTimeout(r, LANDS_MS)).then(() => void (landing === land && (landing = null)));
  landing = land;
}

/** 앱 안 입력칸이나 카드의 글을 복사·잘라냈다(브라우저가 쓴다). 종이의 복사는 제 길에서 차례에 든다. */
export function noteFieldCopy(e: ClipboardEvent): void {
  if (e.defaultPrevented) return;
  const el = e.target;
  let text = '';
  if (el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && el.type !== 'password')) text = el.value.slice(el.selectionStart ?? 0, el.selectionEnd ?? 0);
  else if (!(el instanceof HTMLInputElement)) text = document.getSelection()?.toString() ?? '';
  if (text !== '') noteCopy(text, false);
}

/** 쓰는 중인 복사 하나를 기다리는 붙여넣기들이 함께 보는 것. */
interface Pending {
  copy: LateCopy;
  /** 읽은 글. 고른 것이 없었거나 그 문서를 닫았으면 null이다. */
  text: Promise<string | null>;
  /** 붙여넣기의 제 차례에 기다리는 글. 한도는 처음 기다린 때부터 한 번만 잰다. 넘었거나 `giveUp`을 부르면 던진다. */
  take(): Promise<string | null>;
  giveUp(): void;
  /** 시작한 뒤 창이 초점을 잃었다. */
  away: boolean;
}

/** 편집 줄에서 제 차례를 기다려 쓰는 복사 하나. 복사를 시킨 때 만든다. */
export class LateCopy {
  readonly turn = ++started;
  private readonly order = ++order;
  private readonly from: Promise<number | null>;

  constructor(private readonly put: (text: string) => Promise<void>) {
    const now = count();
    this.from = landing ? now.then(async (n) => (n === null ? null : (await landing, count()))) : now;
  }

  /** `now`(지금 물은 횟수)까지 밖에서 클립보드가 바뀌었는가. 셀 수 없으면 null. */
  async changed(now: Promise<number | null>): Promise<boolean | null> {
    // 쓰는 중인 것이 있으면 견줄 횟수가 물은 것보다 클 수 있다: 늘었을 때만 밖에서 바뀐 것이다.
    const base = ours && ours.order > this.order ? ours.count : this.from;
    const [from, to] = [await base, await now];
    return from === null || to === null ? null : to > from;
  }

  /**
   * 클립보드에 쓴다. 더 늦게 시작한 복사가 이미 썼거나 그 사이 밖에서 복사했으면 쓰지 않는다. 한도까지 쓰지 못하면 던진다.
   */
  readonly write = async (text: string, cells = false): Promise<void> => {
    for (;;) {
      const was = ours;
      const changed = await this.changed(count());
      // 묻는 사이에 이 앱이 썼으면 다시 묻는다.
      if (was !== ours) continue;
      if (changed) outdated = Math.max(outdated, this.turn);
      return this.writeNow(text, cells);
    }
  };

  /** 밖에서 바뀌었는지 묻지 않고 쓴다(방금 시킨 복사). */
  async writeNow(text: string, cells = false): Promise<void> {
    // 더 새 복사가 쓰는 중이면 그것이 됐는지 보고 정한다: 거절됐으면 이 복사가 남아야 한다(잘라내기는 이미 지운다).
    while (this.turn < written) {
      if (!putting) return;
      await putting;
    }
    if (this.turn <= outdated) return;
    const was = { written, last };
    written = this.turn;
    last = { text, cells };
    const put = this.put(text);
    const done = inTime(put);
    const over: Promise<void> = done
      .then(
        () => {},
        () => {
          if (written === this.turn) ({ written, last } = was);
        },
      )
      .finally(() => {
        if (putting === over) putting = null;
      });
    putting = over;
    wrote(over);
    // 운영체제가 늦게 써서 그 사이의 더 새 복사를 덮었으면 그것을 다시 쓴다.
    void put.then(() => {
      if (this.turn < written && last) wrote(this.put(last.text));
    }).catch(() => {});
    await done.finally(() => this.leave());
  }

  /**
   * 붙여넣기가 기다릴 글(`text`: 쓰기 전에 풀리고, 고른 것이 없으면 null)과 이 복사의 끝을 알린다. `gone`은 그 문서를 닫으면
   * 풀린다: 답이 없는 문서를 닫았으면 그 복사를 더 기다리지 않는다.
   */
  follow<T>(text: Promise<string | null>, done: Promise<T>, gone: Promise<void> = new Promise(() => {})): Promise<T> {
    const got = Promise.race([text, gone.then(() => null)]);
    let giveUp = () => {};
    const over = new Promise<never>((_, reject) => (giveUp = () => reject(new Error(COPIES_TEXT.notReady))));
    over.catch(() => {});
    let limit: Promise<string | null> | null = null;
    // 글이 이미 왔으면 한도가 지났어도 그 글이다.
    const take = () => Promise.race([got, (limit ??= inTime(Promise.race([got, over])))]);
    waiting.push({ copy: this, text: got, take, giveUp, away: false });
    const leave = () => this.leave();
    done.then(leave, leave);
    return done;
  }

  private leave(): void {
    waiting = waiting.filter((p) => p.copy !== this);
  }
}

if (typeof window !== 'undefined') window.addEventListener('blur', () => waiting.forEach((p) => (p.away = true)));

/** 쓰는 중인 복사를 붙여넣기가 더 기다리지 않게 한다: 뒤에 친 글이 갇힌 채 앱이 끝나지 않게(DocViews). 복사는 이어진다. */
export function stopWaiting(): void {
  for (const p of waiting) p.giveUp();
}

/** 편집 줄을 거치지 않는 복사(받아 적은 글, 요약). */
export const copyText = (text: string): Promise<void> => new LateCopy((t) => navigator.clipboard.writeText(t)).writeNow(text);

/**
 * 쓰는 중인 앞선 복사가 있으면(다른 문서의 것도) 그 글을 붙여넣기의 제 차례에 얻는 함수, 없으면 null이다(클립보드에 있는 것이 맞다).
 * `board`는 클립보드에 있는 글(사건의 글이나 읽는 함수)이다. 앞선 복사에 고른 것이 없었거나 그 뒤 밖에서 복사했으면 그 글이 맞다:
 * 사건이면 null(부른 쪽이 사건의 것을 쓴다), 읽는 함수면 읽은 글을 준다. 한도까지 오지 않으면 `late`를 부르고 빈 글을 준다:
 * 다른 문서의 긴 일 때문에 이 문서까지 멈추지 않게. 같은 문서의 복사는 줄에서 앞서므로 제 차례에는 이미 와 있다.
 */
export function copyInFlight(late: () => void, board: string | (() => Promise<string | null>)): (() => Promise<string | null>) | null {
  const ahead = waiting.filter((p) => p.copy.turn >= written && p.copy.turn > outdated).reverse();
  if (ahead.length === 0) return null;
  const known = { last: last?.text, seen };
  const now = count();
  let reading: Promise<string | null> | null = null;
  const read = () => (typeof board === 'string' ? Promise.resolve(board) : (reading ??= board()));
  /** 그 복사를 시작한 뒤 밖에서 새로 복사했는가. 셀 수 없으면, 창을 떠난 적이 있고 클립보드의 글이 처음 보는 것일 때 그렇게 본다. */
  const newer = async (p: Pending) => {
    const changed = await p.copy.changed(now);
    if (changed !== null) return changed;
    if (!p.away) return false;
    const t = await read();
    return !!t && t !== known.last && t !== known.seen;
  };
  // 밖에서 복사했는지는 붙이기를 누른 지금의 일로 정한다. 새 것부터 본다.
  const checks = ahead.map((p) => ({ p, newer: newer(p).catch(() => false) }));
  return async () => {
    try {
      for (const { p, newer } of checks) {
        if (await newer) {
          outdated = Math.max(outdated, p.copy.turn);
          break;
        }
        const t = await p.take();
        if (t !== null) return t;
      }
    } catch {
      late();
      return '';
    }
    return typeof board === 'string' ? null : read();
  };
}

/** 붙여넣기가 클립보드의 글을 보았다. */
export function sawClipboard(text: string): void {
  seen = text;
}

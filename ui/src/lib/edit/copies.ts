// 앱 전체의 복사 차례. 클립보드는 하나뿐인데 늦은 복사는 문서마다의 편집 줄에서 끝난다. 그래서 늦게 끝난 앞 복사가 뒤 복사를 덮지
// 않게 하고, 어느 문서에서 붙이든 쓰는 중인 복사를 기다리게 한다. 클립보드 글은 기록에 남기지 않는다(마지막 것만 메모리에 둔다).
import type { LastCopy } from '../table/cellClip';
import { inTime } from './clipboard';

export const COPIES_TEXT = { notReady: '앞서 복사한 글이 아직 준비되지 않아 붙이지 않았습니다. 잠시 뒤 다시 붙여 주세요.' } as const;

/** 이 앱이 마지막으로 클립보드에 쓴 것. */
let last: LastCopy | null = null;
/** 지금까지 시작한 복사의 수. 시작한 차례가 그 복사의 번호다. */
let started = 0;
/** 클립보드에 쓴 복사 가운데 가장 늦게 시작한 것의 번호. */
let written = 0;
/** 아직 다 쓰지 못한 복사와 그 글(시작한 차례대로). `over`는 붙여넣기가 더 기다리지 않기로 하면(`giveUp`) 거절된다. */
let waiting: { turn: number; text: Promise<string | null>; over: Promise<never>; giveUp: () => void }[] = [];

export const lastCopy = (): LastCopy | null => last;

/** 복사 사건 안에서 곧바로 썼다. */
export function noteCopy(text: string, cells: boolean): void {
  written = ++started;
  last = { text, cells };
}

/** 편집 줄에서 제 차례를 기다려 쓰는 복사 하나. 복사를 시킨 때 만든다. */
export class LateCopy {
  private readonly turn = ++started;

  constructor(private readonly put: (text: string) => Promise<void>) {}

  /** 클립보드에 쓴다. 더 늦게 시작한 복사가 이미 썼으면 쓰지 않는다. 한도까지 쓰지 못하면 던진다. */
  readonly write = async (text: string, cells = false): Promise<void> => {
    if (this.turn < written) return;
    written = this.turn;
    last = { text, cells };
    const put = this.put(text);
    // 운영체제가 늦게 써서 그 사이의 더 새 복사를 덮었으면 그것을 다시 쓴다.
    void put.then(() => (this.turn < written && last ? this.put(last.text) : undefined)).catch(() => {});
    await inTime(put).finally(() => this.leave());
  };

  /**
   * 붙여넣기가 기다릴 글(`text`: 쓰기 전에 풀리고, 고른 것이 없으면 null)과 이 복사의 끝을 알린다. `gone`은 그 문서를 닫으면
   * 풀린다: 답이 없는 문서를 닫았으면 그 복사를 더 기다리지 않는다.
   */
  follow<T>(text: Promise<string | null>, done: Promise<T>, gone: Promise<void> = new Promise(() => {})): Promise<T> {
    let giveUp = () => {};
    const over = new Promise<never>((_, reject) => (giveUp = () => reject(new Error(COPIES_TEXT.notReady))));
    over.catch(() => {});
    waiting.push({ turn: this.turn, text: Promise.race([text, gone.then(() => null)]), over, giveUp });
    const leave = () => this.leave();
    done.then(leave, leave);
    return done;
  }

  private leave(): void {
    waiting = waiting.filter((c) => c.turn !== this.turn);
  }
}

/** 쓰는 중인 복사를 붙여넣기가 더 기다리지 않게 한다: 뒤에 친 글이 갇힌 채 앱이 끝나지 않게(DocViews). 복사는 이어진다. */
export function stopWaiting(): void {
  for (const c of waiting) c.giveUp();
}

/** 편집 줄을 거치지 않는 복사(받아 적은 글, 요약). */
export const copyText = (text: string): Promise<void> => new LateCopy((t) => navigator.clipboard.writeText(t)).write(text);

/**
 * 쓰는 중인 앞선 복사가 있으면(다른 문서의 것도) 그 글을 붙여넣기의 제 차례에 얻는 함수, 없으면 null이다(클립보드에 있는 것이 맞다).
 * 고른 것이 없던 복사는 건너뛰고, 모두 그랬으면 `otherwise`의 글이다. 제 차례부터 한도까지 오지 않으면 `late`를 부르고 빈 글을 준다:
 * 다른 문서의 긴 일 때문에 이 문서까지 멈추지 않게. 같은 문서의 복사는 줄에서 앞서므로 제 차례에는 이미 와 있다.
 */
export function copyInFlight(late: () => void, otherwise: () => Promise<string | null> = async () => null): (() => Promise<string | null>) | null {
  const ahead = waiting.filter((c) => c.turn >= written).reverse();
  if (ahead.length === 0) return null;
  const find = async () => {
    for (const c of ahead) {
      const t = await Promise.race([c.text, c.over]);
      if (t !== null) return t;
    }
    return otherwise();
  };
  const text = find();
  text.catch(() => {});
  return () => inTime(text).catch(() => (late(), ''));
}

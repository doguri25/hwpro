// 빛 무대의 단계 판단: 언제 그리고, 언제 쉬고, 언제 스스로 낮추는가(시계는 부르는 쪽이 넣는다).
//   full  화면 갱신마다        calm  초당 30장, 느리게        still  한 장만 남기고 멈춤
// `plain`은 캔버스를 만들지 않으므로 여기에 오지 않는다(Stage.svelte).
export type LightLevel = 'full' | 'calm' | 'still';

/** 한 장에 이보다 오래 걸리면 느린 것이다(ms). */
export const SLOW_MS = 20;
/** 평균을 내는 길이(ms). */
export const WINDOW_MS = 2000;
/** 마지막 글쇠 뒤 장수를 절반으로 하는 동안(ms). */
export const TYPING_MS = 500;

const CALM_GAP_MS = 1000 / 30;
/** 켠 직후(문서 열기·셰이더 만들기로 바쁜 동안)는 세지 않는다. */
const WARMUP_MS = 1000;
/** 한 번 멈칫한 것이 평균을 끌어올리지 않게 한 장의 몫을 자른다. */
const SAMPLE_CAP_MS = 50;
/** 50Hz 화면은 제때 그려도 한 장이 20.0ms다. 시계의 떨림으로 느리다고 보지 않게 조금 봐준다. */
const JITTER_MS = 1;
const PROBE_TICKS = 8;
const RETRY_MS = 10_000;

/**
 * 화면 갱신마다 `tick`을 부르면 이번에 그릴지 알려 주고, 느리면 단계를 낮춘다(`level`을 읽는다. 스스로 올리지는 않는다).
 *
 * 한 장의 시간은 그린 뒤 다음 화면 갱신이 오기까지로 잰다. 그리는 시간뿐 아니라 웹뷰가 캔버스를 화면에 합치는 시간도 드니,
 * 합치기가 느린 우분투 웹뷰에서도 맞는다. 대신 갱신 자체가 초당 30번인 화면(맥의 저전력 방식 등)에서는 빛 탓이 아닌데도
 * 느려 보인다. 그래서 잔잔에서 아주 멈추기 전에는 몇 번 그리지 않고 견주어, 그리지 않아도 느리면 그대로 둔다.
 */
export class Pace {
  private last: number | null = null;
  private drew = false;
  private lastDraw = -Infinity;
  private typedAt = -Infinity;
  private startedAt: number | null = null;
  private samples: { at: number; ms: number }[] = [];
  private probe: { avg: number; ticks: number; sum: number } | null = null;
  private holdUntil = -Infinity;

  constructor(public level: LightLevel) {}

  /** 단계를 새로 정한다(사용자가 고름). 재던 것은 버린다. */
  setLevel(level: LightLevel): void {
    this.level = level;
    this.rest();
  }

  /** 멈췄다(창이 가려짐·한 장만 그림). 다음 `tick`은 쉬던 시간을 세지 않는다. */
  rest(): void {
    this.last = null;
    this.drew = false;
    this.startedAt = null;
    this.samples = [];
    this.probe = null;
  }

  typed(now: number): void {
    this.typedAt = now;
  }

  tick(now: number): boolean {
    if (this.level === 'still') return false;
    this.startedAt ??= now;
    const dt = this.last === null ? null : now - this.last;
    this.last = now;
    if (this.probe) return this.probing(this.probe, now, dt);
    const typing = now >= this.typedAt && now - this.typedAt < TYPING_MS;
    // 글을 적는 동안의 느림은 글 때문일 수 있으니 세지 않는다.
    if (dt !== null && this.drew && !typing && now - this.startedAt > WARMUP_MS) this.judge(now, dt);
    this.drew = !this.probe && this.due(now, typing);
    if (this.drew) this.lastDraw = now;
    return this.drew;
  }

  private due(now: number, typing: boolean): boolean {
    // 전체에서 글을 적는 중이면 한 번 걸러 한 번 그린다.
    if (this.level === 'full') return !(typing && this.drew);
    const gap = CALM_GAP_MS * (typing ? 2 : 1);
    return now < this.lastDraw || now - this.lastDraw >= gap - 4;
  }

  private judge(now: number, dt: number): void {
    this.samples.push({ at: now, ms: Math.min(dt, SAMPLE_CAP_MS) });
    // 2초가 다 찰 때까지는 판단하지 않는다.
    if (now - this.samples[0].at < WINDOW_MS) return;
    while (this.samples.length > 1 && now - this.samples[1].at >= WINDOW_MS) this.samples.shift();
    const avg = this.samples.reduce((a, s) => a + s.ms, 0) / this.samples.length;
    if (avg <= SLOW_MS + JITTER_MS) return;
    if (this.level === 'full') {
      this.level = 'calm';
      this.samples = [];
    } else if (now >= this.holdUntil) {
      this.probe = { avg, ticks: 0, sum: 0 };
    }
  }

  private probing(p: NonNullable<typeof this.probe>, now: number, dt: number | null): boolean {
    // 첫 간격에는 앞 장의 몫이 섞여 있다.
    if (p.ticks > 0) p.sum += Math.min(dt ?? 0, SAMPLE_CAP_MS);
    if (p.ticks++ < PROBE_TICKS) return false;
    const base = p.sum / PROBE_TICKS;
    this.probe = null;
    this.samples = [];
    this.drew = false;
    if (base < p.avg * 0.8) this.level = 'still';
    else this.holdUntil = now + RETRY_MS;
    return false;
  }
}

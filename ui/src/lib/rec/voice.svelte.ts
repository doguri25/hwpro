// 녹음 중 목소리 크기(`rec_level`)를 묻는 길 하나. 빛 무대와 입력 막대의 파형이 함께 써서, 둘이 떠 있어도 초당 10번만 묻는다.
export const VOICE_EVERY_MS = 100;
/** 파형이 거슬러 보는 크기의 수(약 3초). */
export const VOICE_KEEP = 32;
const silence: readonly number[] = Array.from({ length: VOICE_KEEP }, () => 0);

export class Voice {
  /** 크기들(0~1), 새것부터. 늘 `VOICE_KEEP`개다. */
  levels = $state.raw<readonly number[]>(silence);
  /** 새것이 온 때(`now()`). */
  at = 0;

  private askedAt = -Infinity;
  private asking = false;
  private last: Promise<number> = Promise.resolve(0);

  constructor(
    private ask: () => Promise<{ level: number }>,
    private now: () => number = () => performance.now(),
  ) {}

  /** 지금 크기. 방금 물었거나 묻는 중이면 그 답을 함께 쓴다. */
  read(): Promise<number> {
    const t = this.now();
    // 두 쪽의 때가 조금 어긋나도 두 번 묻지 않게 간격을 조금 짧게 본다.
    if (this.asking || t - this.askedAt < VOICE_EVERY_MS * 0.8) return this.last;
    this.askedAt = t;
    this.asking = true;
    this.last = this.ask()
      .then((r) => Math.min(1, Math.max(0, r.level || 0)), () => 0)
      .then((v) => {
        this.asking = false;
        this.at = this.now();
        this.levels = [v, ...this.levels.slice(0, VOICE_KEEP - 1)];
        return v;
      });
    return this.last;
  }

  /** 녹음하는 동안 스스로 묻는다(빛 무대가 쉬고 있어도 파형은 움직인다). 돌려준 함수가 그친다. */
  run(): () => void {
    this.levels = silence;
    const timer = setInterval(() => {
      if (!document.hidden) void this.read();
    }, VOICE_EVERY_MS);
    return () => clearInterval(timer);
  }
}

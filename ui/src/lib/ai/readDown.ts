// 굴려 읽는 글에서 어디까지 보였는가(px). 보내는 내용 카드가 끝까지 보인 뒤에만 보내려고 쓴다.
// 위에서부터 이어서 보인 데까지만 센다: 막대를 끌어 끝으로 건너뛰면 그 사이는 보지 않은 것이다.

/** 아래에 글이 더 있을 때 아래 가장자리를 흐리는 높이. 그 안의 글은 아직 읽지 못한 것으로 친다. */
export const FADE = 40;

export class ReadDown {
  /** 여기까지 이어서 보였다. */
  low = 0;
  /** 끝까지 보였다. */
  done = false;

  reset(): void {
    this.low = 0;
    this.done = false;
  }

  /** 지금 `top`부터 `height`만큼 보인다. 글 전체는 `total`. 처음 보이는 것이 있으면 true. */
  see(top: number, height: number, total: number): boolean {
    if (this.done || top > this.low + 1) return false;
    const end = top + height >= total - 1;
    const low = end ? total : top + height - FADE;
    if (low <= this.low && !end) return false;
    this.low = Math.max(this.low, low);
    this.done = end;
    return true;
  }

  /** 줄이 다시 나뉘어 자리가 바뀌었다. `low`는 다 보인 마지막 문단의 새 끝. */
  fit(low: number): void {
    if (!this.done) this.low = low;
  }

  /** 다음에 볼 곳. 보인 데서 조금 겹쳐 이어진다. */
  next(top: number, height: number): number {
    return Math.max(0, Math.min(this.low - FADE / 2, top + height));
  }
}

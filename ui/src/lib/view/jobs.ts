// 편집 줄 밖에서 도는 일(클립보드에 쓰기, 그림 넣기, 줄의 답을 받은 뒤의 일)을 센다. 문서 보기를 내려도 되는지 볼 때 쓴다.
export class Jobs {
  private readonly running = new Set<Promise<unknown>>();
  private readonly asides = new Set<Promise<unknown>>();
  private readonly pictures = new Set<Promise<unknown>>();

  /**
   * 끝날 때까지 하는 중인 일로 친다. 받은 약속을 그대로 돌려준다. `aside`는 화면을 맞추는 일(쪽 크기 묻기, 보던 자리 지키기):
   * 못 해도 사용자가 잃는 것이 없다.
   */
  track<T>(p: Promise<T>, aside = false): Promise<T> {
    this.running.add(p);
    if (aside) this.asides.add(p);
    const end = () => {
      this.running.delete(p);
      this.asides.delete(p);
      this.pictures.delete(p);
    };
    p.then(end, end);
    return p;
  }

  /** 그림 넣기. 닫기와 끝내기는 바꾸는 중인 그림을 기다리지 않는다(넣지 못했다고 말한다). */
  trackPicture<T>(p: Promise<T>): Promise<T> {
    this.pictures.add(p);
    return this.track(p);
  }

  /** 사용자가 시킨 일이 남았다. */
  get owes(): boolean {
    return this.running.size > this.asides.size;
  }

  /** 그 가운데 닫기 전에 끝나야 하는 것이 남았다. */
  get holds(): boolean {
    return this.running.size > this.asides.size + this.pictures.size;
  }

  get quiet(): boolean {
    return this.running.size === 0;
  }

  /** 하는 중인 일이 모두 끝나면(못 한 것도) 풀린다. */
  async idle(): Promise<void> {
    while (this.running.size > 0) await Promise.allSettled(this.running);
  }
}

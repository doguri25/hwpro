// 편집 줄 밖에서 도는 일(클립보드에 쓰기, 그림 넣기, 줄의 답을 받은 뒤의 일)을 센다. 문서 보기를 내려도 되는지 볼 때 쓴다.
export class Jobs {
  private readonly running = new Set<Promise<unknown>>();

  /** 끝날 때까지 하는 중인 일로 친다. 받은 약속을 그대로 돌려준다. */
  track<T>(p: Promise<T>): Promise<T> {
    this.running.add(p);
    const end = () => void this.running.delete(p);
    p.then(end, end);
    return p;
  }

  get quiet(): boolean {
    return this.running.size === 0;
  }

  /** 하는 중인 일이 모두 끝나면(못 한 것도) 풀린다. */
  async idle(): Promise<void> {
    while (this.running.size > 0) await Promise.allSettled(this.running);
  }
}

// 최근 문서 목록(첫 화면과 `/최근`)의 상태. 경로는 오지 않는다(이름·번호·연 때만). 열기는 `DocsStore.openRecent`가 한다.
import { timeLabel } from '../history/historyText';
import type { RecentList } from '../protocol';
import { RECENT_TEXT } from './recentText';

export interface RecentBackend {
  recentList(): Promise<RecentList>;
  recentRemove(id: number): Promise<RecentList>;
  recentClear(): Promise<RecentList>;
  recentSetEnabled(enabled: boolean): Promise<RecentList>;
}

export class Recent {
  list = $state.raw<RecentList>({ enabled: true, items: [] });
  /** 읽은 때(언제 글의 기준). */
  nowMs = $state(0);

  private turn = 0;

  constructor(
    private backend: RecentBackend,
    private say: (text: string, ms?: number) => void,
    private now: () => number = () => Date.now(),
  ) {}

  /** 언제 열었는가(오늘 14:05, 어제 9:00, 3월 5일). */
  when(openedAt: number): string {
    return timeLabel(openedAt, this.nowMs);
  }

  load = (): Promise<void> => this.take(this.backend.recentList(), false);
  remove = (id: number): Promise<void> => this.take(this.backend.recentRemove(id), true);
  clear = (): Promise<void> => this.take(this.backend.recentClear(), true);
  setEnabled = (on: boolean): Promise<void> => this.take(this.backend.recentSetEnabled(on), true);

  /** 늦게 온 옛 답은 버린다. 바꾸기가 실패하면 알린다(지운 것처럼 보이지 않게). */
  private async take(answer: Promise<RecentList>, changes: boolean): Promise<void> {
    const turn = ++this.turn;
    try {
      const list = await answer;
      if (turn !== this.turn) return;
      this.nowMs = this.now();
      this.list = list;
    } catch {
      if (changes) this.say(RECENT_TEXT.failed, 6000);
    }
  }
}

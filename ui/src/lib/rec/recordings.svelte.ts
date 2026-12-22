// 지난 녹음 목록(`/녹음목록`)의 상태: 이 문서의 녹음과 다른 녹음, 두 걸음 지우기. 열기는 `RecSession.openPast`가 한다.
import { BackendError, type RecItem } from '../backend';
import { timeLabel } from '../history/historyText';
import type { DocId } from '../protocol';
import { newestFirst } from './recList';
import { REC_TEXT } from './recText';

export interface RecordingsBackend {
  recList(docId?: DocId): Promise<RecItem[]>;
  recDelete(recId: string): Promise<void>;
}

/** 언제 녹음했는가. 날짜만 남는 때(그제부터)에는 시각도 붙인다: 하루에 여러 번 녹음한 것을 가리게. */
export function recWhen(item: RecItem, nowMs: number): string {
  if (!item.startedAtMs) return REC_TEXT.panelLabel;
  const label = timeLabel(item.startedAtMs, nowMs);
  if (!label.endsWith('일')) return label;
  const at = new Date(item.startedAtMs);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${label} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

export class Recordings {
  mine = $state.raw<RecItem[]>([]);
  others = $state.raw<RecItem[]>([]);
  phase = $state<'loading' | 'ready' | 'failed'>('loading');
  /** 한 번 더 누르면 지울 녹음. */
  asking = $state<string | null>(null);
  /** 지우는 중. */
  deleting = $state(false);
  /** 목록을 읽은 때(언제 글의 기준). */
  nowMs = $state(0);

  private turn = 0;

  constructor(
    private backend: RecordingsBackend,
    private say: (text: string, ms?: number) => void,
    private now: () => number = () => Date.now(),
  ) {}

  /** 목록을 읽는다. `skip`은 지금 녹음 중인 것(아직 열 수 없어 보이지 않는다). */
  async load(docId: DocId | null, skip: string | null = null): Promise<void> {
    const turn = ++this.turn;
    const none = (): RecItem[] | null => null;
    const [mine, all] = await Promise.all([docId === null ? [] : this.backend.recList(docId).catch(none), this.backend.recList().catch(none)]);
    if (turn !== this.turn) return;
    // 모든 녹음을 못 읽어도(옛 핵심부) 이 문서의 것은 보인다. 이 문서의 것을 못 읽었으면 모두 "다른 녹음"에 보인다.
    if (all === null && (mine === null || docId === null)) {
      this.phase = 'failed';
      return;
    }
    const own = new Set((mine ?? []).map((r) => r.recId));
    this.mine = newestFirst(mine ?? []).filter((r) => r.recId !== skip);
    this.others = newestFirst(all ?? []).filter((r) => r.recId !== skip && !own.has(r.recId));
    this.nowMs = this.now();
    this.phase = 'ready';
  }

  /** 읽은 녹음의 수(못 읽었으면 0). */
  get count(): number {
    return this.phase === 'ready' ? this.mine.length + this.others.length : 0;
  }

  get empty(): boolean {
    return this.phase === 'ready' && this.count === 0;
  }

  /** 한 번 더 누른 지우기. 지웠으면 true. */
  async remove(recId: string): Promise<boolean> {
    if (this.asking !== recId || this.deleting) return false;
    this.deleting = true;
    try {
      await this.backend.recDelete(recId);
    } catch (e) {
      const code = e instanceof BackendError ? e.code : undefined;
      // 이미 없는 것이면 지운 것과 같다.
      if (code !== 'NOT_FOUND') {
        this.say(code === 'REC_BUSY' ? REC_TEXT.deleteBusy : REC_TEXT.deleteFailed, 5000);
        return false;
      }
    } finally {
      this.asking = null;
      this.deleting = false;
    }
    this.mine = this.mine.filter((r) => r.recId !== recId);
    this.others = this.others.filter((r) => r.recId !== recId);
    this.say(REC_TEXT.deleted, 3000);
    return true;
  }
}

// 기본 앱의 상태 하나를 알약과 설정 구역이 함께 본다. 규칙(물어도 되는지, 무엇을 되돌리는지)은 핵심부에 있다.
import { backend as appBackend, type AppBackend } from '../backend';
import type { DefaultsStatus } from '../protocol';

export class DefaultsSession {
  status = $state<DefaultsStatus | null>(null);
  /** 바꾸는 중(맥은 시스템의 물음에 답할 때까지). */
  busy = $state(false);
  /** 한 번도 읽지 못했다. */
  failed = $state(false);
  /** 켜거나 빼는 단추에 답이 왔다(성공이든 실패든): 더 묻지 않는다. */
  answered = $state(false);
  /** 늦게 온 옛 답이 새 상태를 덮지 않게 하는 차례 번호. */
  private turn = 0;

  constructor(private backend: AppBackend = appBackend) {}

  async load(): Promise<void> {
    const mine = ++this.turn;
    try {
      const status = await this.backend.defaultsStatus();
      if (mine !== this.turn) return;
      this.status = status;
      this.failed = false;
    } catch {
      // 알 수 없으면 묻지 않는다.
      if (mine === this.turn) this.failed = this.status === null;
    }
  }

  /** 물음을 보였다. 적지 못해도 화면은 그대로 둔다. */
  async asked(): Promise<void> {
    const mine = ++this.turn;
    try {
      const status = await this.backend.defaultsAsked();
      if (mine === this.turn) this.status = status;
    } catch {
      // 다음에 켜면 다시 묻는다.
    }
  }

  set(): Promise<boolean> {
    return this.change(() => this.backend.defaultsSet());
  }

  unset(): Promise<boolean> {
    return this.change(() => this.backend.defaultsUnset());
  }

  private async change(call: () => Promise<DefaultsStatus>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    this.turn += 1;
    try {
      this.status = await call();
      return true;
    } catch {
      // 일부만 바뀌었을 수 있다.
      await this.load();
      return false;
    } finally {
      this.busy = false;
      this.answered = true;
    }
  }
}

export const defaultsSession = new DefaultsSession();

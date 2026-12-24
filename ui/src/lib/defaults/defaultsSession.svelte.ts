// 기본 앱의 상태 하나를 알약과 설정 구역이 함께 본다. 규칙(물어도 되는지, 무엇을 되돌리는지)은 핵심부에 있다.
import { backend as appBackend, type AppBackend } from '../backend';
import type { DefaultsStatus } from '../protocol';

export class DefaultsSession {
  status = $state<DefaultsStatus | null>(null);
  /** 바꾸는 중(맥은 시스템의 물음에 답할 때까지). */
  busy = $state(false);

  constructor(private backend: AppBackend = appBackend) {}

  async load(): Promise<void> {
    try {
      this.status = await this.backend.defaultsStatus();
    } catch {
      // 알 수 없으면 묻지 않는다.
    }
  }

  /** 물음을 보였다. 적지 못해도 화면은 그대로 둔다. */
  async asked(): Promise<void> {
    try {
      this.status = await this.backend.defaultsAsked();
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
    try {
      this.status = await call();
      return true;
    } catch {
      // 일부만 바뀌었을 수 있다.
      await this.load();
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const defaultsSession = new DefaultsSession();

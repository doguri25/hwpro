// 음성 모델의 상태와 받기(설정의 "음성 모델" 구역과 녹음 패널의 카드가 함께 쓴다). 받기는 핵심부가 뒤에서 하고 바로 돌아오므로,
// 받는 중에는 상태를 잠깐마다 다시 읽는다. 앱에는 하나(`voiceModel`)뿐이라 한쪽에서 받기 시작하면 다른 쪽에도 보인다.
import { backend as appBackend, type AppBackend, type ModelStatus } from '../backend';
import { modelErrorText } from './modelText';
import { dataChanged } from './dataChanged.svelte';

export type ModelBackend = Pick<AppBackend, 'modelStatus' | 'modelDownload' | 'modelCancel' | 'modelDelete'>;

export class ModelState {
  /** 아직 묻지 않았으면 null. */
  status = $state.raw<ModelStatus | null>(null);
  /** 받기·지우기를 부르고 답을 기다린다(단추를 잠근다). */
  busy = $state(false);
  /** 없던 모델이 놓였을 때(녹음 세션이 쓴다). */
  onready: (() => void) | null = null;

  private timer: ReturnType<typeof setTimeout> | undefined;
  private gone = false;

  constructor(
    private backend: ModelBackend,
    private pollMs = 500,
  ) {}

  /** 마지막 받기가 실패한 까닭 한 줄(없으면 빈 글). */
  get errorText(): string {
    return this.status && !this.status.downloading ? modelErrorText(this.status.error) : '';
  }

  private show(s: ModelStatus): void {
    const landed = this.status !== null && !this.status.present && s.present;
    // 받기가 끝났거나 멈췄다(받다 만 것도 자리를 차지한다).
    const stopped = !!this.status?.downloading && !s.downloading;
    this.status = s;
    if (landed || stopped) dataChanged();
    clearTimeout(this.timer);
    if (s.downloading && !this.gone) this.timer = setTimeout(() => void this.refresh(), this.pollMs);
    if (landed) this.onready?.();
  }

  /** 상태를 다시 읽는다. 읽지 못하면 false. */
  async refresh(): Promise<boolean> {
    try {
      this.show(await this.backend.modelStatus());
      return true;
    } catch {
      // 받는 중에 한 번 못 읽었으면 다음에 다시 읽는다.
      if (this.status?.downloading) this.show(this.status);
      return false;
    }
  }

  /** 받기 시작한다. 시작하지 못했으면 false. */
  async download(): Promise<boolean> {
    if (this.busy || !this.status?.available || this.status.present || this.status.downloading) return true;
    this.busy = true;
    try {
      this.show(await this.backend.modelDownload());
      return true;
    } catch {
      await this.refresh();
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** 받는 중이면 그만두고, 받아 둔 모델을 지운다. 못 했으면 false. */
  async remove(): Promise<boolean> {
    if (this.busy) return true;
    this.busy = true;
    try {
      this.show(await this.backend.modelDelete());
      dataChanged();
      return true;
    } catch {
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** 받기를 멈춘다(받은 만큼은 남는다). 못 했으면 false. */
  async cancel(): Promise<boolean> {
    if (this.busy) return true;
    this.busy = true;
    try {
      this.show(await this.backend.modelCancel());
      return true;
    } catch {
      return false;
    } finally {
      this.busy = false;
    }
  }

  dispose(): void {
    this.gone = true;
    clearTimeout(this.timer);
  }
}

/** 앱이 쓰는 하나. */
export const voiceModel = new ModelState(appBackend);

// 자동 업데이트의 화면 상태 하나. 알약(chrome/UpdatePill)과 설정 구역(settings/UpdateSection)이 함께 본다.
// 상태의 주인은 핵심부다: 앱에서는 `bitgeul://update` 이벤트로 듣고, 일이 도는 동안(확인·받기·설치)은 잠깐마다 다시 읽는다.
import { backend as appBackend, BackendError, type AppBackend } from '../backend';
import { onUpdate } from '../native';
import type { UpdateStatus } from '../protocol';
import { relocateErrorText, UPDATE_TEXT, updateErrorText } from './updateText';

export interface InstallDeps {
  /** 조합 글과 보내지 못한 고침을 마무리한다(앱 끝내기의 길). 한도 안에 다 하지 못했으면 false. */
  settle(): Promise<boolean>;
  restart(): Promise<void>;
  /** 지금은 깔 수 없는가(녹음 중). */
  blocked(): boolean;
  /** 알림 한 줄. */
  say(message: string): void;
}

export class UpdateSession {
  status = $state<UpdateStatus | null>(null);
  /** 알약을 닫았다(이번 실행 동안). */
  dismissed = $state(false);
  /** "새 버전으로 바뀌었습니다"를 보았거나 닫았다. */
  arrivedSeen = $state(false);
  /** 누른 뒤 마무리·설치·다시 켜기가 도는 중. */
  installing = $state(false);
  /** 응용 프로그램 폴더로 옮기고 다시 켜기가 도는 중. */
  moving = $state(false);
  /** 그 앞의 마무리를 기다리는 중(아직 까는 것도 옮기는 것도 아니다). */
  settling = $state(false);
  /** 앱이 주는 길. 늘 떠 있는 알약이 넣고, 설정 구역의 단추도 이것을 쓴다. */
  deps = $state.raw<InstallDeps | null>(null);
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private backend: AppBackend = appBackend,
    private pollMs = 1000,
  ) {}

  /** 앱이 켜질 때 한 번: 이벤트를 듣고 지금 상태를 읽는다. 해제 함수를 돌려준다. */
  start(listen: typeof onUpdate = onUpdate): () => void {
    const off = listen((s) => this.apply(s));
    // 저절로 하는 읽기라 실패해도 조용하다.
    void this.refresh().catch(() => {});
    return () => {
      off();
      this.dispose();
    };
  }

  dispose(): void {
    clearTimeout(this.timer);
  }

  apply(s: UpdateStatus): void {
    this.status = s;
    clearTimeout(this.timer);
    if (s.phase === 'checking' || s.phase === 'downloading' || s.phase === 'installing') {
      this.timer = setTimeout(() => void this.refresh().catch(() => {}), this.pollMs);
    }
  }

  async refresh(): Promise<void> {
    this.apply(await this.backend.updateStatus());
  }

  /** `지금 확인`. 사람이 찾아본 것이니 닫았던 알약도 다시 보인다. */
  async check(): Promise<void> {
    this.dismissed = false;
    this.apply(await this.backend.updateCheck());
  }

  async setAuto(on: boolean): Promise<void> {
    this.apply(await this.backend.updateAuto(on));
  }

  /** 마무리한다. 하던 일이 남았으면 그렇게 말하고 false: 깔고 다시 켜면 그 일을 잃는다. */
  private async settled(deps: InstallDeps, tell: (message: string) => void): Promise<boolean> {
    this.settling = true;
    try {
      const done = await deps.settle();
      if (!done) tell(UPDATE_TEXT.unfinished);
      return done;
    } finally {
      this.settling = false;
    }
  }

  /** 응용 프로그램으로 옮기기(알약과 설정 구역): 마무리 → 옮기기 → 다시 켜기. 실패하면 `say`로 까닭을 말하고 앱은 그대로 돈다. */
  async relocate(say?: (message: string) => void): Promise<void> {
    const deps = this.deps;
    if (!deps || this.moving || this.installing || !this.status?.misplaced || deps.blocked()) return;
    const tell = say ?? deps.say;
    this.moving = true;
    try {
      if (!(await this.settled(deps, tell)) || deps.blocked()) return;
      // 이미 옮겼으면(다시 켜기를 그만둔 뒤) 핵심부가 다시 베끼지 않고 곧바로 답한다.
      this.apply(await this.backend.updateRelocate());
      try {
        await deps.restart();
      } catch {
        tell(UPDATE_TEXT.relocatedNotRestarted);
      }
    } catch (e) {
      tell(relocateErrorText(e instanceof BackendError ? e.code : 'UPDATE_FAILED'));
    } finally {
      this.moving = false;
    }
  }

  /** 알약을 눌렀다: 마무리 → 설치 → 다시 켜기. 도는 동안 또 누르면 아무 일도 없다. */
  async install(deps: InstallDeps): Promise<void> {
    const phase = this.status?.phase;
    if (this.installing || this.moving || (phase !== 'ready' && phase !== 'installed') || deps.blocked()) return;
    this.installing = true;
    try {
      // 마무리가 실패하면 깔지 않는다(고침을 잃지 않게). 그 사이에 녹음이 시작됐어도 그만둔다.
      if (!(await this.settled(deps, deps.say)) || deps.blocked()) return;
      // 이미 깔았으면(다시 켜기를 그만둔 뒤) 다시 켜기만 한다.
      if (this.status?.phase !== 'installed') {
        const after = await this.backend.updateInstall();
        this.apply(after);
        if (after.phase !== 'installed') {
          if (after.error && after.error !== 'UPDATE_CANCELLED') deps.say(updateErrorText(after.error));
          return;
        }
      }
      try {
        await deps.restart();
      } catch {
        deps.say(UPDATE_TEXT.restartFailed);
      }
    } catch (e) {
      const code = e instanceof BackendError ? e.code : 'UPDATE_FAILED';
      // 암호 창을 닫은 것은 말하지 않는다.
      if (code !== 'UPDATE_CANCELLED') deps.say(updateErrorText(code));
      await this.refresh().catch(() => {});
    } finally {
      this.installing = false;
    }
  }
}

export const updateSession = new UpdateSession();

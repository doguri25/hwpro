// 빛 무대를 돌리는 고리: 언제 그릴지는 `Pace`, 무엇을 그릴지는 `lightState`, 그리기는 `LightGL`이 한다. 시계와 화면 갱신은 밖에서 넣는다.
import type { ThemeKey } from '../theme/theme';
import { Pace, type LightLevel } from './effects';
import type { LightGL } from './lightGL';
import { SAVE_MS, addSave, glideLevel, lightState, noSignals, sceneUniforms, setBusy, setRec, type Signals } from './lightState';

/** 멈춘 장으로 볼 때(사진·시험): 흐른 시간과 켜 둘 신호. */
export interface Fixed {
  /** 흐른 시간(초). */
  t: number;
  busy?: boolean;
  /** 녹음 중이면 목소리 크기(0~1). */
  rec?: number;
  /** 저장 물결의 어디쯤(0~1). */
  save?: number;
}

/**
 * 개발용 주소 인자 `?light=`: 시각을 못 박아 늘 같은 한 장을 그린다. `light=10`, `light=10,busy`, `light=10,rec:0.8`, `light=10,save:0.4`.
 * 빛의 자리만 바꾸므로 배포본에 있어도 해가 없다(앱 창의 주소에는 인자가 없다).
 */
export function fixedLight(search: string): Fixed | null {
  const raw = new URLSearchParams(search).get('light');
  if (raw === null) return null;
  const [t, ...rest] = raw.split(',');
  const out: Fixed = { t: Number(t) || 0 };
  for (const part of rest) {
    const [k, v] = part.split(':');
    if (k === 'busy') out.busy = true;
    else if (k === 'rec' || k === 'save') out[k] = Math.min(1, Math.max(0, Number(v) || 0));
  }
  return out;
}

/** 목소리 크기를 묻는 간격(ms). */
const VOICE_EVERY_MS = 100;
/** 오래 멈췄다 돌아와도 빛이 건너뛰지 않게 한 장에 흐르는 시간을 자른다. */
const STEP_CAP_MS = 100;

export interface LoopDeps {
  gl: LightGL;
  theme: ThemeKey;
  level: LightLevel;
  fixed?: Fixed | null;
  now(): number;
  raf(cb: (t: number) => void): number;
  caf(id: number): void;
  /** 목소리 크기 묻기(`rec_level`). 녹음 중이고 그림이 움직일 때만 부른다. */
  askVoice?: () => Promise<number>;
  /** 느려서 스스로 낮췄다. */
  onlower?: (level: LightLevel) => void;
  /** 첫 장을 그렸는데 비어 있다. 부른 쪽이 고리를 버리고 물러선다. */
  onblank?: () => void;
}

export class LightLoop {
  private pace: Pace;
  private signals: Signals = noSignals();
  /** 움직임이 흐른 시간(초). 멈춘 동안과 신호는 이 시계와 상관없다. */
  private t = 0;
  private calm: number;
  private lastFrame: number | null = null;
  private raf: number | null = null;
  private hidden = false;
  private reduced = false;
  private voice = 0;
  private voiceAt = -Infinity;
  private asking = false;
  private theme: ThemeKey;
  private checked = false;
  private gone = false;

  constructor(private d: LoopDeps) {
    this.pace = new Pace(d.level);
    this.calm = d.level === 'full' ? 0 : 1;
    this.theme = d.theme;
    d.gl.scene(sceneUniforms(d.theme));
  }

  get level(): LightLevel {
    return this.pace.level;
  }

  /** 한 장만 남기는 때인가. 그 장에는 신호를 넣지 않는다(모이거나 가라앉은 빛이 그대로 굳지 않게). */
  private get frozen(): boolean {
    return this.reduced || this.pace.level === 'still';
  }

  /** 지금 움직이고 있는가. */
  get moving(): boolean {
    return !this.d.fixed && !this.hidden && !this.frozen;
  }

  /** 한 장을 곧바로 그리고(첫 장, 크기·테마가 바뀜), 움직일 수 있으면 이어서 돈다. */
  refresh(): void {
    this.draw(this.d.now());
    this.wake();
    if (this.checked) return;
    this.checked = true;
    void this.d.gl.blank().then((blank) => blank && !this.gone && this.d.onblank?.());
  }

  resize(vw: number, vh: number, dpr: number): void {
    this.d.gl.resize(vw, vh, dpr);
    this.refresh();
  }

  setTheme(theme: ThemeKey): void {
    if (theme === this.theme) return;
    this.theme = theme;
    this.d.gl.scene(sceneUniforms(theme));
    this.refresh();
  }

  setLevel(level: LightLevel): void {
    if (level === this.pace.level) return;
    this.pace.setLevel(level);
    this.wake();
  }

  setHidden(hidden: boolean): void {
    this.hidden = hidden;
    this.wake();
  }

  /** 움직임 줄이기: 지금 자리의 한 장을 남기고 멈춘다. */
  setReduced(reduced: boolean): void {
    if (reduced === this.reduced) return;
    this.reduced = reduced;
    this.refresh();
  }

  typed(): void {
    this.pace.typed(this.d.now());
  }

  saved(x: number, y: number): void {
    if (this.moving) this.signals = addSave(this.signals, x, y, this.d.now());
  }

  busy(on: boolean): void {
    this.signals = setBusy(this.signals, on, this.d.now());
  }

  recording(on: boolean): void {
    if (!on) this.voice = 0;
    this.signals = setRec(this.signals, on, this.d.now());
  }

  focus(x: number, y: number): void {
    this.signals = { ...this.signals, focus: [x, y] };
  }

  dispose(): void {
    this.gone = true;
    if (this.raf !== null) this.d.caf(this.raf);
    this.raf = null;
    this.d.gl.dispose();
  }

  private wake(): void {
    if (this.moving) {
      this.raf ??= this.d.raf(this.step);
      return;
    }
    if (this.raf !== null) this.d.caf(this.raf);
    this.raf = null;
    this.lastFrame = null;
    this.pace.rest();
  }

  private step = (now: number): void => {
    this.raf = null;
    const before = this.pace.level;
    const draw = this.pace.tick(now);
    if (draw) {
      this.advance(now);
      this.draw(now);
    }
    if (this.pace.level !== before) {
      if (this.frozen) this.draw(now);
      this.d.onlower?.(this.pace.level);
    }
    this.wake();
  };

  private advance(now: number): void {
    const dt = this.lastFrame === null ? 0 : Math.min(STEP_CAP_MS, Math.max(0, now - this.lastFrame));
    this.lastFrame = now;
    // 잔잔은 절반 빠르기로 흐른다. 단계가 바뀌면 2초에 걸쳐 넘어간다.
    const to = this.pace.level === 'full' ? 0 : 1;
    this.calm += Math.max(-dt / 2000, Math.min(dt / 2000, to - this.calm));
    this.t += (dt / 1000) * (1 - 0.5 * this.calm);
    if (this.signals.rec.on) this.listen(now);
    this.signals.level = glideLevel(this.signals.level, this.voice, dt);
  }

  private listen(now: number): void {
    if (this.asking || !this.d.askVoice || (now >= this.voiceAt && now - this.voiceAt < VOICE_EVERY_MS)) return;
    this.asking = true;
    this.voiceAt = now;
    this.d
      .askVoice()
      .then((v) => (this.voice = this.signals.rec.on ? v : 0), () => (this.voice = 0))
      .finally(() => (this.asking = false));
  }

  private draw(now: number): void {
    const f = this.d.fixed;
    const s = this.frozen ? noSignals() : this.signals;
    if (!f) return this.d.gl.draw(lightState({ theme: this.theme, t: this.t, now, signals: s, calm: this.calm }));
    const full = (on: boolean) => ({ on, at: 0, from: on ? 1 : 0 });
    this.d.gl.draw(
      lightState({
        theme: this.theme,
        t: f.t,
        now: f.t * 1000,
        calm: this.calm,
        signals: {
          ...s,
          busy: full(!!f.busy),
          rec: full(f.rec !== undefined),
          level: f.rec ?? 0,
          save: f.save === undefined ? null : { at: f.t * 1000 - f.save * SAVE_MS, x: 210, y: 46 },
        },
      }),
    );
  }
}

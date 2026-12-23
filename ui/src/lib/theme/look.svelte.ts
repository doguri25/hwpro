// 겉모습(테마·효과 단계)의 고른 값. 설정의 "겉모습" 구역과 `/테마`·`/효과`가 여기를 바꾸고, 바꾸는 즉시 `<html>`에 입힌다.
// 값의 차례: 주소(?theme= ?effects=)·빌드 변수(VITE_BITGEUL_THEME) > 저장해 둔 고름 > 기본(테마 자동, 효과 전체).
// 자동 테마는 시스템이 밝은 모드면 홀로그램, 어두운 모드면 오로라이고, 켜 둔 채 시스템 설정이 바뀌면 따라간다.
// 움직임 줄이기와 느릴 때 스스로 낮추는 규칙(app.css, Stage.svelte)은 여기와 상관없이 그대로다.
import { readStored, writeStored } from '../storage';
import { applyEffects, applyTheme, isEffects, isThemeKey, type EffectsLevel, type ThemeKey } from './theme';

export type ThemeChoice = 'auto' | ThemeKey;

const THEME_KEY = 'bitgeul.look.theme';
const EFFECTS_KEY = 'bitgeul.look.effects';

const darkQuery = (): MediaQueryList | null => (typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null);

export class Look {
  theme = $state<ThemeChoice>('auto');
  effects = $state<EffectsLevel>('full');

  /** 지금 보이는 테마(자동이면 시스템을 따른 값). matchMedia가 없으면 오로라. */
  resolved(): ThemeKey {
    if (this.theme !== 'auto') return this.theme;
    return darkQuery()?.matches === false ? 'holo' : 'aurora';
  }

  /** 첫 그림 전에 한 번: 고른 값을 정해 입히고, 시스템의 밝기 설정을 지켜본다. */
  start(forcedTheme: string | null | undefined, forcedEffects: string | null | undefined): void {
    const t = isThemeKey(forcedTheme) ? forcedTheme : readStored(THEME_KEY);
    const e = isEffects(forcedEffects) ? forcedEffects : readStored(EFFECTS_KEY);
    this.theme = isThemeKey(t) ? t : 'auto';
    this.effects = isEffects(e) ? e : 'full';
    applyTheme(this.resolved());
    applyEffects(this.effects);
    darkQuery()?.addEventListener('change', () => {
      if (this.theme === 'auto') applyTheme(this.resolved());
    });
  }

  setTheme(choice: ThemeChoice): void {
    this.theme = choice;
    writeStored(THEME_KEY, choice);
    applyTheme(this.resolved());
  }

  setEffects(level: EffectsLevel): void {
    this.effects = level;
    writeStored(EFFECTS_KEY, level);
    applyEffects(level);
  }

  /** 오로라와 홀로그램을 오간다. 고른 테마를 돌려준다. */
  toggleTheme(): ThemeKey {
    const next: ThemeKey = this.resolved() === 'aurora' ? 'holo' : 'aurora';
    this.setTheme(next);
    return next;
  }
}

export const look = new Look();

// `/테마`·`/효과`의 인자 풀기와 실행. 인자 없는 `/테마`는 둘을 오가고, `/효과`는 전체 → 잔잔 → 정지로 돈다.
import { look, type ThemeChoice } from './look.svelte';
import { LOOK_TEXT } from './lookText';
import type { EffectsLevel } from './theme';

function keyOf<K extends string>(names: Record<K, string>, arg: string): K | undefined {
  return (Object.keys(names) as K[]).find((k) => names[k] === arg);
}

/** 했으면 true(막대를 비운다). 모르는 인자면 쓰는 법을 알리고 false. */
export function runLook(kind: 'theme' | 'effects', arg: string, say: (msg: string) => void): boolean {
  if (kind === 'theme') {
    if (arg === '') {
      say(LOOK_TEXT.themeSet(LOOK_TEXT.themes[look.toggleTheme()]));
      return true;
    }
    const to = keyOf<ThemeChoice>(LOOK_TEXT.themes, arg);
    if (!to) return (say(LOOK_TEXT.themeUsage), false);
    look.setTheme(to);
    say(LOOK_TEXT.themeSet(LOOK_TEXT.themes[to]));
    return true;
  }
  const order: EffectsLevel[] = ['full', 'calm', 'plain'];
  const to = arg === '' ? order[(order.indexOf(look.effects) + 1) % order.length] : keyOf<EffectsLevel>(LOOK_TEXT.effects, arg);
  if (!to) return (say(LOOK_TEXT.effectsUsage), false);
  look.setEffects(to);
  say(LOOK_TEXT.effectsSet(LOOK_TEXT.effects[to]));
  return true;
}

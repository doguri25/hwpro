<script lang="ts">
  // `/설정`의 "겉모습" 구역: 테마(자동·오로라·홀로그램)와 효과(전체·잔잔·정지). 누르는 순간 바뀌고 다시 켜도 남는다.
  import { look, type ThemeChoice } from '../theme/look.svelte';
  import { LOOK_TEXT } from '../theme/lookText';
  import type { EffectsLevel } from '../theme/theme';

  const themes = Object.keys(LOOK_TEXT.themes) as ThemeChoice[];
  const effects = Object.keys(LOOK_TEXT.effects) as EffectsLevel[];
</script>

<div class="look" data-testid="look-section">
  <fieldset>
    <legend>{LOOK_TEXT.themeLabel}</legend>
    <div class="seg">
      {#each themes as t (t)}
        <!-- click: 이미 골라져 있어도 다시 입힌다(화살표로 고를 때도 click이 온다). -->
        <label><input type="radio" name="look-theme" value={t} checked={look.theme === t} onclick={() => look.setTheme(t)} /><span>{LOOK_TEXT.themes[t]}</span></label>
      {/each}
    </div>
  </fieldset>
  <fieldset>
    <legend>{LOOK_TEXT.effectsLabel}</legend>
    <div class="seg">
      {#each effects as e (e)}
        <label><input type="radio" name="look-effects" value={e} checked={look.effects === e} onclick={() => look.setEffects(e)} /><span>{LOOK_TEXT.effects[e]}</span></label>
      {/each}
    </div>
  </fieldset>
  <p>{LOOK_TEXT.themeHelp}</p>
</div>

<style>
  .look { display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  fieldset { display: flex; align-items: center; gap: 10px; margin: 0; padding: 0; border: 0; min-width: 0; }
  legend { float: left; width: 34px; padding: 0; }
  .seg { display: flex; flex: 1; gap: 2px; padding: 2px; border-radius: 11px; background: var(--keycap); }
  label { position: relative; flex: 1; display: flex; }
  input { position: absolute; inset: 0; margin: 0; opacity: 0; cursor: pointer; }
  span { flex: 1; text-align: center; height: 26px; line-height: 26px; border-radius: 9px; font-size: 12px; font-weight: 700; }
  input:checked + span { background: var(--grad); color: var(--on-grad); }
  input:focus-visible + span { outline: 2px solid var(--accent); outline-offset: 1px; }
  p { margin: 0; font-size: 12px; line-height: 1.5; color: var(--sub); }
</style>

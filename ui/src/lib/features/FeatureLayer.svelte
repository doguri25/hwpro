<script lang="ts">
  // 첫 바퀴 기능의 카드·패널을 얹는 층(P0). App이 늘 한 번 그린다(문서가 없어도).
  // 기능 과제는 자기 카드 import 한 줄과 그리는 줄 하나, 그리고 여는 함수(아래 `openSettings` 꼴)를 더한다.
  // 여는 함수는 `features/barCommands.ts`의 `FeatureLayerApi`에도 같은 이름으로 적어 `runFeature`가 부른다.
  // 카드가 닫히면 `onfocusreturn`으로 초점을 종이에 돌려준다.
  import SettingsIsland from '../settings/SettingsIsland.svelte';
  import { SETTINGS_SECTIONS } from '../settings/sections';

  let { onfocusreturn }: { onfocusreturn?: () => void } = $props();

  let settingsOpen = $state(false);
  let settingsView = $state<ReturnType<typeof SettingsIsland>>();

  /** `/설정`: 설정 섬을 연다. 이미 열려 있으면 초점만 섬으로 옮긴다. */
  export function openSettings(): void {
    if (settingsOpen) settingsView?.focus();
    settingsOpen = true;
  }

  /** 설정 섬을 닫고 초점을 종이로 돌린다. */
  export function closeSettings(): void {
    if (!settingsOpen) return;
    settingsOpen = false;
    onfocusreturn?.();
  }

  export function isSettingsOpen(): boolean {
    return settingsOpen;
  }
</script>

{#if settingsOpen}
  <SettingsIsland bind:this={settingsView} sections={SETTINGS_SECTIONS} onclose={closeSettings} />
{/if}

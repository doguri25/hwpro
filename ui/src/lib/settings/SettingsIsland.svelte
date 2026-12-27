<script lang="ts">
  // `/설정`으로 뜨는 유리 섬(첫 바퀴 P0). 오른쪽 위, 탭 줄 아래에 떠서 종이를 가리지 않는다.
  // 열리면 초점이 섬으로 온다. Esc(섬 안에 초점이 있을 때)나 닫기 단추로 닫는다 — 닫힌 뒤 초점은 부른 쪽(FeatureLayer)이 종이로 돌려 놓는다.
  // 구역은 `sections.ts`의 목록을 차례로 그린다. 없으면 한 줄 안내. 두 테마의 기존 토큰만 쓴다.
  import { onMount } from 'svelte';
  import { SETTINGS_TEXT, type SettingsSection } from './sections';
  import { isWiping } from './dataChanged.svelte';

  let { sections, onclose }: { sections: readonly SettingsSection[]; onclose?: () => void } = $props();

  let root = $state<HTMLElement>();

  onMount(() => {
    root?.focus({ preventScroll: true });
  });

  /** 다시 열기(이미 열려 있을 때): 초점만 섬으로 가져온다. */
  export function focus(): void {
    root?.focus({ preventScroll: true });
  }

  /** 지우는 동안에는 닫지 않는다. */
  function close(): void {
    if (!isWiping()) onclose?.();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    if (e.key === 'Escape' && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      // 창 글쇠(App)가 같은 Esc로 다른 일을 하지 않게 막는다(App은 defaultPrevented를 먼저 본다).
      e.preventDefault();
      close();
    }
  }
</script>

<!-- 유리 테두리는 상자 안쪽에 그려지므로, 굴러가는 상자는 유리 안에 따로 둔다(테두리가 내용과 함께 올라가지 않게). -->
<div data-floats class="frame glass card">
  <div
    class="island"
    bind:this={root}
    tabindex="-1"
    role="dialog"
    aria-modal="false"
    aria-labelledby="settings-island-title"
    data-testid="settings-island"
    {onkeydown}
  >
    <div class="head">
      <h2 id="settings-island-title">{SETTINGS_TEXT.title}</h2>
      <button class="close" aria-label={SETTINGS_TEXT.close} aria-disabled={isWiping()} onclick={close}><span class="keycap">Esc</span></button>
    </div>
    {#if sections.length === 0}
      <p class="empty">{SETTINGS_TEXT.empty}</p>
    {:else}
      {#each sections as s (s.id)}
        {@const Section = s.component}
        <section aria-labelledby="settings-section-{s.id}" data-section={s.id}>
          <h3 id="settings-section-{s.id}">{s.title}</h3>
          <Section />
        </section>
      {/each}
    {/if}
  </div>
</div>

<style>
  .frame {
    position: absolute;
    right: 29px;
    top: 75px;
    display: flex;
    flex-direction: column;
    width: min(380px, calc(100vw - 58px));
    max-height: calc(100vh - 200px);
    border-radius: 22px;
    z-index: 8;
    color: var(--text);
  }
  .island {
    min-height: 0;
    overflow: auto;
    padding: 16px 18px 18px;
    border-radius: inherit;
  }
  .island:focus { outline: none; }
  .island:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  h2 { margin: 0; font-size: 16px; font-weight: 700; letter-spacing: -0.2px; }
  h3 { margin: 14px 0 6px; font-size: 13px; font-weight: 700; color: var(--sub); }
  .empty { margin: 10px 0 0; font-size: 13px; line-height: 1.5; color: var(--sub); }
  section + section { margin-top: 12px; border-top: 1px solid var(--keycap); }
  .close {
    all: unset; box-sizing: border-box;
    display: flex; align-items: center;
    height: 28px; padding: 0 4px; border-radius: 10px;
    cursor: pointer;
  }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

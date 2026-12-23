<script lang="ts">
  // 제안 카드(첫 바퀴 D3): 기존 `chrome/Suggestion.svelte`의 자리·모양을 그대로 쓰고, 열리면 "반영" 단추에 초점을 둔다.
  // Enter는 초점 받은 단추가 누르고(반영), Esc는 카드만 닫는다(문서·기록 그대로).
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import type { AiSuggestion } from '../backend';
  import { AI_TEXT } from './aiText';

  let { resp, onaccept, ondismiss }: { resp: AiSuggestion; onaccept: () => void; ondismiss: () => void } = $props();

  let box = $state<HTMLElement>();
  /** 카드에 보일 줄: 바뀔 곳마다 고치기 전·후(많으면 처음 셋). */
  const SHOW_MAX = 3;
  const rows = $derived(
    resp.changes.slice(0, SHOW_MAX).flatMap((c, i) => [
      { name: `${AI_TEXT.before}${resp.changes.length > 1 ? ` ${i + 1}` : ''}`, text: c.find },
      { name: `${AI_TEXT.after}${resp.changes.length > 1 ? ` ${i + 1}` : ''}`, text: c.replace, after: true },
    ]),
  );
  const note = $derived([...new Set(resp.changes.map((c) => c.reason).filter(Boolean)), resp.note].filter(Boolean).join(' '));

  /** 카드의 "반영" 단추에 초점을 준다. */
  export function focus(): void {
    box?.querySelector<HTMLButtonElement>('button.ok')?.focus();
  }

  $effect(() => {
    if (box) focus();
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      ondismiss();
    }
  }
</script>

<!-- 카드 안 단추가 키보드 길이다. 바깥 상자는 Esc만 받는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="ai-card" bind:this={box} {onkeydown} data-testid="ai-card">
  <Suggestion label={AI_TEXT.cardLabel} title={AI_TEXT.cardTitle(resp.changes.length)} {rows} {note} {onaccept} oncancel={ondismiss} />
  <Announce text={[AI_TEXT.cardLabel, AI_TEXT.cardTitle(resp.changes.length), ...rows.map((r) => `${r.name} ${r.text}`), note].filter(Boolean).join('. ')} />
</div>

<style>
  .ai-card { display: contents; }
</style>

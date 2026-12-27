<script lang="ts">
  // `/pdf`·Mod+Shift+E로 뜨는 작은 카드(첫 바퀴 B4). 이름·"원본과 같은 폴더"·쪽 범위가 미리 차 있고 Enter 한 번으로 내보낸다.
  // 열리면 초점이 카드 자신에게 와서 Enter만 누르면 된다. Esc는 어디서나 닫고 초점은 종이로(닫힌 뒤는 부른 쪽이 돌려 놓는다).
  // 조합 중(한글 입력기)의 Enter·Esc는 가로채지 않는다. 화면에는 경로가 없다.
  import { onDestroy, onMount } from 'svelte';
  import { PdfCard } from './export.svelte';
  import { EXPORT_TEXT } from './exportText';
  import type { ExportDeps } from './types';

  let { deps, onclose }: { deps: ExportDeps; onclose?: () => void } = $props();

  // 카드는 열릴 때의 문서로 일한다(다른 문서를 열면 새 카드가 새로 뜬다).
  // svelte-ignore state_referenced_locally
  const card = new PdfCard(deps, () => onclose?.());
  let root = $state<HTMLElement>();

  onMount(() => {
    root?.focus({ preventScroll: true });
  });

  /** 사용자가 이 카드를 닫았다. 아니면 다른 카드가 자리를 쓰느라 치운 것이다. */
  let closed = false;
  function close() {
    closed = true;
    onclose?.();
  }
  onDestroy(() => card.leave(closed));

  /** 다시 열기(이미 열려 있을 때): 초점만 카드로 가져온다. */
  export function focus(): void {
    root?.focus({ preventScroll: true });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape' && !e.shiftKey) {
      e.preventDefault();
      close();
    } else if (e.key === 'Enter' && !e.shiftKey && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      void card.submit();
    }
  }
</script>

<div data-floats
  class="card-pdf glass card"
  bind:this={root}
  tabindex="-1"
  role="dialog"
  aria-modal="false"
  aria-labelledby="pdf-card-title"
  data-testid="pdf-card"
  {onkeydown}
>
  <div class="head">
    <h2 id="pdf-card-title">{EXPORT_TEXT.pdfTitle}</h2>
    <button class="close" aria-label={EXPORT_TEXT.close} onclick={close}><span class="keycap">Esc</span></button>
  </div>

  <dl class="facts">
    <dt>{EXPORT_TEXT.nameLabel}</dt>
    <dd data-testid="pdf-name">{card.fileName}</dd>
    <dt>{EXPORT_TEXT.placeLabel}</dt>
    <dd data-testid="pdf-place">{EXPORT_TEXT.placeBeside}</dd>
  </dl>

  <label class="field" for="pdf-range">
    <span>{EXPORT_TEXT.rangeLabel}</span>
    <input
      id="pdf-range"
      type="text"
      autocomplete="off"
      spellcheck="false"
      placeholder={EXPORT_TEXT.rangePlaceholder}
      bind:value={card.range}
      aria-invalid={card.rangeNote !== ''}
      aria-describedby={card.rangeNote ? 'pdf-range-note' : undefined}
    />
  </label>
  {#if card.rangeNote}
    <p class="warn" id="pdf-range-note" role="alert" data-testid="pdf-range-note">{card.rangeNote}</p>
  {/if}
  {#if card.note}
    <p class="warn" role="alert" data-testid="pdf-note">{card.note}</p>
  {/if}

  <div class="btns">
    <button class="ok" disabled={card.busy} onclick={() => void card.submit()}>{card.busy ? EXPORT_TEXT.busy : EXPORT_TEXT.exportButton}</button>
    {#if card.canElsewhere}
      <button class="no" disabled={card.busy} onclick={() => void card.elsewhere()}>{EXPORT_TEXT.elsewhere}</button>
    {/if}
  </div>
</div>

<style>
  .card-pdf {
    position: absolute;
    right: 29px;
    top: 75px;
    width: min(360px, calc(100vw - 58px));
    padding: 16px 18px 18px;
    border-radius: 22px;
    z-index: 8;
    color: var(--text);
  }
  .card-pdf:focus { outline: none; }
  .card-pdf:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  h2 { margin: 0; font-size: 16px; font-weight: 700; letter-spacing: -0.2px; }
  .facts { display: grid; grid-template-columns: auto 1fr; gap: 6px 14px; margin: 12px 0 0; font-size: 13px; line-height: 1.5; }
  dt { color: var(--sub); }
  dd { margin: 0; font-weight: 700; overflow-wrap: anywhere; }
  .field { display: flex; flex-direction: column; gap: 5px; margin-top: 12px; font-size: 13px; color: var(--sub); }
  input {
    all: unset;
    box-sizing: border-box;
    height: 34px;
    padding: 0 11px;
    border-radius: 10px;
    background: var(--keycap);
    color: var(--text);
    font-size: 13px;
  }
  input::placeholder { color: var(--sub); opacity: 1; }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .warn { margin: 6px 0 0; font-size: 12px; line-height: 19px; color: var(--warn, var(--text)); overflow-wrap: anywhere; }
  .btns { display: flex; gap: 8px; margin-top: 14px; flex-wrap: wrap; }
  .btns button {
    all: unset;
    box-sizing: border-box;
    height: 32px;
    padding: 0 14px;
    border-radius: 11px;
    display: flex;
    align-items: center;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .btns button:disabled { opacity: 0.55; cursor: default; }
  .btns button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btns .ok { background: var(--grad); color: var(--on-grad); }
  .btns .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
  .close {
    all: unset; box-sizing: border-box;
    display: flex; align-items: center;
    height: 28px; padding: 0 4px; border-radius: 10px;
    cursor: pointer;
  }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

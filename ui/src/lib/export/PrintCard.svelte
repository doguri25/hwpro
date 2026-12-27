<script lang="ts">
  // `/인쇄`·Mod+P로 뜨는 작은 카드(첫 바퀴 B4). 프린터(기본 프린터가 미리 골라짐)·쪽 범위·부수·양면만 묻고 Enter로 찍는다.
  // 열리면 초점이 카드 자신에게 와서 Enter만 누르면 된다. Esc는 어디서나 닫는다. 조합 중의 Enter·Esc는 가로채지 않는다.
  import { onDestroy, onMount } from 'svelte';
  import { PrintCard } from './export.svelte';
  import { COPIES_MAX, COPIES_MIN, EXPORT_TEXT } from './exportText';
  import type { ExportDeps, Printer } from './types';

  let { deps, printers, onclose }: { deps: ExportDeps; printers: readonly Printer[]; onclose?: () => void } = $props();

  // svelte-ignore state_referenced_locally
  const card = new PrintCard(deps, printers, () => onclose?.());
  let root = $state<HTMLElement>();

  onMount(() => {
    root?.focus({ preventScroll: true });
    card.ask();
  });

  /** 사용자가 이 카드를 닫았다. 아니면 다른 카드가 자리를 쓰느라 치운 것이다. */
  let closed = false;
  function close() {
    closed = true;
    onclose?.();
  }
  onDestroy(() => card.leave(closed));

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

  function oncopieskey(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      card.stepCopies(e.key === 'ArrowUp' ? 1 : -1);
    }
  }
</script>

<div
  class="card-print glass card"
  bind:this={root}
  tabindex="-1"
  role="dialog"
  aria-modal="false"
  aria-labelledby="print-card-title"
  data-testid="print-card"
  {onkeydown}
>
  <div class="head">
    <h2 id="print-card-title">{EXPORT_TEXT.printTitle}</h2>
    <span class="doc" title={deps.name} data-testid="print-doc">{deps.name}</span>
    <button class="close" aria-label={EXPORT_TEXT.close} onclick={close}><span class="keycap">Esc</span></button>
  </div>

  <label class="field" for="print-printer">
    <span>{EXPORT_TEXT.printerLabel}</span>
    <select id="print-printer" bind:value={card.printer} onchange={() => card.ask()}>
      {#each card.printers as p (p.name)}
        <option value={p.name}>{p.name}{p.isDefault ? ` (${EXPORT_TEXT.defaultPrinter})` : ''}</option>
      {/each}
    </select>
  </label>

  <label class="field" for="print-range">
    <span>{EXPORT_TEXT.rangeLabel}</span>
    <input
      id="print-range"
      type="text"
      autocomplete="off"
      spellcheck="false"
      placeholder={EXPORT_TEXT.rangePlaceholder}
      bind:value={card.range}
      aria-invalid={card.rangeNote !== ''}
      aria-describedby={card.rangeNote ? 'print-range-note' : undefined}
    />
  </label>
  {#if card.rangeNote}
    <p class="warn" id="print-range-note" role="alert" data-testid="print-range-note">{card.rangeNote}</p>
  {/if}

  <div class="row">
    <label class="field copies" for="print-copies">
      <span>{EXPORT_TEXT.copiesLabel}</span>
      <input
        id="print-copies"
        type="text"
        inputmode="numeric"
        autocomplete="off"
        aria-label="{EXPORT_TEXT.copiesLabel} {COPIES_MIN}–{COPIES_MAX}"
        value={card.copiesText}
        oninput={(e) => {
          card.setCopies(e.currentTarget.value);
          e.currentTarget.value = card.copiesText;
        }}
        onblur={() => card.normalizeCopies()}
        onkeydown={oncopieskey}
      />
    </label>
    <label class="check" class:off={card.noDuplex}>
      <input
        type="checkbox"
        checked={card.duplex && !card.noDuplex}
        disabled={card.noDuplex}
        aria-describedby={card.noDuplex ? 'print-duplex-why' : undefined}
        onchange={(e) => (card.duplex = e.currentTarget.checked)}
      />
      <span>{EXPORT_TEXT.duplexLabel}</span>
    </label>
  </div>
  {#if card.noDuplex}
    <p class="why" id="print-duplex-why" data-testid="print-duplex-why">{EXPORT_TEXT.noDuplex}</p>
  {/if}

  {#if card.note}
    <p class="warn" role="alert" data-testid="print-note">{card.note}</p>
  {/if}

  <div class="btns">
    <button class="ok" disabled={card.busy} onclick={() => void card.submit()}>{card.busy ? EXPORT_TEXT.busy : EXPORT_TEXT.printButton}</button>
  </div>
</div>

<style>
  .card-print {
    position: absolute;
    right: 29px;
    top: 75px;
    width: min(360px, calc(100vw - 58px));
    padding: 16px 18px 18px;
    border-radius: 22px;
    z-index: 8;
    color: var(--text);
  }
  .card-print:focus { outline: none; }
  .card-print:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  h2 { margin: 0; font-size: 16px; font-weight: 700; letter-spacing: -0.2px; }
  .doc { flex: 1; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 12px; color: var(--sub); }
  .field { display: flex; flex-direction: column; gap: 5px; margin-top: 12px; font-size: 13px; color: var(--sub); }
  input[type='text'], select {
    all: unset;
    box-sizing: border-box;
    height: 34px;
    padding: 0 11px;
    border-radius: 10px;
    background: var(--keycap);
    color: var(--text);
    font-size: 13px;
  }
  select { cursor: pointer; line-height: 34px; }
  select option { color: #111; background: #fff; }
  input::placeholder { color: var(--sub); opacity: 1; }
  input:focus-visible, select:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .row { display: flex; align-items: flex-end; gap: 18px; }
  .copies { width: 84px; }
  .check { display: flex; align-items: center; gap: 8px; height: 34px; font-size: 13px; cursor: pointer; }
  .check input { width: 16px; height: 16px; accent-color: var(--accent); cursor: pointer; }
  .check.off { opacity: 0.45; cursor: default; }
  .check.off input { cursor: default; }
  .why { margin: 6px 0 0; font-size: 12px; line-height: 19px; color: var(--sub); }
  .warn { margin: 6px 0 0; font-size: 12px; line-height: 19px; color: var(--warn, var(--text)); overflow-wrap: anywhere; }
  .btns { display: flex; gap: 8px; margin-top: 14px; flex-wrap: wrap; }
  .btns button {
    all: unset;
    box-sizing: border-box;
    height: 32px;
    padding: 0 16px;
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
  .close {
    all: unset; box-sizing: border-box;
    display: flex; align-items: center;
    height: 28px; padding: 0 4px; border-radius: 10px;
    cursor: pointer;
  }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

<script lang="ts">
  // `/다른형식`으로 뜨는 카드. 바꾸면 달라지는 것을 먼저 보이고, 그다음에 저장할 곳을 묻는다. PDF 카드와 같은 자리를 쓴다.
  // 조합 중(한글 입력기)의 Enter·Esc는 가로채지 않는다. 화면에는 경로가 없다.
  import { onDestroy, onMount } from 'svelte';
  import { ConvertCard, type ConvertDeps } from './convert.svelte';
  import { comparesPages, CONVERT_TEXT, convertLine, FORMAT_NAMES } from './convertText';

  let { deps, onclose }: { deps: ConvertDeps; onclose?: () => void } = $props();

  // 카드는 열릴 때의 문서로 일한다(다른 문서를 열면 새 카드가 새로 뜬다).
  // svelte-ignore state_referenced_locally
  const card = new ConvertCard(deps, () => onclose?.());
  let root = $state<HTMLElement>();

  onMount(() => {
    root?.focus({ preventScroll: true });
    void card.look();
  });
  onDestroy(() => card.leave());

  /** 다시 열기(이미 열려 있을 때): 초점만 카드로 가져온다. */
  export function focus(): void {
    root?.focus({ preventScroll: true });
  }

  const pages = $derived(comparesPages(deps.from, card.to));
  const label = $derived(card.busy === 'save' ? CONVERT_TEXT.saving : card.report || card.busy ? CONVERT_TEXT.save : CONVERT_TEXT.retry);

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose?.();
    } else if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      void card.submit();
    }
  }
</script>

<div
  class="card-convert glass card"
  bind:this={root}
  tabindex="-1"
  role="dialog"
  aria-modal="false"
  aria-labelledby="convert-card-title"
  data-testid="convert-card"
  {onkeydown}
>
  <div class="head">
    <h2 id="convert-card-title">{CONVERT_TEXT.title(FORMAT_NAMES[card.to])}</h2>
    <button class="close" aria-label={CONVERT_TEXT.close} onclick={() => onclose?.()}><span class="keycap">Esc</span></button>
  </div>

  {#if deps.targets.length > 1}
    <div class="to" role="group" aria-label={CONVERT_TEXT.choose}>
      {#each deps.targets as t (t)}
        <button aria-pressed={card.to === t} disabled={card.busy === 'save'} onclick={() => void card.choose(t)}>{FORMAT_NAMES[t]}</button>
      {/each}
    </div>
  {/if}

  {#if card.report}
    <dl class="facts">
      <dt>{CONVERT_TEXT.nameLabel}</dt>
      <dd data-testid="convert-name">{card.report.name}</dd>
      <dt>{CONVERT_TEXT.originalLabel}</dt>
      <dd>{CONVERT_TEXT.original(FORMAT_NAMES[deps.from])}</dd>
    </dl>
  {/if}

  <div class="found" role="status" data-testid="convert-found">
    {#if card.busy === 'look'}
      <p>{CONVERT_TEXT.looking}</p>
    {:else if card.report}
      {#if card.report.notes.length === 0}
        <p>{pages ? CONVERT_TEXT.same : CONVERT_TEXT.sameWords}</p>
      {:else}
        <h3>{CONVERT_TEXT.changes}</h3>
        <ul>
          {#each card.report.notes as n, i (i)}<li>{convertLine(n)}</li>{/each}
        </ul>
      {/if}
      <p class="how">{pages ? CONVERT_TEXT.how : CONVERT_TEXT.howWords}</p>
    {/if}
  </div>
  {#if card.note}
    <p class="warn" role="alert" data-testid="convert-note">{card.note}</p>
  {/if}

  {#if deps.inApp || !card.report}
    <div class="btns">
      <button class="ok" disabled={card.busy !== null} onclick={() => void card.submit()}>{label}</button>
    </div>
  {:else}
    <p class="how">{CONVERT_TEXT.inAppOnly}</p>
  {/if}
</div>

<style>
  .card-convert {
    position: absolute;
    right: 29px;
    top: 75px;
    width: min(380px, calc(100vw - 58px));
    max-height: calc(100vh - 150px);
    overflow-y: auto;
    padding: 16px 18px 18px;
    border-radius: 22px;
    z-index: 8;
    color: var(--text);
  }
  .card-convert:focus { outline: none; }
  .card-convert:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  h2 { margin: 0; font-size: 16px; font-weight: 700; letter-spacing: -0.2px; }
  h3 { margin: 0; font-size: 13px; font-weight: 700; }
  .to { display: flex; gap: 6px; margin-top: 12px; }
  .to button {
    all: unset;
    box-sizing: border-box;
    height: 30px;
    padding: 0 12px;
    border-radius: 15px;
    display: flex;
    align-items: center;
    font-size: 12px;
    font-weight: 700;
    color: var(--sub);
    box-shadow: inset 0 0 0 1px var(--line);
    cursor: pointer;
  }
  .to button[aria-pressed='true'] { color: var(--accent); box-shadow: inset 0 0 0 2px var(--accent); }
  .to button:disabled { opacity: 0.55; cursor: default; }
  .to button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .facts { display: grid; grid-template-columns: auto 1fr; gap: 6px 14px; margin: 12px 0 0; font-size: 13px; line-height: 1.5; }
  dt { color: var(--sub); }
  dd { margin: 0; font-weight: 700; overflow-wrap: anywhere; }
  .found { margin-top: 12px; font-size: 13px; line-height: 1.6; }
  .found p { margin: 0; }
  ul { margin: 4px 0 0; padding-left: 18px; }
  li { margin: 2px 0; }
  .found .how, .how { margin: 8px 0 0; font-size: 12px; line-height: 19px; color: var(--sub); }
  .warn { margin: 8px 0 0; font-size: 12px; line-height: 19px; color: var(--warn, var(--text)); overflow-wrap: anywhere; }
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
  .close {
    all: unset; box-sizing: border-box;
    display: flex; align-items: center;
    height: 28px; padding: 0 4px; border-radius: 10px;
    cursor: pointer;
  }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

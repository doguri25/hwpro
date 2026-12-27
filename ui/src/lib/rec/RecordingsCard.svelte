<script lang="ts">
  // 지난 녹음 목록(`/녹음목록`, 패널 머리의 "지난 녹음"): 이 문서의 녹음이 먼저, 그 아래 다른 녹음. 누르면 녹음 패널이 그 녹음을 연다.
  // 지우기는 되돌릴 수 없으므로 그 줄에서 한 번 더 누르게 한다(설정의 "모두 제거"와 같은 두 걸음).
  // 글쇠: ↑↓로 옮기고 Enter로 열고 Delete로 지우기를 묻는다. Esc는 지우기를 묻는 중이면 그것만 거두고, 아니면 닫는다.
  // 녹음 중에는 볼 수만 있고 열 수 없다. 녹음이 끝나면 다시 읽는다.
  import { tick, untrack } from 'svelte';
  import type { RecItem } from '../backend';
  import type { RecSession } from './recSession.svelte';
  import { recWhen, type Recordings } from './recordings.svelte';
  import { REC_TEXT, fmtClock } from './recText';

  let {
    list,
    session,
    docId = null,
    withPanel = false,
    back = false,
    onopen,
    ondeleted,
    onclose,
  }: {
    list: Recordings;
    session: RecSession;
    docId?: string | null;
    /** 아래에 녹음 패널이 함께 떠 있다. */
    withPanel?: boolean;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    /** 그 녹음을 열었다(패널에 초점을 준다). */
    onopen?: () => void;
    ondeleted?: (recId: string) => void;
    onclose?: () => void;
  } = $props();

  let box = $state<HTMLElement>();
  const busy = $derived(session.recording || session.state === 'starting');
  const rows = () => [...(box?.querySelectorAll<HTMLButtonElement>('button.item') ?? [])];

  /** 첫 녹음(없으면 카드)에 초점. */
  export function focus(): void {
    (rows()[0] ?? box)?.focus({ preventScroll: true });
  }

  // 처음과, 녹음이 시작·끝나거나 받아 적기가 끝나거나 탭이 바뀔 때 읽는다. 처음이면 초점을 바로 카드에
  // 두고(읽는 사이에도 Esc가 듣게), 다 읽었을 때 아직 카드에 있으면 첫 줄로 옮긴다(그사이 옮겨 선 줄이나 다른 곳은 그대로).
  let first = untrack(() => !back);
  $effect(() => {
    const [doc, now] = [docId, session.nowId && busy ? session.nowId : null];
    void session.finishing;
    untrack(() => {
      const start = first;
      first = false;
      if (start) box?.focus({ preventScroll: true });
      void list.load(doc, now).then(async () => {
        await tick();
        if (start && box && document.activeElement === box) focus();
      });
    });
  });

  // 새로 읽은 목록에서 초점이 있던 줄이 다른 묶음으로 가거나 빠지면(줄을 새로 그린다) 같은 녹음에, 없으면 첫 줄에 다시 둔다.
  let stood: string | null | undefined;
  $effect.pre(() => {
    void [list.mine, list.others, list.phase];
    const li = box?.contains(document.activeElement) ? document.activeElement?.closest('li') : null;
    stood = li ? (li.querySelector<HTMLElement>('[data-rec]')?.dataset.rec ?? untrack(() => list.asking)) : undefined;
  });
  $effect(() => {
    void [list.mine, list.others, list.phase];
    if (stood === undefined || box?.contains(document.activeElement)) return;
    const asked = stood === untrack(() => list.asking) ? box?.querySelector<HTMLButtonElement>('.sure') : null;
    const same = asked ?? rows().find((b) => b.dataset.rec === stood);
    if (same) same.focus();
    else focus();
  });

  async function open(r: RecItem) {
    if (busy) return;
    if (await session.openPast(r.recId)) onopen?.();
  }

  async function ask(r: RecItem) {
    list.asking = r.recId;
    await tick();
    box?.querySelector<HTMLButtonElement>('.sure')?.focus();
  }

  async function cancel() {
    const id = list.asking;
    list.asking = null;
    await tick();
    rows().find((b) => b.dataset.rec === id)?.focus();
  }

  async function remove(r: RecItem) {
    const at = [...list.mine, ...list.others].findIndex((x) => x.recId === r.recId);
    const gone = await list.remove(r.recId);
    if (gone) ondeleted?.(r.recId);
    await tick();
    const left = rows();
    (gone ? (left[Math.min(at, left.length - 1)] ?? box) : left.find((b) => b.dataset.rec === r.recId))?.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (list.asking !== null) void cancel();
      else onclose?.();
      return;
    }
    const all = rows();
    const i = all.indexOf(e.target as HTMLButtonElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (all.length === 0) return;
      e.preventDefault();
      const to = e.key === 'ArrowDown' ? Math.min(all.length - 1, i + 1) : Math.max(0, i - 1);
      all[to].focus();
    } else if (i >= 0 && (e.key === 'Delete' || e.key === 'Backspace')) {
      e.preventDefault();
      const r = [...list.mine, ...list.others].find((x) => x.recId === all[i].dataset.rec);
      if (r) void ask(r);
    }
  }
</script>

{#snippet group(title: string, items: RecItem[])}
  {#if items.length > 0}
    <h3>{title}</h3>
    <ul>
      {#each items as r (r.recId)}
        <li class:asking={list.asking === r.recId}>
          {#if list.asking === r.recId}
            <div class="confirm" role="alertdialog" aria-label={REC_TEXT.deleteAsk}>
              <p>{REC_TEXT.deleteAsk}</p>
              <div class="two">
                <button class="sure" disabled={list.deleting} onclick={() => void remove(r)}>{REC_TEXT.deleteSure}</button>
                <button class="ghost" onclick={() => void cancel()}>{REC_TEXT.deleteCancel}</button>
              </div>
            </div>
          {:else}
            <button class="item" data-rec={r.recId} aria-disabled={busy} title={busy ? REC_TEXT.listRecording : undefined} onclick={() => void open(r)}>
              <span class="top"><b>{recWhen(r, list.nowMs)}</b><span class="len">{fmtClock(r.ms)}</span></span>
              <span class="text" class:none={!r.firstText}>{r.firstText || (r.hasTranscript ? REC_TEXT.withTranscript : REC_TEXT.noTranscript)}</span>
              {#if r.hasSummary}<span class="tag">{REC_TEXT.hasSummary}</span>{/if}
            </button>
            <button class="del" aria-label="{recWhen(r, list.nowMs)} {REC_TEXT.delete}" title={REC_TEXT.delete} onclick={() => void ask(r)}>
              <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.8 4.4h10.4M6.2 4.2V2.8h3.6v1.4M4.2 4.6l.6 8.6h6.4l.6-8.6M6.8 7v3.8M9.2 7v3.8" /></svg>
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

<!-- 안의 단추가 키보드 길이다. 바깥 상자는 ↑↓·Delete·Esc만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<section data-floats class="list glass card" class:with-panel={withPanel} bind:this={box} tabindex="-1" {onkeydown} aria-label={REC_TEXT.list} data-testid="rec-list">
  <header><h2>{REC_TEXT.list}</h2><button class="close" onclick={() => onclose?.()}>{REC_TEXT.close}<span class="keycap">{REC_TEXT.closeKey}</span></button></header>
  {#if busy}<p class="note">{REC_TEXT.listRecording}</p>{/if}
  <div class="body">
    {#if list.phase === 'loading'}
      <p class="sub">{REC_TEXT.listLoading}</p>
    {:else if list.phase === 'failed'}
      <p class="sub" role="status">{REC_TEXT.listFailed}</p>
    {:else if list.empty}
      <p class="sub" data-testid="rec-list-empty">{REC_TEXT.listEmpty}</p>
    {:else}
      {@render group(REC_TEXT.listMine, list.mine)}
      {@render group(REC_TEXT.listOthers, list.others)}
    {/if}
  </div>
</section>

<style>
  .list {
    --warn: #ffb02e;
    position: absolute;
    right: 16px;
    top: 84px;
    width: 264px;
    max-height: calc(100% - 196px);
    padding: 14px 12px;
    border-radius: 22px;
    background: var(--glass-card);
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    word-break: keep-all;
    overflow-wrap: anywhere;
  }
  :global([data-theme='holo']) .list { --warn: #c2410c; }
  .list.with-panel { max-height: calc(100% - 196px - 246px); }
  .list:focus { outline: none; }
  .list:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 0 4px; }
  h2 { margin: 0; font-size: 15px; font-weight: 700; }
  h3 { margin: 10px 4px 4px; font-size: 12px; font-weight: 700; color: var(--sub); }
  h3:first-child { margin-top: 0; }
  p { margin: 0; }
  .note { font-size: 12.5px; line-height: 1.45; padding: 8px 10px; border-radius: 12px; background: var(--inset); }
  .sub { padding: 2px 4px 6px; font-size: 13px; line-height: 1.55; color: var(--sub); }
  .body { min-height: 0; overflow-y: auto; }
  ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 2px; }
  li { position: relative; border-radius: 12px; }
  button { all: unset; box-sizing: border-box; cursor: pointer; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .item { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; width: 100%; padding: 8px 38px 8px 10px; border-radius: 12px; }
  .item:hover:not([aria-disabled='true']), .item:focus-visible { background: var(--inset); }
  .item[aria-disabled='true'] { cursor: default; opacity: 0.65; }
  .top { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; font-size: 14px; white-space: nowrap; }
  .len { font-size: 12px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .text { max-width: 100%; font-size: 13px; line-height: 1.4; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .text.none { color: var(--sub); }
  .tag { margin-top: 2px; padding: 0 7px; height: 18px; line-height: 18px; border-radius: 7px; font-size: 11px; font-weight: 700; color: var(--accent); background: var(--inset); }
  .del { position: absolute; right: 6px; top: 7px; width: 28px; height: 28px; border-radius: 9px; display: grid; place-items: center; color: var(--sub); }
  .del:hover { color: var(--warn); background: var(--keycap); }
  .confirm { padding: 10px; border-radius: 12px; background: var(--inset); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--warn) 55%, transparent); }
  .confirm p { font-size: 12.5px; line-height: 1.45; }
  .two { display: flex; gap: 8px; margin-top: 8px; }
  .sure, .ghost, .close { height: 28px; padding: 0 10px; border-radius: 10px; display: inline-flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 700; white-space: nowrap; }
  .sure { color: var(--warn); background: var(--keycap); }
  .sure:disabled { opacity: 0.5; }
  .ghost { color: var(--accent); }
  .ghost:hover, .close:hover { background: var(--keycap); }
  .close { color: var(--sub); padding: 0 6px; }
  @media (max-width: 1239px) {
    .list { top: auto; bottom: 110px; width: 240px; max-height: min(440px, calc(100% - 194px)); }
    .list.with-panel { bottom: 290px; max-height: calc(100% - 374px); }
  }
</style>

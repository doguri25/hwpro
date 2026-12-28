<script lang="ts">
  // 기한과 할 일 목록(`/공문`): 오른쪽 위 카드. 고른 줄의 글을 종이에 보인다. 읽기만 한다.
  // 글쇠는 메모 목록(`MemoCard.svelte`)과 같다: ↑↓ 옮기기, Enter(또는 고른 줄을 한 번 더 누르기) 그 자리로, Esc 닫기.
  // 맨 아래 줄은 AI로 할 일 정리하기다: Enter나 한 번 누르기로 보낼 글을 보인다. 답을 기다리는 동안의 Esc는 그만두기다.
  import { onMount } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import type { BriefRow } from './briefRows';
  import type { BriefSession } from './briefSession.svelte';
  import { BRIEF_TEXT } from './briefText';
  import type { BriefAsk, DocDue } from '../protocol';
  import { repeats } from '../heldKey';

  let { session, back = false, onclose }: {
    session: BriefSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onclose: () => void;
  } = $props();

  let list = $state<HTMLElement>();
  const rows = $derived(session.rows);
  const brief = $derived(session.brief);
  const held = $derived(session.shown?.dues.length ?? 0);
  const total = $derived(session.shown?.total ?? 0);
  const sure = $derived(session.shown?.sureTotal ?? 0);
  const title = $derived(BRIEF_TEXT.title(sure, brief?.asks.length));
  // 여기서부터가 살펴볼 날짜고, 맨 끝은 AI 줄이다.
  const last = $derived(rows.length - 1);
  const firstLook = $derived(rows.findIndex((r) => r.kind === 'due' && !r.due.sure));
  const tops = $derived(rows.slice(0, firstLook < 0 ? last : firstLook));
  const looks = $derived(firstLook < 0 ? [] : rows.slice(firstLook, last));
  const outside = $derived(session.shown?.outside ?? 0);
  const about = $derived([brief?.from?.text, brief?.title?.text].filter(Boolean).join(' · '));

  export function focus(): void {
    list?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  $effect(() => {
    list?.querySelector(`#due-${session.at}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  // 살피지 않은 글과 잘린 목록, AI의 답에 대한 말은 낭독기에도 들려야 한다.
  const notes = $derived([total > held && 'brief-capped', outside > 0 && 'brief-unseen', brief && 'brief-ai'].filter(Boolean).join(' '));
  /** AI의 답에 대한 말. */
  const said = $derived(
    brief
      ? [
          BRIEF_TEXT.written(brief.asks.length, !!brief.gist),
          sure === 0 ? BRIEF_TEXT.none : '',
          brief.more > 0 ? BRIEF_TEXT.more(brief.more) : '',
          session.changed ? BRIEF_TEXT.changed : '',
        ].filter(Boolean).join(' ')
      : '',
  );
  /** 카드를 띄운 채 기다렸다. */
  let waited = $state(false);
  $effect(() => {
    if (session.waiting) waited = true;
  });
  const heard = $derived(session.waiting ? BRIEF_TEXT.waiting : waited && brief ? BRIEF_TEXT.done(brief.asks.length) : '');

  function go() {
    const done = onclose;
    const went = session.go();
    if (went === true) done();
    else if (went) void went.then((closed) => closed && done());
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const to = { ArrowDown: session.at + 1, ArrowUp: session.at - 1, Home: 0, End: last }[e.key];
    if (to !== undefined) session.select(to);
    else if (e.key === 'Enter' && !repeats(e)) go();
    else if (e.key === 'Escape') {
      if (!session.giveUp(session.docId)) onclose();
    }
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** AI 줄은 한 번만 눌러도 된다. */
  function press(i: number) {
    const again = i === session.at;
    if (!again) session.select(i);
    if (again || i === last) go();
  }
</script>

{#snippet due(d: DocDue, text: string | undefined, asks: BriefAsk[], tag: string)}
  <strong>{d.text}</strong>
  {#if tag}<span class="tag">{tag}</span>{/if}
  {#if text}<p class="text">{text}</p>{/if}
  {#each asks as a, k (k)}
    <p class="do"><b>{BRIEF_TEXT.what}</b> {a.what}</p>
    {@render meta(a)}
  {/each}
{/snippet}

<!-- 담당과 낼 곳: 문서에서 잘라 낸 글이다. -->
{#snippet meta(a: BriefAsk)}
  {#if a.who || a.where}
    <p class="meta">
      {#if a.who}<span><b>{BRIEF_TEXT.who}</b> {a.who.text}</span>{/if}
      {#if a.where}<span><b>{BRIEF_TEXT.where}</b> {a.where.text}</span>{/if}
    </p>
  {/if}
{/snippet}

{#snippet row(r: BriefRow, i: number)}
  <!-- 글쇠는 목록이 받는다. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <li id="due-{i}" role="option" aria-selected={i === session.at} class={r.kind} onclick={() => press(i)}>
    {#if r.kind === 'due'}
      {@render due(r.due, r.due.label, r.asks, r.other ? BRIEF_TEXT.other : '')}
    {:else if r.kind === 'ai'}
      {session.waiting ? BRIEF_TEXT.waiting : brief ? BRIEF_TEXT.again : BRIEF_TEXT.ask}
    {:else if !r.ask.grounded}
      <strong>{r.ask.what}</strong>
      <p class="text">{BRIEF_TEXT.ungrounded}</p>
    {:else if r.ask.due}
      {@render due(r.ask.due, r.ask.due.label || r.ask.quote?.text, [r.ask], !r.ask.ruled ? BRIEF_TEXT.picked : session.changed ? BRIEF_TEXT.before : '')}
    {:else}
      <strong>{r.ask.what}</strong>
      <p class="text">{r.ask.quote?.text}</p>
      {@render meta(r.ask)}
    {/if}
  </li>
{/snippet}

<!-- 제목이나 빈 곳을 눌러도 초점이 카드에 남아 적힌 글쇠가 듣는다(Tab으로는 멈추지 않는다). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<section class="card glass" aria-label={title} tabindex="-1" {onkeydown} data-testid="brief-card">
  <h2>{title}</h2>
  {#if about}<p class="about">{about}</p>{/if}
  {#if brief?.gist}<p class="gist"><b>{BRIEF_TEXT.gist}</b> {brief.gist}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
  <ul bind:this={list} role="listbox" tabindex="0" aria-label={title} aria-activedescendant="due-{session.at}" aria-describedby={notes || undefined}>
    {#each tops as r, i (i)}
      {@render row(r, i)}
    {/each}
    {#if looks.length > 0}
      <li role="group" aria-labelledby="brief-look" class="look">
        <p id="brief-look" class="head" role="presentation">{BRIEF_TEXT.look}</p>
        <ul role="presentation">
          {#each looks as r, i (i)}
            {@render row(r, firstLook + i)}
          {/each}
        </ul>
      </li>
    {/if}
    {#if rows[last]}{@render row(rows[last], last)}{/if}
  </ul>
  {#if brief}<p class="note" id="brief-ai">{said}</p>{/if}
  {#if total > held}<p class="note" id="brief-capped">{BRIEF_TEXT.capped(held)}</p>{/if}
  {#if outside > 0}<p class="note" id="brief-unseen">{BRIEF_TEXT.unseen}</p>{/if}
  <p class="note">{BRIEF_TEXT.help}</p>
  <Announce text={heard} />
</section>

<style>
  .card {
    position: absolute; right: 39px; top: 96px; width: 306px; max-height: min(560px, calc(100vh - 230px));
    display: flex; flex-direction: column; padding: 18px 14px 14px; border-radius: 24px; background: var(--glass-card); z-index: 3;
  }
  .card:focus { outline: none; }
  h2 { margin: 0 7px 10px; font-size: 17px; line-height: 1.25; font-weight: 700; }
  ul { flex: 1 1 auto; min-height: 0; overflow: auto; margin: 0; padding: 0; list-style: none; border-radius: 13px; }
  ul:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  li[role='option'] { padding: 9px 11px; border-radius: 11px; cursor: pointer; }
  .look ul { overflow: visible; border-radius: 0; }
  .head { margin: 8px 11px 2px; padding-top: 9px; border-top: 1px solid var(--inset); font-size: 11px; line-height: 16px; color: var(--sub); }
  .look li strong { font-weight: 500; color: var(--sub); }
  li[aria-selected='true'] { background: var(--inset); }
  p { margin: 0; overflow-wrap: anywhere; }
  li strong { display: block; overflow-wrap: anywhere; font-size: 14px; line-height: 20px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .text {
    margin-top: 2px; font-size: 12px; line-height: 18px; color: var(--sub);
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden;
  }
  /* 자리가 모자라면 목록만 줄어든다. */
  h2, .about, .gist, .note { flex: none; }
  .about { margin: 0 7px 4px; font-size: 12px; line-height: 17px; font-weight: 700; }
  .gist { margin: 0 7px 9px; font-size: 12px; line-height: 18px; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 4; line-clamp: 4; overflow: hidden; }
  .do { margin-top: 4px; font-size: 13px; line-height: 19px; }
  .meta { margin-top: 1px; font-size: 12px; line-height: 18px; color: var(--sub); }
  .meta span { display: inline-block; margin-right: 10px; }
  .gist b, .do b, .meta b { margin-right: 3px; font-size: 11px; font-weight: 700; color: var(--sub); }
  .tag { display: inline-block; margin: 3px 0 1px; padding: 0 7px; border-radius: 6px; box-shadow: inset 0 0 0 1px var(--keycap); font-size: 11px; line-height: 18px; font-weight: 700; color: var(--sub); }
  li.ai { margin-top: 8px; font-size: 13px; line-height: 19px; font-weight: 700; box-shadow: inset 0 0 0 1px var(--keycap); }
  .note { margin: 9px 7px 0; font-size: 11px; line-height: 16px; color: var(--sub); }
</style>

<script lang="ts">
  // 양식 채우기(`/채우기`): 오른쪽 위 카드. 위에 자료를 적거나 붙여 넣으면 아래 빈칸들에 값이 들고, 고른 것만 한 번에 문서에 넣는다.
  // 글쇠: 빈칸에서 Enter는 다음 빈칸(마지막이면 넣기 단추), Ctrl/⌘+Enter는 어디서나 넣기, Esc는 닫기(AI의 답을 기다리는 동안은 그만두기).
  // 적던 것은 닫아도 남는다.
  import { onMount } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import { repeats } from '../heldKey';
  import { BLANKS_MAX, TEXT_MAX, type FormSession } from './formSession.svelte';
  import { FORM_TEXT } from './formText';

  let { session, back = false, onclose }: {
    session: FormSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onclose: () => void;
  } = $props();

  let source = $state<HTMLTextAreaElement>();
  let list = $state<HTMLElement>();
  let putter = $state<HTMLButtonElement>();
  const rows = $derived(session.rows);
  const on = $derived(session.chosen.length);
  const sheet = $derived(session.shown);

  export function focus(): void {
    source?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  const fields = () => [...(list?.querySelectorAll('textarea') ?? [])];

  /** 글이 길면 칸이 아래로 자란다. */
  function grow(text: string) {
    return (node: HTMLTextAreaElement) => {
      void text;
      node.style.height = 'auto';
      if (node.scrollHeight > 0) node.style.height = `${node.scrollHeight}px`;
    };
  }

  function put() {
    const done = onclose;
    void session.put().then((ok) => ok && done());
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229 || e.altKey) return;
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === 'Enter' && mod) {
      if (!repeats(e)) put();
    } else if (e.key === 'Escape' && !mod && !e.shiftKey) {
      if (!session.giveUp(session.docId)) onclose();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** 빈칸의 Enter: 값은 한 줄이다. */
  function onvalue(e: KeyboardEvent, i: number) {
    if (e.key !== 'Enter' || e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    e.stopPropagation();
    if (repeats(e)) return;
    (fields()[i + (e.shiftKey ? -1 : 1)] ?? (e.shiftKey ? source : putter))?.focus();
  }

  /** 카드가 떠 있는 동안 기다렸다. */
  let waited = $state(false);
  $effect(() => {
    if (session.waiting) waited = true;
  });
  const heard = $derived(session.waiting ? FORM_TEXT.waiting : waited ? session.note : '');
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="card glass" aria-label={FORM_TEXT.title} {onkeydown} data-testid="form-card">
  <header>
    <h2>{FORM_TEXT.title}</h2>
    <span class="count" data-testid="form-count">{FORM_TEXT.count(on, rows.length)}</span>
  </header>
  <textarea
    class="source"
    bind:this={source}
    value={session.text}
    oninput={(e) => session.type(e.currentTarget.value)}
    rows="4"
    maxlength={TEXT_MAX}
    placeholder={FORM_TEXT.sourceHint}
    aria-label={FORM_TEXT.source}
    data-testid="form-source"
  ></textarea>
  {#if session.trouble}<p class="note warn">{session.trouble}</p>{/if}
  <ul bind:this={list} aria-label={FORM_TEXT.list}>
    {#each rows as r, i (r.key)}
      <li class:at={i === session.at} class:off={!r.on} data-testid="form-row">
        <input type="checkbox" checked={r.on} disabled={r.value.trim() === ''} aria-label={FORM_TEXT.pick(r.name)} onchange={(e) => session.pick(r.key, e.currentTarget.checked)} />
        <div class="cell">
          <span class="name">{r.name}{#if r.by === 'ai'}<span class="tag" class:look={!r.sure}>{r.sure ? FORM_TEXT.ai : FORM_TEXT.check}</span>{/if}{#if r.theirs}<span class="tag look" data-testid="form-theirs">{FORM_TEXT.theirs(r.theirs)}</span>{/if}</span>
          <textarea
            value={r.value}
            rows="1"
            aria-label={r.name}
            oninput={(e) => session.fill(r.key, e.currentTarget.value)}
            onfocus={() => session.look(i)}
            onkeydown={(e) => onvalue(e, i)}
            {@attach grow(r.value)}
          ></textarea>
        </div>
      </li>
    {/each}
  </ul>
  {#if session.note && !session.waiting}<p class="note" data-testid="form-note">{session.note}</p>{/if}
  {#if sheet && sheet.unclear.length > 0}<p class="note" data-testid="form-unclear">{FORM_TEXT.unclear(sheet.unclear)}</p>{/if}
  {#if sheet && sheet.spare.length > 0}<p class="note" data-testid="form-spare">{FORM_TEXT.spare(sheet.spare)}</p>{/if}
  {#if sheet && sheet.over > 0}<p class="note" data-testid="form-over">{FORM_TEXT.over(sheet.over)}</p>{/if}
  {#if sheet && sheet.locked > 0}<p class="note">{FORM_TEXT.locked(sheet.locked)}</p>{/if}
  {#if rows.length >= BLANKS_MAX}<p class="note">{FORM_TEXT.capped(BLANKS_MAX)}</p>{/if}
  <footer>
    <button class="ask" disabled={!session.open || session.waiting} onclick={() => void session.ask()} data-testid="form-ask">
      {session.waiting ? FORM_TEXT.waiting : session.asked ? FORM_TEXT.again : FORM_TEXT.ask}
    </button>
    <button class="put" bind:this={putter} disabled={on === 0 || session.busy} onclick={put} data-testid="form-put">{FORM_TEXT.put(on)}</button>
  </footer>
  <p class="note help">{FORM_TEXT.help}</p>
  <Announce text={heard} />
</section>

<style>
  .card {
    position: absolute; right: 39px; top: 96px; width: 344px; max-height: min(660px, calc(100vh - 210px)); box-sizing: border-box;
    display: flex; flex-direction: column; padding: 18px 14px 13px; border-radius: 24px; background: var(--glass-card); z-index: 3;
  }
  header { flex: none; display: flex; align-items: baseline; gap: 10px; margin: 0 7px 10px; }
  h2 { flex: 1; margin: 0; font-size: 17px; line-height: 1.25; font-weight: 700; }
  .count { font-size: 12px; color: var(--sub); font-variant-numeric: tabular-nums; }
  textarea {
    box-sizing: border-box; width: 100%; resize: none; border: 0; border-radius: 11px; background: var(--inset); color: inherit;
    font: inherit; font-size: 14px; line-height: 20px;
  }
  textarea:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .source { flex: none; min-height: 98px; padding: 9px 11px; }
  .source::placeholder { color: var(--sub); }
  ul { flex: 1 1 auto; min-height: 88px; overflow: auto; margin: 10px 0 0; padding: 2px; list-style: none; }
  li { display: flex; align-items: flex-start; gap: 9px; padding: 6px 7px 7px; border-radius: 12px; }
  li.at { box-shadow: inset 0 0 0 1px var(--keycap); }
  input { flex: none; width: 17px; height: 17px; margin: 24px 0 0; accent-color: var(--accent); }
  .cell { flex: 1; min-width: 0; }
  .name { display: block; margin: 0 2px 3px; font-size: 12px; line-height: 16px; font-weight: 700; color: var(--sub); overflow-wrap: anywhere; }
  li textarea { display: block; overflow: hidden; padding: 5px 9px; border-radius: 9px; }
  li.off textarea { color: var(--sub); }
  .tag { display: inline-block; margin-left: 6px; padding: 0 6px; border-radius: 6px; box-shadow: inset 0 0 0 1px var(--keycap); font-size: 11px; line-height: 16px; }
  .tag.look { box-shadow: inset 0 0 0 1px var(--accent); color: var(--text); }
  .note { flex: none; margin: 8px 7px 0; font-size: 11.5px; line-height: 16px; color: var(--sub); overflow-wrap: anywhere; word-break: keep-all; }
  .warn { color: var(--text); font-weight: 700; }
  footer { flex: none; display: flex; gap: 8px; margin-top: 11px; }
  button {
    all: unset; box-sizing: border-box; min-height: 38px; padding: 6px 14px; border-radius: 13px; display: flex; align-items: center; justify-content: center;
    font-size: 13.5px; line-height: 18px; font-weight: 700; text-align: center; cursor: pointer;
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  button:disabled { opacity: 0.45; cursor: default; }
  .ask { flex: 1; background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
  .put { flex: none; min-width: 104px; background: var(--grad); color: var(--on-grad); }
  .help { text-align: center; }
</style>

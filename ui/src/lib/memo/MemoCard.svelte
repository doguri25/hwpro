<script lang="ts">
  // 메모 카드(`/메모`): 오른쪽 위. 목록은 고른 메모가 걸린 글을 종이에 보인다. ↑↓ 옮기기, Enter(또는 고른 줄을 한 번 더 누르기)
  // 그 자리에 커서를 두고 닫기, F2 고치기, Delete 지우기, Ctrl/Cmd+Z 되돌리기, Esc 닫기. 고치는 동안에는 글 칸만 보이고 Enter 고치기, Esc 목록으로다.
  // 글을 골라 열면 달기 카드다: Enter 달기, Shift+Enter 줄 바꿈, Esc 버리고 닫기.
  import { onMount, tick } from 'svelte';
  import type { MemoSession } from './memoSession.svelte';
  import { MEMO_TEXT } from './memoText';
  import { repeats } from '../heldKey';

  let { session, back = false, onclose }: {
    session: MemoSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    /** `entered`: 카드의 Enter로 달고 닫았다. */
    onclose: (entered?: boolean) => void;
  } = $props();

  let list = $state<HTMLElement>();
  let field = $state<HTMLTextAreaElement>();
  let words = $state<HTMLTextAreaElement>();
  let card = $state<HTMLElement>();
  const memos = $derived(session.shown?.memos ?? []);
  const total = $derived(session.shown?.total ?? 0);

  export function focus(): void {
    (field ?? words ?? list)?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  $effect(() => {
    list?.querySelector(`#memo-${session.at}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  function go() {
    if (session.go()) onclose();
  }

  /** 달기 카드의 글쇠. 조합 중의 Enter·Esc는 글자를 끝맺는 것이다. */
  function onfield(e: KeyboardEvent) {
    if (e.key !== 'Enter') session.release();
    if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (e.key === 'Enter') {
      // 카드를 연 Enter를 누르고 있는 것은 듣지 않는다.
      // 달리는 사이 다른 곳으로 갔으면 초점을 가져오지 않는다.
      if (!repeats(e)) void session.submit().then((done) => done && (document.activeElement === field ? onclose(true) : session.close()));
    } else if (e.key === 'Escape') {
      session.discard();
      onclose();
    }
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** 지금 메모를 고친다. */
  async function edit() {
    if (!session.edit()) return;
    await tick();
    words?.focus({ preventScroll: true });
    words?.setSelectionRange(words.value.length, words.value.length);
  }

  // 고치기를 마쳤거나 그만두었거나 고치던 메모가 없어졌다: 글 칸과 함께 초점이 사라졌으면 목록이 다시 글쇠를 듣는다.
  let wrote = false;
  $effect(() => {
    if (session.editing) wrote = true;
    else if (wrote && list) {
      wrote = false;
      if (document.activeElement === document.body) list.focus({ preventScroll: true });
    }
  });

  /** 지금 메모를 지운다. 남은 메모가 없으면 카드를 닫는다. */
  async function remove() {
    const close = onclose;
    if (!(await session.remove())) return;
    await tick();
    // 지우는 사이 다른 곳으로 갔으면 초점을 가져오지 않는다.
    const here = document.activeElement === document.body || !!card?.contains(document.activeElement);
    if (!here) return;
    if (session.shown) list?.focus({ preventScroll: true });
    else close();
  }

  /** 고치는 칸의 글쇠. */
  function onwords(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (e.key === 'Enter') {
      if (!repeats(e)) void session.saveEdit();
    } else if (e.key === 'Escape') {
      session.stopEdit();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  function onkeydown(e: KeyboardEvent) {
    if (!e.isComposing && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.code === 'KeyZ') {
      session.undo();
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    // 단추에 초점이 있으면 Enter는 그 단추의 것이다.
    if (e.key === 'Enter' && (e.target as Element).closest('button')) return;
    const to = { ArrowDown: session.at + 1, ArrowUp: session.at - 1, Home: 0, End: memos.length - 1 }[e.key];
    if (to !== undefined) session.select(to);
    else if (e.key === 'Enter' && !repeats(e)) go();
    else if (e.key === 'F2') void edit();
    else if ((e.key === 'Delete' || e.key === 'Backspace') && !repeats(e)) void remove();
    else if (e.key === 'Escape') onclose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

{#if session.draft}
  <section class="card glass" aria-label={MEMO_TEXT.addTitle} data-testid="memo-card">
    <h2>{MEMO_TEXT.addTitle}</h2>
    {#if session.draft.quote.trim()}<p class="quote target">{session.draft.quote}</p>{/if}
    <textarea
      bind:this={field}
      bind:value={session.text}
      rows="4"
      maxlength="8000"
      aria-label={MEMO_TEXT.field}
      onkeydown={onfield}
      oninput={() => session.release()}
      onpointerdown={() => session.release()}
    ></textarea>
    <p class="note">{MEMO_TEXT.addHelp}</p>
  </section>
{:else if session.editing}
  <section bind:this={card} class="card glass" aria-label={MEMO_TEXT.editTitle} data-testid="memo-card">
    <h2>{MEMO_TEXT.editTitle}</h2>
    {#if session.editing.quote.trim()}<p class="quote target">{session.editing.quote}</p>{/if}
    <textarea bind:this={words} bind:value={session.words} rows="4" maxlength="8000" aria-label={MEMO_TEXT.field} onkeydown={onwords}></textarea>
    <p class="note">{MEMO_TEXT.editHelp}</p>
  </section>
{:else}
  <!-- 제목이나 빈 곳을 눌러도 초점이 카드에 남아 적힌 글쇠가 듣는다(Tab으로는 멈추지 않는다). -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <section bind:this={card} class="card glass" aria-label={MEMO_TEXT.title(total)} tabindex="-1" {onkeydown} data-testid="memo-card">
    <h2>{MEMO_TEXT.title(total)}</h2>
    <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
    <ul
      bind:this={list}
      role="listbox"
      tabindex="0"
      aria-label={MEMO_TEXT.title(total)}
      aria-activedescendant="memo-{session.at}"
    >
      {#each memos as m, i (i)}
        <!-- 글쇠는 목록이 받는다. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li id="memo-{i}" role="option" aria-selected={i === session.at} onclick={() => (i === session.at ? go() : session.select(i))}>
          <p class="where">
            <span>{m.start === null ? MEMO_TEXT.nowhere : m.page === null ? '' : MEMO_TEXT.page(m.page + 1)}</span>
            {#if m.author}<span class="who">{m.author}</span>{/if}
          </p>
          {#if m.quote.trim()}<p class="quote">{m.quote}</p>{/if}
          <p class="text">{m.text || MEMO_TEXT.empty}</p>
        </li>
      {/each}
    </ul>
    {#if total > memos.length}<p class="note">{MEMO_TEXT.capped(memos.length)}</p>{/if}
    {#if session.current?.start}
      <div class="acts">
        {#each [{ name: MEMO_TEXT.edit, off: session.current.noEdit, run: edit }, { name: MEMO_TEXT.drop, off: session.current.noDrop, run: remove }] as act (act.name)}
          <!-- 할 수 없는 것도 눌린다: 까닭을 말한다. -->
          <button type="button" aria-disabled={!!act.off} title={act.off && MEMO_TEXT.fixed[act.off]} onclick={() => void act.run()}>{act.name}</button>
        {/each}
      </div>
    {/if}
    <p class="note">{session.current?.start ? MEMO_TEXT.helpEdit : MEMO_TEXT.help}</p>
  </section>
{/if}

<style>
  .card {
    position: absolute; right: 39px; top: 96px; width: 306px; max-height: min(560px, calc(100vh - 230px));
    display: flex; flex-direction: column; padding: 18px 14px 14px; border-radius: 24px; background: var(--glass-card); z-index: 3;
  }
  .card:focus { outline: none; }
  h2 { margin: 0 7px 10px; font-size: 17px; line-height: 1.25; font-weight: 700; }
  ul { flex: 1 1 auto; min-height: 0; overflow: auto; margin: 0; padding: 0; list-style: none; border-radius: 13px; }
  ul:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  li { padding: 9px 11px; border-radius: 11px; cursor: pointer; }
  li[aria-selected='true'] { background: var(--inset); }
  p { margin: 0; overflow-wrap: anywhere; }
  .where { display: flex; justify-content: space-between; gap: 10px; font-size: 11px; line-height: 16px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .who { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .quote {
    margin: 2px 0 3px; font-size: 12px; line-height: 18px; color: var(--sub);
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden;
  }
  .text { font-size: 14px; line-height: 20px; white-space: pre-wrap; }
  .acts { display: flex; gap: 6px; margin: 9px 0 0; }
  .acts button {
    flex: 1; padding: 7px 11px; border: 0; border-radius: 11px; background: var(--inset); color: inherit;
    font: inherit; font-size: 13px; line-height: 18px; cursor: pointer;
  }
  .acts button[aria-disabled='true'] { color: var(--sub); opacity: 0.6; }
  .acts button:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .note { margin: 9px 7px 0; font-size: 11px; line-height: 16px; color: var(--sub); }
  .target { margin: 0 7px 8px; }
  textarea {
    width: 100%; min-height: 84px; resize: none; padding: 9px 11px; border: 0; border-radius: 11px;
    background: var(--inset); color: inherit; font: inherit; font-size: 14px; line-height: 20px;
  }
  textarea:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
</style>

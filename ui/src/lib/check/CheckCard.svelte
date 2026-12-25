<script lang="ts">
  // 표기 검사 카드: AI 제안 카드와 같은 `chrome/Suggestion.svelte`에 지금 곳 하나를 보인다.
  // Enter 고치고 다음으로, → 다음(← 앞), Esc 닫기, Ctrl/Cmd+Z 되돌리기. 초점은 늘 Enter가 할 일의 단추에 둔다.
  import { tick, untrack } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import type { CheckSession } from './checkSession.svelte';
  import { CHECK_TEXT, RULE_NAME, findingNote } from './checkText';
  import { repeats } from '../heldKey';

  let { session, back = false, onclose }: {
    session: CheckSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onclose: () => void;
  } = $props();

  let box = $state<HTMLElement>();
  const f = $derived(session.current);
  const fixable = $derived(f !== null && session.fixable(f));
  const sure = $derived(session.sure.length);
  const total = $derived(session.shown?.total ?? 0);
  const rows = $derived(
    f === null
      ? []
      : f.fix === null
        ? [{ name: CHECK_TEXT.found, text: f.text, after: true }]
        : [
            { name: CHECK_TEXT.before, text: f.text },
            { name: CHECK_TEXT.after, text: f.fix, after: true },
          ],
  );
  const note = $derived(f ? findingNote(f, session.editable) : '');
  const extra = $derived([
    ...(total > 1 ? [{ text: CHECK_TEXT.next, key: '→', onclick: () => session.next() }] : []),
    ...(sure > 0 ? [{ text: CHECK_TEXT.all, count: sure, label: CHECK_TEXT.allLabel(sure), onclick: () => void session.fixAll() }] : []),
  ]);

  /** 고칠 수 있으면 "고치기", 아니면 "다음"(없으면 "닫기") 단추에 초점을 준다. */
  export function focus(): void {
    (box?.querySelector<HTMLElement>('button.ok') ?? box?.querySelector<HTMLElement>('button'))?.focus({ preventScroll: true });
  }

  // 처음 뜰 때, 그리고 카드 안에 초점이 있는 채 보이는 곳이 바뀔 때 초점을 맞춘다. 종이에서 글을 치는 중이면 빼앗지 않는다.
  let fresh = true;
  const returned = untrack(() => back);
  $effect(() => {
    void session.shown;
    void session.at;
    const mine = fresh ? !returned : (untrack(() => box)?.contains(document.activeElement) ?? false) || document.activeElement === document.body;
    fresh = false;
    if (mine) void tick().then(focus);
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    const mod = e.ctrlKey || e.metaKey;
    const plain = !mod && !e.altKey && !e.shiftKey;
    if (e.key === 'Escape') onclose();
    else if (plain && e.key === 'ArrowRight') session.next();
    else if (plain && e.key === 'ArrowLeft') session.next(-1);
    else if (mod && !e.altKey && !e.shiftKey && e.code === 'KeyZ') session.undo();
    // 카드의 글을 눌러 초점이 단추에 없어도 적힌 Enter가 듣는다.
    else if (plain && e.key === 'Enter' && !repeats(e) && fixable && !(e.target as Element).closest('button')) void session.fix();
    // 누르고 있는 Enter가 보지 않은 곳까지 고치지 않게 한다.
    else if (!(e.key === 'Enter' && repeats(e))) return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- 카드 안 단추가 키보드 길이다. 바깥 상자는 글쇠만 받는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="check-card" bind:this={box} {onkeydown} data-testid="check-card">
  {#if f}
    <Suggestion
      label={CHECK_TEXT.label(session.at, total)}
      title={RULE_NAME[f.rule]}
      {rows}
      {note}
      accept={fixable ? CHECK_TEXT.fix : null}
      cancel={CHECK_TEXT.close}
      {extra}
      onaccept={() => void session.fix()}
      oncancel={onclose}
    />
    <Announce text={`${CHECK_TEXT.label(session.at, total)}. ${RULE_NAME[f.rule]}. ${rows.map((r) => `${r.name} ${r.text}`).join(', ')}. ${note ?? ''}`} />
  {/if}
</div>

<style>
  .check-card { display: contents; }
</style>

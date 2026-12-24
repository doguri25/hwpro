<script lang="ts">
  // 제안 카드(첫 바퀴 D3): `chrome/Suggestion.svelte`에 지금 곳 하나를 보인다(표기 검사 카드와 같은 몸짓).
  // Enter는 아직 보지 않은 곳이 있으면 다음, 다 봤으면 반영. → ← 다른 곳, Delete 빼기·다시 넣기, Esc 닫기(문서·기록 그대로).
  import { untrack } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import { partsOf, type Part } from './aiParts';
  import type { AiSession } from './aiSession.svelte';
  import { AI_TEXT } from './aiText';
  import { mayTake, typing } from './cardFocus';

  let { session, onaccept, onclose }: { session: AiSession; onaccept: () => void; onclose: () => void } = $props();

  /** 이보다 긴 글은 그 줄만 따로 굴려 본다(글자 수). */
  const LONG = 60;

  let box = $state<HTMLElement>();
  /** 카드 안에 초점이 있다: 적어 둔 글쇠가 듣는다. */
  let inside = $state(false);
  const resp = $derived(session.shown?.resp ?? null);
  const change = $derived(resp?.changes[session.at] ?? null);
  const many = $derived(session.total > 1);
  const more = $derived(session.left > 0 && session.unseen !== -1);
  const skipped = $derived(session.out.has(session.at));
  const rows = $derived.by(() => {
    if (!change) return [];
    const { before, after } = partsOf(change);
    const row = (name: string, parts: Part[]) => {
      const text = parts.map((p) => p.text).join('');
      return { name, text, parts, long: text.length > LONG };
    };
    return [row(AI_TEXT.before, before), { ...row(AI_TEXT.after, after), after: true }];
  });
  const note = $derived(
    [
      skipped ? AI_TEXT.skipped : change?.reason,
      resp?.note,
      resp?.dropped ? AI_TEXT.dropped(resp.dropped) : '',
      resp?.more ? AI_TEXT.more(resp.more) : '',
    ].filter(Boolean).join(' '),
  );
  const label = $derived(AI_TEXT.cardLabel(session.at, session.total));
  const title = $derived(AI_TEXT.cardTitle(session.left, session.total));

  /** 막대나 종이에서 카드로 부른다. 방금 친 Enter의 끝이 카드의 단추를 누르지 않게 그린 때를 새로 잰다. */
  export function call(): void {
    session.drawn();
    focus();
  }

  /** 카드의 Enter 단추에 초점을 준다. */
  function focus(): void {
    box?.querySelector<HTMLButtonElement>('button.ok')?.focus({ preventScroll: true });
  }

  // 뜰 때, 그리고 카드 안에 초점이 있는 채 보이는 곳이 바뀔 때 초점을 맞춘다. 앞의 카드가 닫히며 돌려놓는 초점보다 늦게, 그릴 때 한다.
  let first = true;
  $effect(() => {
    void session.at;
    void session.out;
    const el = document.activeElement;
    const [fresh, mine] = [first, first ? mayTake(undefined) : el === document.body || !!untrack(() => box)?.contains(el)];
    first = false;
    const frame = requestAnimationFrame(() => {
      if ((mine || (fresh && mayTake(box))) && !typing(session.shown?.editor.composing ?? '')) focus();
    });
    return () => cancelAnimationFrame(frame);
  });

  // 지금 곳을 화면에 그린 때를 세션에 알린다: 그때부터 본 것이다.
  $effect(() => {
    void session.at;
    const frame = requestAnimationFrame(() => session.drawn());
    return () => {
      cancelAnimationFrame(frame);
      session.undrawn();
    };
  });

  function onkeydown(e: KeyboardEvent) {
    const ime = e.isComposing || e.keyCode === 229;
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
    // 누르고 있는 Enter와 조합을 끝맺는 Enter는 단추를 누르지 않게 버린다.
    if (e.key === 'Enter' ? !(ime || e.repeat) : ime) return;
    if (e.key === 'Escape') onclose();
    else if (plain && many && e.key === 'ArrowRight') session.next();
    else if (plain && many && e.key === 'ArrowLeft') session.next(-1);
    // 맥의 delete 글쇠는 Backspace로 온다.
    else if (plain && (e.key === 'Delete' || e.key === 'Backspace')) {
      if (!e.repeat) session.toggle();
    } else if (e.key !== 'Enter') return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- 카드 안 단추가 키보드 길이다. 바깥 상자는 글쇠와 초점만 듣는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="ai-card" bind:this={box} {onkeydown} onfocusin={() => (inside = true)} onfocusout={() => (inside = false)} data-testid="ai-card">
  <Suggestion
    {label}
    {title}
    {rows}
    {note}
    hint={many ? AI_TEXT.keys(skipped) : undefined}
    dim={skipped}
    keys={inside}
    accept={more ? AI_TEXT.next : AI_TEXT.accept}
    {onaccept}
    oncancel={onclose}
  />
  <Announce text={[label, title, ...rows.map((r) => `${r.name} ${r.text}`), note].filter(Boolean).join('. ')} />
</div>

<style>
  .ai-card { display: contents; }
</style>

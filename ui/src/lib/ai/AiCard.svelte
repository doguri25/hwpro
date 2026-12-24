<script lang="ts">
  // 제안 카드(첫 바퀴 D3): `chrome/Suggestion.svelte`에 지금 곳 하나를 보인다(표기 검사 카드와 같은 몸짓).
  // Enter는 아직 보지 않은 곳이 있으면 다음, 다 봤으면 반영. → ← 다른 곳, Delete 빼기·다시 넣기, Esc 닫기(문서·기록 그대로).
  import { untrack } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import { partsOf, type Part } from './aiParts';
  import type { AiSession } from './aiSession.svelte';
  import { AI_TEXT } from './aiText';
  import { cardKey, mayTake, nowhere, type FocusTrail } from './cardFocus';

  let { session, trail, onaccept, onclose, onpaper }: {
    session: AiSession;
    trail: FocusTrail;
    onaccept: () => void;
    onclose: () => void;
    /** 종이에 곧바로 초점을 준다(글을 치던 곳이 사라졌을 때). */
    onpaper: () => void;
  } = $props();

  /** 이보다 긴 글은 그 줄만 따로 굴려 본다(글자 수). */
  const LONG = 60;

  let box = $state<HTMLElement>();
  /** 카드 안에 초점이 있다: 적어 둔 글쇠가 듣는다. */
  let inside = $state(false);
  /** 사용자가 Tab으로 그 단추에 갔다. */
  let tabbed = false;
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

  const has = () => !!box?.contains(document.activeElement);

  /** 카드의 Enter 단추에 초점을 준다. */
  function focus(): void {
    const keep = tabbed && has();
    box?.querySelector<HTMLButtonElement>('button.ok')?.focus({ preventScroll: true });
    tabbed = keep;
  }

  // 뜰 때, 그리고 카드 안에 초점이 있는 채 보이는 곳이 바뀔 때 초점을 맞춘다. 앞의 카드가 닫히며 돌려놓는 초점보다 늦게, 그릴 때 한다.
  let first = true;
  $effect(() => {
    void session.at;
    void session.out;
    const fresh = first;
    const mine = untrack(() => (fresh ? !trail.moving : nowhere() || has()));
    first = false;
    if (!mine) return;
    const frame = requestAnimationFrame(() => {
      if (!fresh || mayTake(session.shown?.editor.composing ?? '')) focus();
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
    const k = cardKey(e, tabbed);
    // 글자는 막지 않는다: 옮겨 간 초점에서 그 글자가 들어간다.
    if (k === 'text') trail.toText(onpaper);
    if (k === null || k === 'text') return;
    if (k === 'accept') onaccept();
    else if (k === 'close') onclose();
    else if (k === 'toggle') session.toggle();
    else if (k !== 'drop' && many) session.next(k === 'next' ? 1 : -1);
    e.preventDefault();
    e.stopPropagation();
  }

  function onfocusin() {
    inside = true;
    tabbed = trail.byTab;
  }
</script>

<!-- 카드 안 단추가 키보드 길이다. 바깥 상자는 글쇠와 초점만 듣는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="ai-card" bind:this={box} {onkeydown} {onfocusin} onfocusout={() => (inside = false)} data-testid="ai-card">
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

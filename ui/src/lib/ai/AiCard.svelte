<script lang="ts">
  // 제안 카드(첫 바퀴 D3): `chrome/Suggestion.svelte`에 지금 곳 하나를 보인다(표기 검사 카드와 같은 몸짓).
  // Enter는 아직 보지 않은 곳이 있으면 다음, 다 봤으면 반영. → ← 다른 곳, Delete 빼기·다시 넣기, Esc 닫기(문서·기록 그대로).
  import { onMount } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import { partsOf, type Part } from './aiParts';
  import type { AiSession } from './aiSession.svelte';
  import { AI_TEXT } from './aiText';
  import { repeats } from '../heldKey';
  import { callsCard, cardKey, mayListen, nowhere, type Cause } from './cardFocus';

  let { session, cause, attext, onpaper, onaccept }: {
    session: AiSession;
    /** 뜬 까닭(뜰 때 한 번 본다). */
    cause: Cause;
    /** 초점이 글을 치는 칸(막대나 종이)에 있다. */
    attext: () => boolean;
    /** 종이에 곧바로 초점을 준다. */
    onpaper: () => void;
    /** `pressed`: 단추를 마우스로 눌렀다(글쇠가 아니다). */
    onaccept: (pressed?: boolean) => void;
  } = $props();

  /** 이보다 긴 글은 그 줄만 따로 굴려 본다(글자 수). */
  const LONG = 60;

  let box = $state<HTMLElement>();
  /** 카드가 글쇠를 듣는 중이다. 글쇠 표시와 테두리로 보인다(반영하는 동안에는 할 일이 없으니 감춘다). */
  let on = $state(false);
  const lit = $derived(on && !session.applying);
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
  /** 맞춤법과 문장 검토: 하나씩 받아들이거나 넘긴다. 같은 카드이고 말과 Delete가 하는 일만 다르다. */
  const review = $derived(session.shown?.review ?? false);
  const note = $derived(
    [
      skipped ? (review ? AI_TEXT.reviewSkipped : AI_TEXT.skipped) : change?.reason,
      resp?.note,
      resp?.dropped ? AI_TEXT.dropped(resp.dropped) : '',
      resp?.more ? AI_TEXT.more(resp.more) : '',
    ].filter(Boolean).join(' '),
  );
  const label = $derived((review ? AI_TEXT.reviewLabel : AI_TEXT.cardLabel)(session.at, session.total));
  const title = $derived(review && session.left > 0 ? AI_TEXT.cardTitle(1, 1) : AI_TEXT.cardTitle(session.left, session.total));
  const okText = $derived(review ? (more ? AI_TEXT.reviewTake : AI_TEXT.reviewDone(session.left)) : more ? AI_TEXT.next : AI_TEXT.accept);
  const extra = $derived(
    !review ? [] : [
      { text: skipped ? AI_TEXT.reviewBack : AI_TEXT.reviewSkip, key: 'Del', onclick: () => session.skip() },
      ...(more ? [{ text: AI_TEXT.reviewHere, onclick: () => void session.accept(true, true) }] : []),
    ],
  );

  /** 듣기 시작한다. 실제 초점은 글을 치는 칸에 둔다: 이어 친 글이 거기로 들어가야 한다. */
  function listen(): void {
    if (!attext()) onpaper();
    on = true;
  }

  /** 막대나 종이에서 카드를 부른다. 부른 글쇠의 되풀이가 제안을 받지 않게 그린 때를 새로 잰다. */
  export function call(): void {
    session.drawn();
    listen();
  }

  /** 카드의 단추로 간다(종이에서 Shift+Tab). */
  export function enter(): void {
    box?.querySelector<HTMLButtonElement>('button.ok')?.focus({ preventScroll: true });
  }

  /** 글을 치는 칸의 글쇠를 먼저 듣는다. 듣는 중이고 카드에 적힌 글쇠면 받고 true. */
  export function hear(e: KeyboardEvent): boolean {
    return on && press(e);
  }

  /** 카드에 적힌 글쇠면 그 일을 하고 true. 다른 글쇠가 오면 다른 일을 시작한 것이니 듣기를 끈다(꾸밈 글쇠만 누른 것은 말고). */
  function press(e: KeyboardEvent): boolean {
    const k = cardKey(e);
    if (k === null) {
      if (!['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) on = false;
      return false;
    }
    // 반영하는 중이다. 다시 친 Enter가 문서에 들어가지 않게 받아서 버린다. → ←는 이어 칠 자리를 옮기는 것이니 문서의 것이다.
    if (session.applying) return (on &&= callsCard(e));
    if (k === 'accept') onaccept();
    else if (k === 'close') session.dismiss();
    else if (k === 'toggle') review ? session.skip() : session.toggle();
    else if (k !== 'drop' && many) session.next(k === 'next' ? 1 : -1);
    return true;
  }

  // 뜰 때 한 번 본다. 앞의 것이 닫히며 돌려놓는 초점보다 늦게, 그릴 때 한다.
  onMount(() => {
    const why = cause;
    const frame = requestAnimationFrame(() => {
      if (mayListen(why, attext(), session.shown?.editor.composing ?? '')) listen();
      else if (nowhere()) onpaper();
    });
    return () => cancelAnimationFrame(frame);
  });

  // 지금 곳을 화면에 그린 때를 세션에 알린다: 그때부터 본 것이다. `requestAnimationFrame`은 그리기 직전이라 그 뒤의 차례에 알린다.
  $effect(() => {
    void session.at;
    let after: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => (after = setTimeout(() => session.drawn())));
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(after);
      session.undrawn();
    };
  });

  // Tab으로 온 단추의 글쇠. Enter와 Space는 그 단추가 스스로 듣고, Tab으로 가는 곳은 `onfocusin`이 본다. 막대를 여는 글쇠(찾기 따위)면
  // 듣기를 끈다: 거기서 이어 친 Enter는 막대의 것이다.
  function onkeydown(e: KeyboardEvent) {
    const own = e.key === ' ' || (e.key === 'Enter' && !repeats(e));
    if ((own && e.target instanceof HTMLButtonElement) || e.key === 'Tab' || !press(e)) return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** 글쇠가 어디로 가든 그 앞에 누른 때를 알린다. 되풀이는 처음 누른 때를 싣고 오기도 해서 뺀다. */
  function onkeydowncapture(e: KeyboardEvent) {
    if (!repeats(e)) session.pressedAt(e.timeStamp);
  }

  /** 다른 곳을 눌렀으면 그리로 간 것이다. 종이 위 제안 표시는 카드의 것이다. */
  function onpointerdowncapture(e: Event) {
    session.pressedAt(e.timeStamp);
    if (box?.contains(e.target as Node)) listen();
    else if (!(e.target as Element).closest?.('.ai-mark')) on = false;
  }

  /** Tab으로 카드에 왔거나, 글을 치는 칸이 아닌 곳으로 갔다. */
  function onfocusin(e: FocusEvent) {
    if (box?.contains(e.target as Node)) on = true;
    else if (!attext()) on = false;
  }

  /** 글쇠 없이 들어오는 글(메뉴로 붙여 넣기, 받아쓰기)도 그 칸의 것이다. */
  const deaf = () => void (on = false);

  /** 카드를 눌러도 초점은 글을 치던 칸에 남는다. */
  function hold(node: HTMLElement) {
    const keep = (e: Event) => e.preventDefault();
    node.addEventListener('mousedown', keep);
    return () => node.removeEventListener('mousedown', keep);
  }
</script>

<svelte:window onfocus={() => session.front(true)} onblur={() => session.front(false)} />
<svelte:document {onkeydowncapture} {onpointerdowncapture} {onfocusin} onbeforeinputcapture={deaf} oncompositionstartcapture={deaf} />

<!-- 글쇠는 글을 치는 칸이 받아 `hear`로 묻는다. 여기서는 Tab으로 온 단추의 글쇠만 듣는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="ai-card" class:on={lit} bind:this={box} {@attach hold} {onkeydown} data-testid="ai-card" data-listening={lit ? '' : undefined}>
  <Suggestion
    {label}
    {title}
    {rows}
    {note}
    hint={!many ? undefined : review ? AI_TEXT.reviewKeys : AI_TEXT.keys(skipped)}
    {extra}
    dim={skipped}
    keys={lit}
    accept={okText}
    {onaccept}
    oncancel={() => session.dismiss()}
  />
  <Announce text={[label, title, ...rows.map((r) => `${r.name} ${r.text}`), note].filter(Boolean).join('. ')} />
</div>

<style>
  .ai-card { display: contents; }
  /* 글쇠를 듣는 중: 초점 테와 같은 테두리를 두른다. */
  .ai-card.on :global(.card) { outline: 2px solid var(--accent); outline-offset: 3px; }
</style>

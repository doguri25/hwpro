<script lang="ts">
  // AI로 나갈 글을 한 글자도 빼지 않고 막대 바로 위에 적는다. 한 부품의 두 크기다.
  //   띠: 막대에 적는 동안 저절로 뜬다. 한눈에 다 들어 읽을 만큼 보였으면 막대의 Enter가 곧장 보낸다. 다 들지 않으면 앞부분만 보이고, Enter는
  //       카드로 편다(문단을 통째로 고른 글이면 앞뒤 문단을 빼고 보낸다).
  //   카드: 보낼지 묻는다. 끝까지 보인 뒤에만 보낸다(`ReadDown`). 아래가 남았으면 Enter와 단추는 보내는 대신 아래로 넘긴다.
  // 다른 떠 있는 것보다 늘 위에 있다: 여기 보인 글만 보인 것으로 치기 때문이다(`stack.test.ts`). 초점은 막대의 입력칸에 남는다(이어 친 글은
  // 막대로 들어가고, 그러면 카드는 옛것이라 닫힌다). 카드일 때는 막대가 글쇠를 먼저 `hear`로 묻는다: Enter 보내기, Esc 돌아가기, ↑↓와
  // PageUp·PageDown 굴려 보기. 되풀이로 온 Enter와 읽기 전에 누른 Enter는 받아서 버린다.
  import { flushSync } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import { repeats } from '../heldKey';
  import type { AiPreview, Painted, SendCardState } from './aiPreview.svelte';
  import { partly, pickedOnly } from './aiSession.svelte';
  import { FORM_TEXT } from '../form/formText';
  import { AI_TEXT, filled } from './aiText';
  import { FADE, ReadDown } from './readDown';

  let { session, of, onsend, onlook, onback, inbar, inpaper, tobar }: {
    session: AiPreview;
    of: Painted | SendCardState;
    onsend: () => void;
    /** 띠를 눌렀다: 카드로 보자고 한 것이다. */
    onlook: () => void;
    /** 카드에서 돌아가기(Esc, 단추)를 골랐다. */
    onback?: () => void;
    /** 막대의 입력칸인가. */
    inbar: (el: Element) => boolean;
    /** 종이(글을 치는 칸)인가. */
    inpaper: (el: Element) => boolean;
    /** 막대의 입력칸으로 초점을 돌린다. */
    tobar: () => void;
  } = $props();

  let box = $state<HTMLElement>();
  let list = $state<HTMLElement>();

  const card = $derived('why' in of ? of : null);
  const ready = $derived(card ? card.ready : (session.latest ?? of.ready));
  /** 고른 글이 문단의 일부면 따로 적는다(핵심부도 따로 한 번 더 보낸다). */
  const chosen = $derived(ready.selection !== ready.parts.filter((p) => p.role === 'target').map((p) => p.text).join('\n') ? ready.selection : '');
  /** 줄마다 문단 하나. 표의 값은 이름표를 앞에 붙여 한 줄로 적는다. 어느 값에도 붙지 않은 이름표는 제 줄에 적는다. */
  const rows = $derived.by(() => {
    const named = new Set(ready.parts.flatMap((p) => p.labels));
    return ready.parts.flatMap((p, i) => (filled(p) && !named.has(i) ? [{ p, names: p.labels.map((k) => ready.parts[k]) }] : []));
  });

  /** 눈에 보이지 않는 글자(핵심부 `link::is_hidden`과 같다. 이모지를 잇는 글자는 뺐다). 있다는 것을 글로 적는다. */
  const HIDDEN = '\\u00ad\\u034f\\u061c\\u115f\\u1160\\u180b-\\u180f\\u200b\\u200e\\u200f\\u2028-\\u202e\\u2060-\\u206f\\u3164\\ufeff\\uffa0\\ufff0-\\ufffb\\u{e0000}-\\u{e0fff}';
  const SPLIT = new RegExp(`(〔[^〔〕]{1,12}〕|[${HIDDEN}]+)`, 'u');
  /** 가린 자리표, 보이지 않는 글자, 그대로인 글로 나눈다. */
  const pieces = (text: string) => text.split(SPLIT).map((t, i) => ({ t, kind: i % 2 === 0 ? 'plain' : t[0] === '〔' ? 'masked' : 'hidden' }));
  const veiled = (text: string) => pieces(text).reduce((n, p) => n + (p.kind === 'hidden' ? [...p.t].length : 0), 0);

  /** 양식 채우기의 부탁하는 말은 붙여 넣은 자료고, 줄은 빈칸의 이름이다. */
  const askTag = $derived(ready.kind === 'fill' ? FORM_TEXT.sendAsk : AI_TEXT.sendAsk);
  const sizeOf = (r: typeof ready, bare = false) => (r.kind === 'fill' ? FORM_TEXT.sendSize(r.parts.length, r.chars, r.masked) : AI_TEXT.sendSize(r, bare));
  /** 묻는 까닭과, 보내지 않거나 종이만 보아서는 모르는 글의 수. */
  const why = $derived(
    [
      card?.why === 'first' ? AI_TEXT.sendFirst : card?.why === 'many' ? AI_TEXT.sendMany : '',
      card && partly(ready) ? AI_TEXT.sendPartly : '',
      ready.locked ? AI_TEXT.sendLocked(ready.locked) : '',
      ready.rest ? AI_TEXT.reviewPart(ready.rest.count) : '',
      ready.kind === 'review' && !ready.selection ? AI_TEXT.reviewAside : '',
      ready.kind === 'fill' ? FORM_TEXT.sendWhy : '',
      ready.kind === 'brief' ? AI_TEXT.sendLetter(ready.outside, ready.parts.filter((p) => p.faint).length, veiled(ready.parts.map((p) => p.text).join('\n'))) : '',
    ].filter(Boolean).join(' '),
  );

  // ---- 어디까지 보였는가 ----
  const down = new ReadDown();
  let content = $state<HTMLElement>();
  let items = $state<HTMLElement>();
  const rest = $derived(session.rest);
  /** 띠에서 Enter가 하는 일. 다 보이지 않았으면 통째로 고른 문단만 보내거나 카드로 편다. */
  const does = $derived(session.asks(ready) ? AI_TEXT.sendOpen : { go: AI_TEXT.sendOk, bare: AI_TEXT.sendBare, hold: AI_TEXT.sendOpen }[rest === null ? 'go' : pickedOnly(ready)]);
  let big = $state(false);
  /** 처음 그리기 전에 크기를 정한다. 그 전에는 아무것도 본 것이 아니다. */
  let sized = false;
  /** 끝까지 보인 줄(문단) 수. 다시 나뉘면 이것으로 다시 잰다. */
  let whole = 0;

  const lines = () => [...(items?.children ?? [])] as HTMLElement[];
  const bottom = (li: HTMLElement) => li.offsetTop + li.offsetHeight;

  /** 지금 보이는 데를 적는다. 처음 보이는 글이 있으면 그때부터 다시 읽게 한다. `framed`: 이미 그리기 직전이다. */
  function look(framed = false): void {
    if (!list || !box || !sized) return;
    const fresh = down.see(list.scrollTop, list.clientHeight, list.scrollHeight);
    const all = lines();
    whole = all.filter((li) => bottom(li) <= down.low).length;
    session.rest = down.done ? null : list.scrollTop > down.low + 1 ? -1 : Math.max(1, all.length - whole);
    session.tall = box.offsetHeight;
    session.measured = of;
    if (fresh) drawn(framed);
  }

  let frame = 0;
  let after: ReturnType<typeof setTimeout> | undefined;
  function halt(): void {
    cancelAnimationFrame(frame);
    clearTimeout(after);
  }
  /**
   * 그린 뒤부터 읽은 것이다. `requestAnimationFrame`은 그리기 직전이라 그 뒤의 차례에 알린다(AiCard와 같다). 다 들지 않은 띠는 알리지
   * 않는다: 보지 못한 글이 있다.
   */
  function drawn(framed: boolean): void {
    halt();
    session.moved();
    if (!card && !down.done) return;
    const it = of;
    const then = () => (after = setTimeout(() => session.drawn(it)));
    if (framed) then();
    else frame = requestAnimationFrame(then);
  }

  /** 다 들지 않으면 크게 편다. 새 내용이 올 때까지 그대로다. */
  function fit(): void {
    if (!list || big || list.scrollHeight <= list.clientHeight + 1) return;
    big = true;
    flushSync();
  }

  // 새 내용이거나 띠가 카드로 펴졌으면 처음부터 다시 본다.
  $effect(() => {
    void of;
    sized = big = false;
    down.reset();
    whole = 0;
    if (list) list.scrollTop = 0;
    const first = requestAnimationFrame(() => {
      fit();
      sized = true;
      look(true);
    });
    return () => {
      cancelAnimationFrame(first);
      halt();
    };
  });
  $effect(() => () => void (session.tall = 0));

  // 창 크기나 글꼴이 바뀌면 줄이 다시 나뉜다. 띠는 지금 다 보여야 하므로 처음부터 다시 잰다.
  $effect(() => {
    if (!list || !content || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => {
      if (!sized) return;
      fit();
      const last = lines()[whole - 1];
      if (card) down.fit(last ? bottom(last) : 0);
      else down.reset();
      look();
    });
    ro.observe(list);
    ro.observe(content);
    return () => ro.disconnect();
  });

  /** 읽을 만큼 지난 뒤에만 듣는다. 아직 다 보이지 않았으면 보내지 않고 다음 글을 보인다. */
  export function press(at: number): void {
    if (!session.read(at)) return;
    look();
    if (down.done) {
      // 방금 `look`이 끝을 새로 보았으면 아직 읽지 않은 것이다.
      if (session.read(at)) onsend();
      return;
    }
    if (!list) return;
    list.scrollTop = down.next(list.scrollTop, list.clientHeight);
    look();
  }

  function back(): void {
    session.close();
    onback?.();
  }

  /** 막대에서 친 글쇠를 먼저 듣는다. 카드의 것이면 하고 true. */
  export function hear(e: KeyboardEvent): boolean {
    if (!card || e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey) return false;
    const page = (list?.clientHeight ?? 0) * 0.9;
    const scroll = ({ ArrowUp: -44, ArrowDown: 44, PageUp: -page, PageDown: page } as Record<string, number>)[e.key];
    if (e.key === 'Enter') {
      if (!e.shiftKey && !repeats(e)) press(e.timeStamp);
    } else if (e.key === 'Escape') back();
    else if (scroll !== undefined && !e.shiftKey) list?.scrollBy({ top: scroll });
    else return false;
    return true;
  }

  // Tab으로 온 단추의 글쇠. Enter와 Space는 단추가 스스로 듣되 되풀이는 버린다.
  function onkeydown(e: KeyboardEvent) {
    const own = e.key === ' ' || (e.key === 'Enter' && e.target instanceof HTMLButtonElement);
    if (own ? !repeats(e) : !hear(e)) return;
    e.preventDefault();
    e.stopPropagation();
  }

  /**
   * 카드가 뜬 지 이만큼은 종이로 간 초점을 막대로 돌린다. 공문 카드의 줄을 두 번 누르면 둘째 누름은 그 카드가 물러난 자리, 곧 종이에 떨어진다.
   */
  const SETTLE_MS = 600;
  /** 카드를 처음 연 때. 아래로 넘기거나 새 글로 바꿔도 그대로다(읽을 만큼 지났는지 재는 때는 그때마다 새로 센다). */
  let opened = -Infinity;
  const asking = $derived(card !== null);
  $effect(() => {
    if (asking) opened = session.clock();
  });

  /** 다른 곳으로 갔으면 다른 일을 시작한 것이다. */
  function onfocusin(e: FocusEvent) {
    const to = e.target as Element;
    if (!card || box?.contains(to) || inbar(to)) return;
    if (inpaper(to) && session.clock() - opened < SETTLE_MS) tobar();
    else session.close();
  }

  /** 눌러도 초점은 막대에 남는다. */
  function hold(node: HTMLElement) {
    const keep = (e: Event) => e.preventDefault();
    node.addEventListener('mousedown', keep);
    return () => node.removeEventListener('mousedown', keep);
  }
</script>

<svelte:window onfocus={() => session.front()} />
<svelte:document {onfocusin} />

{#snippet put(text: string)}{#each pieces(text) as p, k (k)}{#if p.kind === 'masked'}<mark>{p.t}</mark>{:else if p.kind === 'hidden'}<i>{AI_TEXT.hidden([...p.t].length)}</i>{:else}{p.t}{/if}{/each}{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
<section
  class="send glass card"
  class:strip={!card}
  class:big
  aria-label={card ? AI_TEXT.sendTitle : AI_TEXT.stripTitle}
  bind:this={box}
  {@attach hold}
  {onkeydown}
  onclick={() => card || onlook()}
  data-testid={card ? 'send-card' : 'send-strip'}
>
  <header>
    <h2>{card ? AI_TEXT.sendTitle : AI_TEXT.stripTitle}</h2>
    <span class="size" data-testid="send-size">{sizeOf(ready, session.bare)}</span>
    {#if !card}<span class="go" data-testid="send-go"><span class="keycap">Enter</span>{does}</span>{/if}
  </header>
  {#if why}<p class="why">{why}</p>{/if}
  <div class="pane">
    <div class="body" class:more={rest !== null} style:--fade="{FADE}px" bind:this={list} onscroll={() => look()}>
      <div bind:this={content}>
        {#if card}<p class="ask"><span class="tag">{askTag}</span><span data-testid="send-request">{@render put(ready.request)}</span></p>{/if}
        {#if chosen}<p class="ask"><span class="tag">{AI_TEXT.sendChosen}</span><span data-testid="send-chosen">{@render put(chosen)}</span></p>{/if}
        {#if ready.kind === 'fill'}<p class="tag">{FORM_TEXT.list}</p>{/if}
        <ol bind:this={items}>
          {#each rows as { p, names }, i (i)}
            <li class:aside={p.role !== 'target'} class:cell={ready.kind === 'fill' || p.at.cell.length > 0} data-testid="send-row">
              {#if ready.kind !== 'fill' && AI_TEXT.sendRole[p.role]}<span class="tag">{AI_TEXT.sendRole[p.role]}</span>{/if}{#if [p, ...names].some((x) => x.faint)}<span class="tag dim" data-testid="send-faint">{AI_TEXT.faint}</span>{/if}{#if names.length > 0}<b class="name">{#each names as n, k (k)}{k > 0 ? ' · ' : ''}<span class="text" data-testid="send-part">{@render put(n.text)}</span>{/each}{': '}</b>{/if}<span class="text" data-testid="send-part">{@render put(p.text)}</span>
            </li>
          {/each}
        </ol>
      </div>
    </div>
    {#if rest !== null}<p class="rest" data-testid="send-rest">{rest < 0 ? AI_TEXT.sendSkipped : AI_TEXT.sendRest(rest)}</p>{/if}
  </div>
  {#if card}
    <footer>
      <p class="note">{AI_TEXT.sendNote}</p>
      <button class="no" onclick={back}><span>{AI_TEXT.sendBack}</span><span class="keycap">Esc</span></button>
      <button class="ok" onclick={(e) => press(e.timeStamp)}><span>{rest === null ? AI_TEXT.sendOk : rest < 0 ? AI_TEXT.sendUp : AI_TEXT.sendDown}</span><span class="keycap">Enter</span></button>
    </footer>
    <Announce text={[AI_TEXT.sendTitle, sizeOf(ready), why, `${askTag} ${ready.request}`, ...ready.parts.map((p) => (p.faint ? `${AI_TEXT.faint} ` : '') + p.text), AI_TEXT.sendNote].filter(Boolean).join('. ')} />
  {/if}
</section>

<style>
  .send {
    position: absolute;
    left: 50%;
    bottom: 112px;
    transform: translateX(-50%);
    z-index: 20;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    width: min(616px, calc(100vw - 48px));
    max-height: min(480px, calc(100vh - 220px));
    padding: 18px 20px 16px;
    border-radius: 24px;
    background: var(--glass-solid);
    color: var(--text);
    animation: rise 0.18s ease-out;
  }
  /* 띠: 막대와 한 몸처럼 바로 위에 얹고, 창의 40%까지만 덮는다. 빛나는 테두리가 '이 글이 나간다'고 말한다. */
  .send.strip {
    max-height: 40vh;
    padding: 9px 14px 11px;
    border: 1.5px solid transparent;
    border-radius: 22px;
    background: linear-gradient(var(--glass-solid), var(--glass-solid)) padding-box, var(--grad) border-box;
    cursor: pointer;
  }
  .strip header { align-items: center; gap: 9px; }
  .strip h2 { flex: none; font-size: 13px; letter-spacing: 0; }
  .strip .size { flex: 1; }
  .strip .pane { margin: 6px 0 0; }
  .strip .body { padding: 2px 0 1px; border-radius: 0; background: none; overflow: hidden; }
  .strip ol { gap: 6px 22px; }
  .strip .ask { margin-bottom: 7px; padding-bottom: 7px; }
  .go { display: flex; align-items: center; gap: 7px; font-size: 12.5px; font-weight: 700; white-space: nowrap; }
  /* 다 들지 않으면 위의 알약 줄과 아래의 막대 사이를 다 쓴다. */
  .send.big { width: min(860px, calc(100vw - 48px)); }
  .send.big:not(.strip) { max-height: calc(100vh - 188px); }
  header { display: flex; align-items: baseline; gap: 12px; }
  h2 { flex: 1; margin: 0; font-size: 17px; line-height: 1.3; font-weight: 700; letter-spacing: -0.3px; }
  .size { font-size: 12.5px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .why { margin: 7px 0 0; font-size: 13px; line-height: 1.5; word-break: keep-all; }
  .pane { position: relative; min-height: 0; margin: 12px 0 13px; display: flex; }
  .body {
    position: relative;
    flex: 1;
    min-width: 0;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--inset);
    overflow-y: auto;
    font-size: 14.5px;
    line-height: 1.55;
  }
  .body.more { mask-image: linear-gradient(to top, transparent, #000 var(--fade)); }
  .rest {
    position: absolute;
    left: 50%;
    bottom: 7px;
    transform: translateX(-50%);
    margin: 0;
    padding: 4px 13px;
    border-radius: 999px;
    background: var(--glass-solid);
    box-shadow: 0 0 0 1.5px var(--accent), 0 4px 14px color-mix(in srgb, var(--accent) 28%, transparent);
    font-size: 12.5px;
    font-weight: 700;
    line-height: 1.5;
    white-space: nowrap;
    pointer-events: none;
  }
  .ask { margin: 0 0 10px; padding-bottom: 10px; border-bottom: 1px solid var(--keycap); overflow-wrap: anywhere; white-space: pre-wrap; }
  /* 본문 문단은 한 줄에 하나씩, 표의 짧은 값은 이어서 놓는다. */
  ol { margin: 0; padding: 0; list-style: none; display: flex; flex-wrap: wrap; gap: 9px 22px; }
  /* 종이의 칠과 같은 빛 줄: 고칠 문단은 이은 줄, 함께 보내기만 하는 문단은 점줄. */
  li { position: relative; box-sizing: border-box; flex-basis: 100%; min-width: 0; padding-left: 13px; overflow-wrap: anywhere; }
  li.cell { flex-basis: auto; max-width: 100%; }
  li::before {
    content: '';
    position: absolute;
    left: 0;
    top: 3px;
    bottom: 3px;
    width: 3px;
    border-radius: 2px;
    background: linear-gradient(180deg, var(--find-new-edge), var(--find-current-edge));
  }
  li.aside::before { background: repeating-linear-gradient(180deg, var(--sub) 0 3px, transparent 3px 6px); }
  .text { white-space: pre-wrap; }
  .tag { display: inline-block; margin-right: 8px; font-size: 12px; font-weight: 700; color: var(--sub); }
  .tag.dim { padding: 1px 7px; border-radius: 6px; background: var(--inset); box-shadow: inset 0 0 0 1px var(--accent); color: var(--text); }
  .name { font-weight: 700; }
  i { padding: 1px 6px; border-radius: 6px; background: var(--inset); color: var(--sub); font-size: 12px; font-style: normal; font-weight: 700; }
  mark { padding: 1px 5px; border-radius: 6px; background: color-mix(in srgb, var(--accent) 20%, transparent); color: var(--accent); font-weight: 700; }
  footer { display: flex; align-items: center; gap: 10px; }
  .note { flex: 1; margin: 0; font-size: 12.5px; line-height: 1.45; color: var(--sub); word-break: keep-all; }
  button {
    all: unset;
    box-sizing: border-box;
    flex: none;
    height: 40px;
    padding: 0 15px;
    border-radius: 14px;
    display: flex; align-items: center; gap: 9px;
    font-size: 14.5px; font-weight: 700;
    white-space: nowrap;
    cursor: pointer;
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .ok .keycap { background: rgba(255, 255, 255, 0.55); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
  @keyframes rise { from { opacity: 0; transform: translate(-50%, 8px); } }
  @media (prefers-reduced-motion: reduce) { .send { animation: none; } }
  :global([data-effects='plain']) .send { animation: none; }
</style>

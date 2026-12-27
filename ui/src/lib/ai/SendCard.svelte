<script lang="ts">
  // 보내는 내용 카드: AI로 나갈 글을 한 글자도 빼지 않고 보이고 보낼지 묻는다. 막대에서 이어지는 물음이라 막대 바로 위에 둔다.
  // 초점은 막대의 입력칸에 남는다(이어 친 글은 막대로 들어가고, 그러면 카드는 옛것이라 닫힌다). 막대가 글쇠를 먼저 `hear`로 묻는다:
  // Enter 보내기, Esc 돌아가기, ↑↓와 PageUp·PageDown 굴려 보기. 되풀이로 온 Enter와 읽기 전에 누른 Enter는 받아서 버린다.
  // 끝까지 보인 뒤에만 보낸다(`ReadDown`). 아래가 남았으면 Enter와 단추는 보내는 대신 아래로 넘기고, 얼마나 남았는지 바닥에 적는다. 작은
  // 카드에 다 들지 않으면 창 높이까지 크게 편다.
  import { flushSync } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import { repeats } from '../heldKey';
  import type { AiPreview, SendCardState } from './aiPreview.svelte';
  import { AI_TEXT } from './aiText';
  import { FADE, ReadDown } from './readDown';

  let { session, card, onsend, inbar }: {
    session: AiPreview;
    card: SendCardState;
    onsend: () => void;
    /** 막대의 입력칸인가. */
    inbar: (el: Element) => boolean;
  } = $props();

  let box = $state<HTMLElement>();
  let list = $state<HTMLElement>();

  const ready = $derived(card.ready);
  /** 고른 글이 문단의 일부면 따로 적는다(핵심부도 따로 한 번 더 보낸다). */
  const chosen = $derived(ready.selection !== ready.parts.filter((p) => p.role === 'target').map((p) => p.text).join('\n') ? ready.selection : '');
  const why = $derived(card.why === 'first' ? AI_TEXT.sendFirst : card.why === 'many' ? AI_TEXT.sendMany : '');

  /** 가린 자리표와 그대로인 글로 나눈다. */
  const pieces = (text: string) => text.split(/(〔[^〔〕]{1,12}〕)/).map((t, i) => ({ t, masked: i % 2 === 1 }));

  const faint = $derived(ready.parts.some((p) => p.faint));

  // ---- 어디까지 보였는가 ----
  const down = new ReadDown();
  let content = $state<HTMLElement>();
  let items = $state<HTMLElement>();
  /** 다 보였으면 null. 아니면 아래로 넘겨 볼 문단 수, 건너뛴 곳이 위에 있으면 -1. */
  let rest = $state<number | null>(null);
  let big = $state(false);
  /** 처음 그리기 전에 크기를 정한다. 그 전에는 아무것도 본 것이 아니다. */
  let sized = false;
  /** 끝까지 보인 문단 수. 줄이 다시 나뉘면 이것으로 다시 잰다. */
  let whole = 0;

  const rows = () => [...(items?.children ?? [])] as HTMLElement[];
  const bottom = (li: HTMLElement) => li.offsetTop + li.offsetHeight;

  /** 지금 보이는 데를 적는다. 처음 보이는 글이 있으면 그때부터 다시 읽게 한다. `framed`: 이미 그리기 직전이다. */
  function look(framed = false): void {
    if (!list || !sized) return;
    const fresh = down.see(list.scrollTop, list.clientHeight, list.scrollHeight);
    const all = rows();
    whole = all.filter((li) => bottom(li) <= down.low).length;
    rest = down.done ? null : list.scrollTop > down.low + 1 ? -1 : Math.max(1, all.length - whole);
    if (fresh) drawn(framed);
  }

  let frame = 0;
  let after: ReturnType<typeof setTimeout> | undefined;
  function halt(): void {
    cancelAnimationFrame(frame);
    clearTimeout(after);
  }
  /** 그린 뒤부터 읽은 것이다. `requestAnimationFrame`은 그리기 직전이라 그 뒤의 차례에 알린다(AiCard와 같다). */
  function drawn(framed: boolean): void {
    session.cardMoved();
    halt();
    const then = () => (after = setTimeout(() => session.cardDrawn()));
    if (framed) then();
    else frame = requestAnimationFrame(then);
  }

  /** 작은 카드에 다 들지 않으면 크게 편다. 편 카드는 닫을 때까지 그대로다. */
  function fit(): void {
    if (!list || big || list.scrollHeight <= list.clientHeight + 1) return;
    big = true;
    flushSync();
  }

  // 새 내용이면 처음부터 다시 본다.
  $effect(() => {
    void card;
    sized = false;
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

  // 창 크기나 글꼴이 바뀌면 줄이 다시 나뉜다.
  $effect(() => {
    if (!list || !content || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => {
      if (!sized) return;
      fit();
      const last = rows()[whole - 1];
      down.fit(last ? bottom(last) : 0);
      look();
    });
    ro.observe(list);
    ro.observe(content);
    return () => ro.disconnect();
  });

  /** 읽을 만큼 지난 뒤에만 듣는다. 아직 다 보이지 않았으면 보내지 않고 다음 글을 보인다. */
  function press(at: number): void {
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

  /** 막대에서 친 글쇠를 먼저 듣는다. 카드의 것이면 하고 true. */
  export function hear(e: KeyboardEvent): boolean {
    if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey) return false;
    const page = (list?.clientHeight ?? 0) * 0.9;
    const scroll = ({ ArrowUp: -44, ArrowDown: 44, PageUp: -page, PageDown: page } as Record<string, number>)[e.key];
    if (e.key === 'Enter') {
      if (!e.shiftKey && !repeats(e)) press(e.timeStamp);
    } else if (e.key === 'Escape') session.close();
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

  /** 다른 곳으로 갔으면 다른 일을 시작한 것이다. */
  function onfocusin(e: FocusEvent) {
    const to = e.target as Element;
    if (!box?.contains(to) && !inbar(to)) session.close();
  }

  /** 카드를 눌러도 초점은 막대에 남는다. */
  function hold(node: HTMLElement) {
    const keep = (e: Event) => e.preventDefault();
    node.addEventListener('mousedown', keep);
    return () => node.removeEventListener('mousedown', keep);
  }
</script>

<svelte:window onfocus={() => session.front()} />
<svelte:document {onfocusin} />

{#snippet masked(text: string)}{#each pieces(text) as p, k (k)}{#if p.masked}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section data-floats class="send glass card" class:big aria-label={AI_TEXT.sendTitle} bind:this={box} {@attach hold} {onkeydown} data-testid="send-card">
  <header>
    <h2>{AI_TEXT.sendTitle}</h2>
    <span class="size" data-testid="send-size">{AI_TEXT.sendSize(ready)}</span>
  </header>
  {#if why}<p class="why">{why}</p>{/if}
  {#if faint}<p class="why" data-testid="send-faint">{AI_TEXT.sendFaint}</p>{/if}
  <div class="pane">
    <div class="body" class:more={rest !== null} style:--fade="{FADE}px" bind:this={list} onscroll={() => look()}>
      <div bind:this={content}>
        <p class="ask"><span class="tag">{AI_TEXT.sendAsk}</span><span data-testid="send-request">{@render masked(ready.request)}</span></p>
        {#if chosen}<p class="ask"><span class="tag">{AI_TEXT.sendChosen}</span><span data-testid="send-chosen">{@render masked(chosen)}</span></p>{/if}
        <ol bind:this={items}>
          {#each ready.parts as p, i (i)}
            <li class:aside={p.role !== 'target'}>
              {#if AI_TEXT.sendRole[p.role]}<span class="tag">{AI_TEXT.sendRole[p.role]}</span>{/if}{#if p.faint}<span class="tag dim">{AI_TEXT.faint}</span>{/if}<span class="text" data-testid="send-part">{@render masked(p.text)}</span>
            </li>
          {/each}
        </ol>
      </div>
    </div>
    {#if rest !== null}<p class="rest" data-testid="send-rest">{rest < 0 ? AI_TEXT.sendSkipped : AI_TEXT.sendRest(rest)}</p>{/if}
  </div>
  <footer>
    <p class="note">{AI_TEXT.sendNote}</p>
    <button class="no" onclick={() => session.close()}><span>{AI_TEXT.sendBack}</span><span class="keycap">Esc</span></button>
    <button class="ok" onclick={(e) => press(e.timeStamp)}><span>{rest === null ? AI_TEXT.sendOk : rest < 0 ? AI_TEXT.sendUp : AI_TEXT.sendDown}</span><span class="keycap">Enter</span></button>
  </footer>
  <Announce text={[AI_TEXT.sendTitle, AI_TEXT.sendSize(ready), why, faint ? AI_TEXT.sendFaint : '', `${AI_TEXT.sendAsk} ${ready.request}`, ...ready.parts.map((p) => p.text), AI_TEXT.sendNote].filter(Boolean).join('. ')} />
</section>

<style>
  .send {
    position: absolute;
    left: 50%;
    bottom: 112px;
    transform: translateX(-50%);
    z-index: 5;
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
  /* 다 들지 않으면 위의 알약 줄과 아래의 막대 사이를 다 쓴다. */
  .send.big { width: min(860px, calc(100vw - 48px)); max-height: calc(100vh - 188px); }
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
  ol { margin: 0; padding: 0; list-style: none; display: grid; gap: 9px; }
  /* 종이의 칠과 같은 빛 줄: 고칠 문단은 이은 줄, 함께 보내기만 하는 문단은 점줄. */
  li { position: relative; padding-left: 13px; overflow-wrap: anywhere; }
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

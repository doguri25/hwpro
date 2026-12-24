<script lang="ts">
  // 찾은 곳을 종이 위에 덧그린다(종이 SVG는 건드리지 않는다). 꾸밈이라 aria-hidden이고 키보드 초점은 받지 않는다(읽어 주기는 막대의 aria-live).
  // 편집 세션이 없어도(보기만 문서) 그려지도록 DocView의 `{#if editor}` 밖에 둔다.
  import { firstOnPages, matchBoxes, type Box, type PagePlace } from '../edit/geometry';
  import type { FindSession } from './findSession.svelte';
  import { onEveryPage } from './findText';

  let { places, session }: { places: PagePlace[]; session: FindSession } = $props();

  /** 바뀔 글 딱지의 높이(px)와 찾은 곳 위로 띄우는 틈(px). 딱지는 종이 글이 아니라 화면 부품이라 확대와 상관없이 같은 크기다. */
  const CHIP_H = 22;
  const CHIP_GAP = 6;
  /** 딱지의 최대 너비(글 크기의 몇 배). 넘치면 말줄임. */
  const NEW_MAX_EM = 20;

  // 네모를 아는 곳(session.rects에 있는 곳)만 그린다.
  const items = $derived.by(() => {
    const r = session.result;
    if (!r) return [];
    const out: { i: number; boxes: Box[]; chips: Box[]; locked: boolean }[] = [];
    for (const [i, rects] of session.rects) {
      const m = r.matches[i];
      if (!m) continue;
      const { boxes } = matchBoxes(places, rects);
      if (boxes.length === 0) continue;
      const chips = onEveryPage(m) ? matchBoxes(places, firstOnPages(rects)).boxes : boxes.slice(0, 1);
      out.push({ i, boxes, chips, locked: m.locked });
    }
    return out;
  });
  const replacing = $derived(session.replacing);
  const newText = $derived(session.query?.replace ?? '');

  /** 마우스가 올라간 찾은 곳(없으면 -1). */
  let hover = $state(-1);
  /**
   * 바뀔 글 딱지를 붙일 곳 하나(머리말·꼬리말이면 그것이 보이는 쪽마다). 딱지는 아래 글을 가리므로(자리를 다시 짜지 못한다) 모든 곳에 붙이지 않는다:
   * 마우스가 올라간 곳, 없으면 지금 차례부터 처음 만나는 "바뀔 곳"(잠기지 않고 빼지 않은 곳). 바뀔 글은 막대에도 보인다.
   */
  const chipAt = $derived.by(() => {
    if (!replacing || newText === '') return -1;
    const r = session.result;
    if (!r) return -1;
    const ok = (i: number) => !!r.matches[i] && !r.matches[i].locked && !session.excluded.has(i);
    if (hover >= 0 && ok(hover) && items.some((it) => it.i === hover)) return hover;
    const drawn = items.map((it) => it.i).filter(ok).sort((a, b) => a - b);
    if (drawn.length === 0) return -1;
    return drawn.find((i) => i >= session.current) ?? drawn[0];
  });

  /**
   * 눌림이 편집면으로 올라가 문서 커서가 움직이지 않게(pointerdown) 하고, 막대 초점이 빠지지 않게(mousedown) 한다.
   * Svelte는 이 이벤트들을 루트에서 위임해 처리하므로 stopPropagation이 듣지 않는다: 요소에 직접 단다.
   */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => e.stopPropagation();
    const keepFocus = (e: Event) => {
      e.preventDefault();
      e.stopPropagation();
    };
    node.addEventListener('pointerdown', stop);
    node.addEventListener('mousedown', keepFocus);
    return () => {
      node.removeEventListener('pointerdown', stop);
      node.removeEventListener('mousedown', keepFocus);
    };
  }
</script>

<div class="find-layer" aria-hidden="true">
  {#each items as it (it.i)}
    {@const excluded = session.excluded.has(it.i)}
    {@const preview = replacing && !it.locked && !excluded}
    {@const clickable = replacing && !it.locked}
    {#each it.boxes as b, k (k)}
      <!-- 꾸밈일 뿐 키보드 길은 막대가 맡는다. -->
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div
        class="find-mark"
        class:current={session.current === it.i}
        class:locked={it.locked}
        class:excluded
        class:clickable
        data-testid="find-mark"
        data-index={it.i}
        style:left="{b.left}px"
        style:top="{b.top}px"
        style:width="{b.width}px"
        style:height="{b.height}px"
        style:pointer-events={clickable ? 'auto' : 'none'}
        {@attach guard}
        onclick={() => session.toggle(it.i)}
        onpointerenter={() => (hover = it.i)}
        onpointerleave={() => {
          if (hover === it.i) hover = -1;
        }}
      >
        {#if preview}<span class="find-strike"></span>{/if}
        {#if it.locked && k === it.boxes.length - 1}
          <svg class="lock" viewBox="0 0 12 12" width="11" height="11" focusable="false">
            <circle cx="6" cy="6" r="6" fill="var(--find-new-fg)" />
            <rect x="3.4" y="5.6" width="5.2" height="3.8" rx="0.8" fill="currentColor" />
            <path d="M4.5 5.6V4.6a1.5 1.5 0 0 1 3 0v1" fill="none" stroke="currentColor" stroke-width="1" />
          </svg>
        {/if}
      </div>
    {/each}
    {#if chipAt === it.i}
      {#each it.chips as b, k (k)}
        <!-- 꼬리: 딱지가 가리키는 곳(아래의 찾은 곳)을 보인다. 딱지보다 먼저 그려 윗부분이 딱지에 덮인다. -->
        <span class="find-new-tail" style:left="{b.left + 11}px" style:top="{b.top - CHIP_GAP - 5}px"></span>
        <span
          class="find-new"
          style:left="{b.left}px"
          style:top="{b.top - CHIP_H - CHIP_GAP}px"
          style:height="{CHIP_H}px"
          style:line-height="{CHIP_H}px"
          style:max-width="{NEW_MAX_EM}em"
          style:white-space="nowrap"
          style:overflow="hidden"
          style:text-overflow="ellipsis">{newText}</span
        >
      {/each}
    {/if}
  {/each}
</div>

<style>
  .find-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .find-mark {
    position: absolute;
    box-sizing: border-box;
    background: var(--find-match);
    border-radius: 2px;
  }
  .find-mark.clickable { cursor: pointer; }
  .find-mark.current {
    background: var(--find-current);
    outline: 2px solid var(--find-current-edge);
    outline-offset: 0;
    animation: find-flash 0.5s ease-out 1;
  }
  /* 잠긴 곳: 글자가 그대로 읽히게 칠하지 않고 점선 테만 두른다. 자물쇠는 네모 밖 오른쪽 위 모서리에. */
  .find-mark.locked {
    background: transparent;
    outline: 1px dashed var(--find-strike);
    outline-offset: 0;
    opacity: 0.6;
  }
  .find-mark.locked.current { outline-width: 2px; opacity: 0.85; animation: none; }
  .find-mark.excluded {
    background: transparent;
    outline: 1px dashed var(--find-current-edge);
    outline-offset: -1px;
  }
  .find-strike {
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    height: 2px;
    margin-top: -1px;
    background: var(--find-strike);
  }
  .lock {
    position: absolute;
    right: -6px;
    top: -7px;
    color: var(--find-new-bg);
  }
  /* 바뀔 글 딱지: 찾은 곳 위에 뜬 알약. 종이 글이 아니라는 것이 보이게 그림자와 테를 둔다. */
  .find-new {
    position: absolute;
    box-sizing: border-box;
    padding: 0 9px;
    border-radius: 11px;
    background: var(--find-new-bg);
    color: var(--find-new-fg);
    box-shadow: 0 0 0 1.5px var(--find-new-edge), 0 4px 12px rgba(0, 0, 0, 0.28);
    font-family: 'Noto Sans KR', sans-serif;
    font-size: 12px;
    font-weight: 700;
    letter-spacing: -0.1px;
  }
  .find-new-tail {
    position: absolute;
    width: 9px;
    height: 9px;
    transform: rotate(45deg);
    background: var(--find-new-bg);
    box-shadow: 1.5px 1.5px 0 0 var(--find-new-edge);
  }
  @keyframes find-flash {
    0% { box-shadow: 0 0 0 0 var(--find-current-edge); }
    50% { box-shadow: 0 0 0 6px transparent; filter: brightness(1.25); }
    100% { box-shadow: 0 0 0 0 transparent; }
  }
  @media (prefers-reduced-motion: reduce) { .find-mark.current { animation: none; } }
  :global([data-effects='plain']) .find-mark.current,
  :global([data-effects='calm']) .find-mark.current { animation: none; }
</style>

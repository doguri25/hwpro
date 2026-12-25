<script lang="ts">
  // AI 제안에서 바뀔 글자를 종이 위에 덧그린다(찾기 덧그림과 같은 네모 계산, 같은 색 토큰). 지울 글자에는 줄을 긋고, 넣기만 하는
  // 곳에는 넣을 자리를 세로줄로 보인다. 새 글 딱지는 아래 글을 가리므로 지금 곳(또는 마우스가 올라간 곳)에만 붙인다.
  // 누르면 그 제안을 빼거나 다시 넣는다. 꾸밈이라 aria-hidden이고 키보드 길은 제안 카드가 맡는다.
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import { chips } from './aiParts';
  import type { AiSession } from './aiSession.svelte';

  let { places, session }: { places: PagePlace[]; session: AiSession } = $props();

  /** 딱지의 높이와 글 위로 띄우는 틈(px). 화면 부품이라 확대와 상관없이 같다. */
  const CHIP_H = 22;
  const CHIP_GAP = 6;

  const items = $derived((session.shown?.marks ?? []).map((m) => ({ ...m, ...matchBoxes(places, m.rects) })).filter((m) => m.boxes.length > 0));
  /** 마우스가 올라간 제안(없으면 -1). */
  let hover = $state(-1);
  const chipOf = $derived(hover === -1 ? session.at : hover);
  const news = $derived(
    session.out.has(chipOf)
      ? []
      : chips(
          items
            .filter((m) => m.i === chipOf)
            .map((m) => ({ box: m.caret === 'after' && m.tail ? { left: m.tail.left, top: m.tail.top } : m.boxes[0], put: m.put })),
        ),
  );

  /** 눌림이 종이로 올라가지 않게, 카드의 초점이 빠지지 않게 한다. Svelte는 이 사건을 루트에서 위임하므로 요소에 직접 단다. */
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

<div class="ai-layer" aria-hidden="true">
  {#each items as m, k (k)}
    {@const excluded = session.out.has(m.i)}
    {#each m.boxes as b, n (n)}
      <!-- 꾸밈일 뿐 키보드 길은 카드가 맡는다. -->
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div
        class="ai-mark"
        class:current={session.at === m.i}
        class:excluded
        class:insert={m.caret !== null}
        data-testid="ai-mark"
        data-index={m.i}
        style:left="{b.left}px"
        style:top="{b.top}px"
        style:width="{b.width}px"
        style:height="{b.height}px"
        {@attach guard}
        onclick={() => session.toggle(m.i)}
        onpointerenter={() => (hover = m.i)}
        onpointerleave={() => (hover = -1)}
      >
        {#if !excluded}
          {#if m.caret === null}
            <span class="ai-strike"></span>
          {:else if m.caret === 'before' ? n === 0 : n === m.boxes.length - 1}
            <span class="ai-caret" class:after={m.caret === 'after'}></span>
          {/if}
        {/if}
      </div>
    {/each}
  {/each}
  {#each news as c, k (k)}
    <!-- 꼬리를 먼저 그려 윗부분이 딱지에 덮인다. -->
    <span class="ai-tail" style:left="{c.left + 7}px" style:top="{c.top - CHIP_GAP - 5}px"></span>
    <span class="ai-new" style:left="{c.left}px" style:top="{c.top - CHIP_H - CHIP_GAP}px" style:height="{CHIP_H}px" style:line-height="{CHIP_H}px">{c.text}</span>
  {/each}
</div>

<style>
  .ai-layer { position: absolute; inset: 0; pointer-events: none; overflow: visible; }
  .ai-mark {
    position: absolute;
    box-sizing: border-box;
    border-radius: 2px;
    background: var(--find-match);
    pointer-events: auto;
    cursor: pointer;
  }
  .ai-mark.current { background: var(--find-current); outline: 2px solid var(--find-current-edge); }
  /* 넣기만 하는 곳의 네모는 붙들어 둔 이웃 글자다: 그 글자가 바뀌는 것처럼 보이지 않게 칠하지 않는다. */
  .ai-mark.insert { background: transparent; outline: none; }
  .ai-mark.excluded { background: transparent; outline: 1px dashed var(--find-current-edge); outline-offset: -1px; }
  .ai-strike {
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    height: 2px;
    margin-top: -1px;
    background: var(--find-strike);
  }
  .ai-caret {
    position: absolute;
    left: -2px;
    top: -2px;
    bottom: -2px;
    width: 4px;
    border-radius: 2px;
    background: var(--find-current-edge);
  }
  .ai-caret.after { left: auto; right: -2px; }
  .ai-new {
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
    white-space: nowrap;
  }
  .ai-tail {
    position: absolute;
    width: 9px;
    height: 9px;
    transform: rotate(45deg);
    background: var(--find-new-bg);
    box-shadow: 1.5px 1.5px 0 0 var(--find-new-edge);
  }
</style>

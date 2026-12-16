<script lang="ts">
  // 찾은 곳을 종이 위에 덧그린다(종이 SVG는 건드리지 않는다). 꾸밈이라 aria-hidden이고 키보드 초점은 받지 않는다(읽어 주기는 막대의 aria-live).
  // 편집 세션이 없어도(보기만 문서) 그려지도록 DocView의 `{#if editor}` 밖에 둔다.
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import type { FindSession } from './findSession.svelte';

  let { places, session }: { places: PagePlace[]; session: FindSession } = $props();

  /** 새 글 딱지 글 크기는 네모 높이의 고정 비율(M2 커서 미리 보기와 같은 0.75). 본문 글 크기에 맞추지 않는다. */
  const NEW_FONT_RATIO = 0.75;
  /** 새 글 딱지의 최대 너비(글 크기의 몇 배). 넘치면 말줄임. */
  const NEW_MAX_EM = 20;

  // 네모를 아는 곳(session.rects에 있는 곳)만 그린다.
  const items = $derived.by(() => {
    const r = session.result;
    if (!r) return [];
    const out: { i: number; boxes: ReturnType<typeof matchBoxes>['boxes']; tail: ReturnType<typeof matchBoxes>['tail']; locked: boolean }[] = [];
    for (const [i, rects] of session.rects) {
      const m = r.matches[i];
      if (!m) continue;
      const { boxes, tail } = matchBoxes(places, rects);
      if (boxes.length === 0) continue;
      out.push({ i, boxes, tail, locked: m.locked });
    }
    return out;
  });
  const replacing = $derived(session.replacing);
  const newText = $derived(session.query?.replace ?? '');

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
        data-testid="find-mark"
        data-index={it.i}
        style:left="{b.left}px"
        style:top="{b.top}px"
        style:width="{b.width}px"
        style:height="{b.height}px"
        style:pointer-events={clickable ? 'auto' : 'none'}
        {@attach guard}
        onclick={() => session.toggle(it.i)}
      >
        {#if preview}<span class="find-strike"></span>{/if}
        {#if it.locked}
          <svg class="lock" viewBox="0 0 12 12" width="10" height="10" focusable="false">
            <rect x="2" y="5.5" width="8" height="5.5" rx="1" fill="currentColor" />
            <path d="M4 5.5V4a2 2 0 0 1 4 0v1.5" fill="none" stroke="currentColor" stroke-width="1.2" />
          </svg>
        {/if}
      </div>
    {/each}
    {#if preview && it.tail && newText !== ''}
      <span
        class="find-new"
        style:left="{it.tail.left}px"
        style:top="{it.tail.top}px"
        style:height="{it.tail.height}px"
        style:line-height="{it.tail.height}px"
        style:font-size="{it.tail.height * NEW_FONT_RATIO}px"
        style:max-width="{NEW_MAX_EM}em"
        style:white-space="nowrap"
        style:overflow="hidden"
        style:text-overflow="ellipsis">{newText}</span
      >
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
  .find-mark.current {
    background: var(--find-current);
    outline: 2px solid var(--find-current-edge);
    outline-offset: 0;
    animation: find-flash 0.5s ease-out 1;
  }
  .find-mark.locked {
    opacity: 0.45;
    background-image: repeating-linear-gradient(135deg, transparent 0 3px, var(--find-strike) 3px 4px);
  }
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
    right: 1px;
    top: 1px;
    color: var(--find-strike);
  }
  .find-new {
    position: absolute;
    box-sizing: border-box;
    padding: 0 2px;
    background: var(--find-new-bg);
    color: var(--find-new-fg);
    font-family: 'Noto Sans KR', sans-serif;
    border-radius: 2px;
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

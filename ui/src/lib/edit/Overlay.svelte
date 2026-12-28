<script lang="ts">
  // 종이 SVG 위의 덧그림 층: 커서, 선택 사각형, 미리 보이는 글. 종이는 건드리지 않고 클릭도 가로채지 않는다.
  // 스크롤 내용과 같은 좌표계에 놓인다(부모가 position: relative인 스크롤 내용 상자).
  import type { CaretRect, SelRect } from '../protocol';
  import { caretBox, selBoxes, type PagePlace } from './geometry';

  let {
    places,
    caret,
    selection,
    preview,
    left = [],
    showCaret,
    guide = '',
  }: {
    places: PagePlace[];
    caret: CaretRect | null;
    selection: SelRect[];
    preview: string;
    /** 커서가 떠난 자리에서 그려지기를 기다리는 글. */
    left?: { at: CaretRect; text: string }[];
    showCaret: boolean;
    /** 커서가 선 채울 곳의, 종이에 그리지 못한 안내문. */
    guide?: string;
  } = $props();

  const boxes = $derived(selBoxes(places, selection));
  const cbox = $derived(caret ? caretBox(places, caret) : null);
  /** 커서가 쪽의 오른쪽 절반에 있으면 안내문을 왼쪽으로 편다. */
  const leftward = $derived(places.some((p) => p.page === caret?.page && !!cbox && cbox.left > p.left + (p.width ?? Infinity) / 2));
  const runs = $derived(left.map((r) => ({ text: r.text, box: caretBox(places, r.at) })));
  const fontSize = $derived(cbox ? cbox.height * 0.75 : 0);
  let textEl = $state<HTMLSpanElement>();
  let textWidth = $state(0);

  // 미리 보이는 글의 너비를 재서 커서를 그 끝으로 옮긴다.
  $effect(() => {
    void preview;
    void fontSize;
    textWidth = preview && textEl ? textEl.getBoundingClientRect().width : 0;
  });
</script>

<div class="overlay" aria-hidden="true">
  {#each boxes as b, i (i)}
    <div class="sel" style:left="{b.left}px" style:top="{b.top}px" style:width="{b.width}px" style:height="{b.height}px"></div>
  {/each}
  {#each runs as { text, box: b }, i (i)}
    {#if b}
      <span
        class="preview"
        style:left="{b.left}px"
        style:top="{b.top}px"
        style:height="{b.height}px"
        style:line-height="{b.height}px"
        style:font-size="{b.height * 0.75}px">{text}</span
      >
    {/if}
  {/each}
  {#if cbox}
    {#if preview}
      <span
        bind:this={textEl}
        class="preview"
        style:left="{cbox.left}px"
        style:top="{cbox.top}px"
        style:height="{cbox.height}px"
        style:line-height="{cbox.height}px"
        style:font-size="{fontSize}px">{preview}</span
      >
    {/if}
    {#if showCaret}
      <div
        class="caret"
        style:left="{cbox.left + (preview ? textWidth : 0)}px"
        style:top="{cbox.top}px"
        style:height="{cbox.height}px"
      ></div>
      {#if guide && !preview}
        <div class="slot-guide glass" class:leftward style:left="{cbox.left}px" style:top="{cbox.top}px">{guide}</div>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .overlay {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .sel {
    position: absolute;
    background: var(--selection, rgba(26, 92, 255, 0.22));
  }
  .caret {
    position: absolute;
    width: 2px;
    background: var(--caret, #1a5cff);
    animation: caret-blink 1.06s steps(1) infinite;
  }
  .preview {
    position: absolute;
    white-space: pre;
    background: var(--paper, #fff);
    color: #111;
    font-family: 'Noto Sans KR', sans-serif;
  }
  /* 줄 위에 뜬다. 첫 글자가 커서와 나란하다. */
  .slot-guide {
    position: absolute;
    z-index: 7;
    width: max-content;
    max-width: 320px;
    padding: 4px 10px;
    border-radius: 12px;
    color: var(--text);
    font-size: 12px;
    line-height: 1.4;
    transform: translate(-10px, calc(-100% - 5px));
  }
  .slot-guide.leftward { transform: translate(calc(-100% + 10px), calc(-100% - 5px)); }
  @keyframes caret-blink {
    0% { opacity: 1; }
    50% { opacity: 0; }
  }
  @media (prefers-reduced-motion: reduce) { .caret { animation: none; } }
  :global([data-effects='plain']) .caret,
  :global([data-effects='calm']) .caret { animation: none; }
</style>

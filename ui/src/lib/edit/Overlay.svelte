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
  }: {
    places: PagePlace[];
    caret: CaretRect | null;
    selection: SelRect[];
    preview: string;
    /** 커서가 떠난 자리에서 그려지기를 기다리는 글. */
    left?: { at: CaretRect; text: string }[];
    showCaret: boolean;
  } = $props();

  const boxes = $derived(selBoxes(places, selection));
  const cbox = $derived(caret ? caretBox(places, caret) : null);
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
  @keyframes caret-blink {
    0% { opacity: 1; }
    50% { opacity: 0; }
  }
  @media (prefers-reduced-motion: reduce) { .caret { animation: none; } }
  :global([data-effects='plain']) .caret,
  :global([data-effects='calm']) .caret { animation: none; }
</style>

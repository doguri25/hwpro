<script lang="ts">
  // 닫힌 기록 부채: 지금 쪽 뒤에 겹친 종이(최대 3장)와, 겹친 종이가 삐져나온 오른쪽 가장자리 띠의 손잡이.
  // 부모가 이 컴포넌트를 쪽 상자와 같은 자리·크기로 놓는다(종이 뒤에 그려지게 쪽보다 먼저).
  // 모양은 시연 화면 `stage/Paper.svelte`의 `.sheet`와 같다(오른쪽 아래 축, STACK_ANGLES·STACK_PIVOT, --fan-*-i).
  import { STACK_ANGLES, STACK_PIVOT } from './fanLayout';
  import { HISTORY_TEXT } from './historyText';

  let {
    count,
    onopen,
  }: {
    /** 지난 모습 수. 0이면 아무것도 그리지 않는다. 3장까지만 그린다. */
    count: number;
    /** 손잡이를 누르거나(글쇠 Enter·Space 포함) 24px 넘게 끌었다. */
    onopen: () => void;
  } = $props();

  /** 이만큼 넘게 끌면 펼친다(px). */
  const DRAG_OPEN_PX = 24;

  const n = $derived(Math.max(0, Math.min(3, Math.floor(count))));

  // 끌기: 누른 자리, 이번 끌기에서 이미 열었는지, 놓은 뒤 오는 click을 한 번 무시할지.
  let start: { x: number; y: number } | null = null;
  let opened = false;
  let swallowClick = false;
  let moved = false;

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    start = { x: e.clientX, y: e.clientY };
    opened = false;
    moved = false;
    swallowClick = false;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
  }

  function onpointermove(e: PointerEvent) {
    if (!start || opened) return;
    const d = Math.hypot(e.clientX - start.x, e.clientY - start.y);
    if (d > 4) moved = true;
    if (d > DRAG_OPEN_PX) {
      opened = true;
      onopen();
    }
  }

  function onpointerup() {
    // 끌었으면(열었든 덜 끌었든) 놓은 뒤 오는 click은 누르기가 아니다.
    swallowClick = moved || opened;
    start = null;
  }

  function onclick() {
    if (swallowClick) {
      swallowClick = false;
      return;
    }
    onopen();
  }
</script>

{#if n > 0}
  <div class="stack">
    {#each { length: n } as _, i (i)}
      <div
        class="sheet"
        style="--rot: {STACK_ANGLES[i]}deg; --py: {STACK_PIVOT[i]}; --fill: var(--fan-fill-{i}); --stroke: var(--fan-stroke-{i}); z-index: {3 - i};"
        aria-hidden="true"
      ></div>
    {/each}
    <button
      type="button"
      class="handle"
      data-fan-handle
      aria-label={HISTORY_TEXT.fanName}
      title={HISTORY_TEXT.fanName}
      {onclick}
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointercancel={onpointerup}
    ></button>
  </div>
{/if}

<style>
  .stack {
    position: absolute;
    inset: 0;
    /* 쌓임 맥락을 만들되 층은 쪽(z-index 없음)과 같게: 부모가 쪽보다 먼저 두어 쪽 뒤에 그려진다. 손잡이만 누를 수 있다. */
    z-index: 0;
    pointer-events: none;
    /* 시안 값은 480px 폭 종이 기준이라 쪽 폭에 맞춰 늘린다(--u = 쪽 폭 / 480). */
    container-type: inline-size;
  }
  .sheet, .handle { --u: calc(100cqw / 480); }
  .sheet {
    position: absolute;
    inset: 0;
    background: var(--fill);
    border: 1px solid var(--stroke);
    transform-origin: 100% calc(100% + var(--py) * var(--u));
    transform: rotate(var(--rot));
  }
  /* 겹친 종이가 삐져나온 오른쪽 가장자리 띠(종이 밖). 가장 많이 기운 장(8.6°)이 삐져나온 폭쯤이다. */
  .handle {
    position: absolute;
    left: 100%;
    top: 0;
    width: calc(56 * var(--u));
    height: 100%;
    margin: 0;
    padding: 0;
    border: 0;
    border-radius: 0 10px 10px 0;
    background: transparent;
    cursor: grab;
    pointer-events: auto;
    touch-action: none;
  }
  .handle:active { cursor: grabbing; }
  .handle:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  /* 가리키면 겹친 종이 테두리가 조금 밝아진다(종이 바깥). */
  .stack:has(.handle:hover) .sheet,
  .stack:has(.handle:focus-visible) .sheet { border-color: var(--mark-b); }
  @media (prefers-reduced-motion: no-preference) {
    .sheet { transition: border-color 0.2s; }
    :global([data-effects='plain']) .sheet { transition: none; }
  }
</style>

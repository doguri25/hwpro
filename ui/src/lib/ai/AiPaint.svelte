<script lang="ts">
  // AI에 보낼 문단을 종이 위에 옅게 칠한다. 색만으로 말하지 않게 왼쪽에 얇은 빛 줄을 곁들인다(함께 보내기만 하는 문단은 점줄이다).
  // 칠한 문단이 모두 화면 안에 그려졌을 때만 세션에 알린다(`drawn`): 그래야 막대의 Enter 한 번으로 보낼 수 있다.
  // 꾸밈이라 aria-hidden이고 누름을 받지 않는다. 화면 읽기는 막대의 딱지가 맡는다.
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import type { AiPreview } from './aiPreview.svelte';

  let { places, view, session, paper, onreveal }: {
    places: PagePlace[];
    /** 보이는 칸(종이 판의 좌표). */
    view: { left: number; top: number; width: number; height: number };
    session: AiPreview;
    /** 그 쪽의 그림이 이 수정 번호까지 그려져 있는가. */
    paper: (page: number, revision: number) => boolean;
    /** 이 높이가 보이게 스크롤한다. */
    onreveal: (top: number, height: number) => void;
  } = $props();

  /** 위의 알약 줄과 아래의 입력 막대에 가리는 높이(px). */
  const HEAD = 72;
  const FOOT = 107;
  /** 글보다 조금 넓게 칠한다. */
  const PAD = { x: 5, y: 2 };

  const painted = $derived(session.painted);
  /** 문단마다, 쪽마다 네모 하나. */
  const areas = $derived.by(() => {
    if (!painted) return [];
    return painted.rects.map((rects, i) => ({
      role: painted.ready.parts[i].role,
      boxes: [...new Set(rects.map((r) => r.page))].flatMap((page) => {
        const b = matchBoxes(places, rects.filter((r) => r.page === page)).boxes;
        if (b.length === 0) return [];
        const left = Math.min(...b.map((x) => x.left));
        const top = Math.min(...b.map((x) => x.top));
        const width = Math.max(...b.map((x) => x.left + x.width)) - left;
        const height = Math.max(...b.map((x) => x.top + x.height)) - top;
        return [{ page, left, top, width, height }];
      }),
    }));
  });
  const boxes = $derived(areas.flatMap((a) => a.boxes));

  /** 칠한 문단이 모두 화면 안에 있고 그 글도 종이에 그려져 있다. 네모를 못 받은 문단이 있으면 아니다. */
  const all = $derived(
    !!painted &&
      areas.every((a) => a.boxes.length > 0) &&
      boxes.every(
        (b) =>
          b.top >= view.top + HEAD &&
          b.top + b.height <= view.top + view.height - FOOT &&
          b.left >= view.left &&
          b.left + b.width <= view.left + view.width &&
          paper(b.page, painted.ready.revision),
      ),
  );

  // `requestAnimationFrame`은 그리기 직전이라 그 뒤의 차례에 알린다(AiCard와 같다).
  $effect(() => {
    const p = painted;
    if (!p || !all) return;
    let after: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => (after = setTimeout(() => session.drawn(p))));
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(after);
      session.undrawn();
    };
  });

  // 새로 칠한 것이 화면 밖이면 보이게 한다. 한 화면에 다 들어가면 모두, 아니면 하나도 안 보일 때만 첫 곳을.
  let shown: unknown = null;
  $effect(() => {
    if (!painted || painted === shown || boxes.length === 0) return;
    shown = painted;
    const top = Math.min(...boxes.map((b) => b.top));
    const bottom = Math.max(...boxes.map((b) => b.top + b.height));
    const [from, to] = [view.top + HEAD, view.top + view.height - FOOT];
    if (bottom - top <= to - from) {
      if (top < from || bottom > to) onreveal(top, bottom - top);
    } else if (!boxes.some((b) => b.top < to && b.top + b.height > from)) onreveal(boxes[0].top, boxes[0].height);
  });
</script>

<div class="ai-paint-layer" aria-hidden="true">
  {#each areas as a, i (i)}
    {#each a.boxes as b (b.page)}
      <div
        class="ai-paint"
        class:aside={a.role !== 'target'}
        data-testid="ai-paint"
        data-role={a.role}
        style:left="{b.left - PAD.x}px"
        style:top="{b.top - PAD.y}px"
        style:width="{b.width + PAD.x * 2}px"
        style:height="{b.height + PAD.y * 2}px"
      ></div>
    {/each}
  {/each}
</div>

<style>
  .ai-paint-layer { position: absolute; inset: 0; pointer-events: none; overflow: visible; }
  .ai-paint {
    position: absolute;
    box-sizing: border-box;
    border-radius: 0 5px 5px 0;
    background: color-mix(in srgb, var(--find-current-edge) 13%, transparent);
    animation: come 0.16s ease-out;
  }
  .ai-paint::before {
    content: '';
    position: absolute;
    left: -5px;
    top: 0;
    bottom: 0;
    width: 4px;
    border-radius: 2px;
    background: linear-gradient(180deg, var(--find-new-edge), var(--find-current-edge));
    box-shadow: 0 0 9px 1px color-mix(in srgb, var(--find-current-edge) 55%, transparent);
  }
  .ai-paint.aside { background: color-mix(in srgb, var(--find-current-edge) 6%, transparent); }
  .ai-paint.aside::before {
    background: repeating-linear-gradient(180deg, var(--find-current-edge) 0 4px, transparent 4px 8px);
    box-shadow: none;
  }
  @keyframes come { from { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .ai-paint { animation: none; } }
  :global([data-effects='plain']) .ai-paint { animation: none; }
  :global([data-effects='plain']) .ai-paint::before { box-shadow: none; }
</style>

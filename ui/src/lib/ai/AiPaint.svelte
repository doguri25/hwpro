<script lang="ts">
  // AI에 보낼 문단의 자리를 종이 위에 옅게 칠한다. 어디인지 알릴 뿐이고, 무엇이 나가는지는 막대 위의 띠가 글로 보인다(`SendCard`).
  // 색만으로 말하지 않게 왼쪽에 얇은 빛 줄을 곁들인다(함께 보내기만 하는 문단은 점줄이다).
  // 꾸밈이라 aria-hidden이고 누름을 받지 않는다.
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import type { AiPreview } from './aiPreview.svelte';

  let { places, view, session, onreveal }: {
    places: PagePlace[];
    /** 보이는 칸(종이 판의 좌표). */
    view: { top: number; height: number };
    session: AiPreview;
    /** 이 높이가 보이게 스크롤한다. */
    onreveal: (top: number, height: number) => void;
  } = $props();

  /** 위의 알약 줄과 아래의 입력 막대에 가리는 높이(px). 막대 위의 띠는 그 위로 더 덮는다. */
  const HEAD = 72;
  const FOOT = 107;
  /** 글보다 조금 넓게 칠한다. */
  const PAD = { x: 5, y: 2 };

  const painted = $derived(session.painted);
  /** 문단마다, 쪽마다 네모 하나. */
  const areas = $derived(
    session.rects.map((rects, i) => ({
      role: painted?.ready.parts[i]?.role,
      boxes: [...new Set(rects.map((r) => r.page))].flatMap((page) => {
        const b = matchBoxes(places, rects.filter((r) => r.page === page)).boxes;
        if (b.length === 0) return [];
        const left = Math.min(...b.map((x) => x.left));
        const top = Math.min(...b.map((x) => x.top));
        const width = Math.max(...b.map((x) => x.left + x.width)) - left;
        const height = Math.max(...b.map((x) => x.top + x.height)) - top;
        return [{ page, left, top, width, height }];
      }),
    })),
  );

  // 새로 칠한 것이 화면 밖이거나 띠에 가리면 한 번 보이게 한다. 한 화면에 다 들어가면 모두, 아니면 고칠 첫 곳을.
  let shown: unknown = null;
  $effect(() => {
    const boxes = areas.flatMap((a) => a.boxes);
    if (!painted || painted === shown || session.measured !== painted || boxes.length === 0) return;
    shown = painted;
    const reveal = (top: number, bottom: number) => {
      if (top < view.top + HEAD || bottom > view.top + view.height - FOOT - session.tall) onreveal(top, bottom - top + session.tall);
    };
    const top = Math.min(...boxes.map((b) => b.top));
    const bottom = Math.max(...boxes.map((b) => b.top + b.height));
    const first = areas.find((a) => a.role === 'target' && a.boxes.length > 0)?.boxes[0] ?? boxes[0];
    if (bottom - top <= view.height - HEAD - FOOT - session.tall) reveal(top, bottom);
    else reveal(first.top, first.top + first.height);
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

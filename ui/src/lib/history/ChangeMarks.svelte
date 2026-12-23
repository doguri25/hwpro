<script lang="ts">
  // 바뀐 곳 빛 띠: 고른 지난 모습과 지금이 다른 곳을 쪽 바깥 여백(부채는 왼쪽, 바뀐 곳 보기는 오른쪽)에 세로 띠로 그린다(종이 안에는 아무것도 그리지 않는다).
  // 모양·색은 시연 화면 `stage/Paper.svelte`의 `.mark`와 같다. 부모가 보이는 쪽의 자리만 `places`로 준다.
  import type { DiffMark } from '../protocol';
  import type { PagePlace } from '../edit/geometry';

  let {
    marks,
    places,
    zoom,
    current = null,
    right = false,
  }: {
    marks: DiffMark[];
    /** 보이는 쪽의 자리(스크롤 내용 좌표). 여기 없는 쪽의 표시는 그리지 않는다. */
    places: PagePlace[];
    /** 지금 확대 배율(쪽 좌표 → 화면 px). */
    zoom: number;
    /** 바뀐 곳 보기에서 지금 짚은 곳. */
    current?: DiffMark | null;
    /** 띠를 쪽 오른쪽 바깥에 둔다(왼쪽 위는 저장 카드가 덮는다). */
    right?: boolean;
  } = $props();

  /** 띠 폭과 쪽 왼쪽 가장자리에서 띠 오른쪽 끝까지의 틈(px). */
  const BAR_W = 8;
  const GAP = 24;
  /** 띠의 가장 짧은 높이, 지운 곳 점의 지름(px). */
  const MIN_H = 8;

  const shown = $derived.by(() => {
    const byPage = new Map(places.map((p) => [p.page, p]));
    const out: { key: string; kind: DiffMark['kind']; left: number; top: number; height: number; now: boolean }[] = [];
    marks.forEach((m, i) => {
      const p = byPage.get(m.page);
      if (!p) return;
      const y = p.top + m.y * zoom;
      const left = right && p.width !== undefined ? p.left + p.width + GAP : p.left - GAP - BAR_W;
      const now = m === current;
      if (m.kind === 'removed') {
        out.push({ key: `${i}`, kind: m.kind, left, top: y - MIN_H / 2, height: MIN_H, now });
      } else {
        out.push({ key: `${i}`, kind: m.kind, left, top: y, height: Math.max(MIN_H, m.height * zoom), now });
      }
    });
    return out;
  });
</script>

{#each shown as m (m.key)}
  <span
    class="mark"
    class:removed={m.kind === 'removed'}
    class:now={m.now}
    data-kind={m.kind}
    style:left="{m.left}px"
    style:top="{m.top}px"
    style:height="{m.height}px"
    aria-hidden="true"
  ></span>
{/each}

<style>
  .mark {
    position: absolute;
    width: 8px;
    border-radius: 6px;
    background: linear-gradient(to bottom, var(--mark-a), var(--mark-b));
    box-shadow: 0 0 10px 1px var(--mark-b);
    pointer-events: none;
    z-index: 1;
  }
  .mark.now { outline: 2px solid var(--text); outline-offset: 3px; }
  /* 지운 곳: 그 자리의 짧은 점(속이 빈 고리로 "없어진 것"을 띠와 가른다). */
  .mark.removed {
    border-radius: 50%;
    background: transparent;
    border: 2px solid var(--mark-a);
    box-sizing: border-box;
  }
  @media (prefers-reduced-motion: no-preference) {
    .mark { animation: mark-in 0.3s ease-out both; transform-origin: 50% 0; }
    :global([data-effects='plain']) .mark { animation: none; }
  }
  @keyframes mark-in {
    from { opacity: 0; transform: scaleY(0.4); }
    to { opacity: 1; transform: none; }
  }
  :global([data-effects='plain']) .mark { box-shadow: none; }
</style>

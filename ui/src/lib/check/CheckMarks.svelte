<script lang="ts">
  // 표기 검사가 찾은 곳: 종이 위 덧칠(찾기 덧그림과 같은 색)과 쪽 왼쪽 여백의 빛 띠(지난 모습의 `ChangeMarks` 그대로).
  // 종이 SVG는 건드리지 않는다. 꾸밈이라 aria-hidden이고 누름을 받지 않는다(고치기는 카드가 맡는다).
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import ChangeMarks from '../history/ChangeMarks.svelte';
  import type { DiffMark } from '../protocol';
  import type { CheckSession } from './checkSession.svelte';

  let {
    session,
    places,
    zoom,
    bars = true,
  }: {
    session: CheckSession;
    places: PagePlace[];
    zoom: number;
    /** 여백의 빛 띠를 그린다(모두 보기, 지난 모습과 견주는 중에는 끈다). */
    bars?: boolean;
  } = $props();

  const items = $derived(
    session.stale
      ? []
      : [...session.rects].flatMap(([i, rects]) => {
          const f = session.shown?.findings[i];
          return f ? [{ i, f, rects, boxes: matchBoxes(places, rects).boxes }] : [];
        }),
  );
  /** 한 줄에 여럿 있어도 띠는 하나. */
  const marks = $derived.by(() => {
    const byLine = new Map<string, DiffMark>();
    if (bars) {
      for (const { f, rects } of items) {
        for (const r of rects) {
          byLine.set(`${r.page}:${Math.round(r.y)}`, { kind: 'changed', at: f.start, page: r.page, y: r.y, height: r.height });
        }
      }
    }
    return [...byLine.values()];
  });
</script>

<div class="check-layer" aria-hidden="true">
  {#each items as it (it.i)}
    {#each it.boxes as b, k (k)}
      <div
        class="check-mark"
        class:current={session.at === it.i}
        class:locked={it.f.locked}
        data-testid="check-mark"
        style:left="{b.left}px"
        style:top="{b.top}px"
        style:width="{b.width}px"
        style:height="{b.height}px"
      ></div>
    {/each}
  {/each}
</div>
<ChangeMarks {marks} {places} {zoom} />

<style>
  .check-layer { position: absolute; inset: 0; pointer-events: none; overflow: visible; }
  .check-mark {
    position: absolute;
    box-sizing: border-box;
    background: var(--find-match);
    border-radius: 2px;
  }
  .check-mark.locked { background: transparent; outline: 1px dashed var(--find-strike); opacity: 0.6; }
  .check-mark.current { background: var(--find-current); outline: 2px solid var(--find-current-edge); opacity: 1; }
</style>

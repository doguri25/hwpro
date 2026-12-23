<script lang="ts" module>
  /** 읽어 주기 글(계획 "글귀" 표). */
  export const TABLE_OVERLAY_TEXT = {
    chosen: (rows: number, cols: number) => `칸 ${rows}줄 ${cols}칸 고름`,
    cleared: '칸 고르기 풀림',
  };
</script>

<script lang="ts">
  // 고른 칸을 종이 위에 덧칠한다. 쪽마다 그 쪽에 실린 칸 네모만 칠하고(쪽 넘는 표는 두 쪽에 나뉘어 칠해진다),
  // 고르기·풀기를 읽어 준다. 종이 SVG는 건드리지 않는다. 덧그림 층(스크롤 내용 좌표, inset 0) 안에 두고 눌림은 받지 않는다.
  // 금 끌기: 잠기지 않은 표의 세로 금과 가로 금마다 좁은 손잡이(col-resize·row-resize)를 두고, 그 손잡이만 눌림을 받는다. 끄는 동안 미리 보기 선과
  // 두 이웃 칸의 새 너비나 그 줄의 새 높이 딱지(mm)를 보이고, 놓으면 `onLineDrop`에 명령 하나와 그 금을 그린 목록의 수정 번호를 넘긴다
  // (그사이 문서가 바뀌었는지는 받는 쪽이 제 차례에 본다). Esc면 그만둔다. 금 위에 놓인 그림이나 글상자를 눌렀으면 그 누름은 편집면의 것이다.
  import { toScreen, type PagePlace } from '../edit/geometry';
  import type { TableItem, TableRef } from '../protocol';
  import { lines, rowLines, type Neighbors, type RowLine } from './grid';
  import { LINE_TOL, ROW_TOL, clamp, mmText, newWidths, rowHeight, toCmd, toRowCmd, type LineCmd, type LineTable } from './lineDrag';
  import { sameTableRef, type TableSession } from './tableSession.svelte';

  let {
    places,
    session,
    labels = TABLE_OVERLAY_TEXT,
    onLineDrop,
    covered,
  }: {
    places: PagePlace[];
    session: TableSession;
    labels?: { chosen: (rows: number, cols: number) => string; cleared: string };
    /** 금을 놓았을 때 보낼 `TableMoveLine`이나 `TableRowHeight`. 없으면 금 손잡이를 두지 않는다. */
    onLineDrop?: (cmd: LineCmd, revision: number) => void;
    /** 그 점(쪽 px)의 금이 표 위에 놓인 것에 가렸는가. 그림은 바로 알고, 글상자는 핵심부에 물어야 안다. */
    covered?: (page: number, x: number, y: number) => boolean | Promise<boolean>;
  } = $props();

  let layer = $state<HTMLElement | null>(null);

  /** 손잡이: 잠기지 않은 표의 세로 금(배치된 쪽만). */
  const handles = $derived.by(() => {
    const out: { key: string; at: TableRef; page: number; line: number; left: number; top: number; width: number; height: number }[] = [];
    if (!onLineDrop) return out;
    for (const p of places) {
      (session.items.get(p.page) ?? []).forEach((t, k) => {
        if (t.locked) return;
        for (const [i, l] of lines(t).entries()) {
          const s = toScreen(p, l.x, l.top);
          const width = Math.max(6, 2 * LINE_TOL * p.scale);
          out.push({ key: `${p.page}:${k}:${i}`, at: t.at, page: p.page, line: l.line, left: s.x - width / 2, top: s.y, width, height: (l.bottom - l.top) * p.scale });
        }
      });
    }
    return out;
  });

  /** 이 조각의 앞뒤 조각(다음 단이거나 다음 쪽이다). 그 쪽의 목록이 아직 없으면 모른다. */
  function neighbors(t: TableItem): Neighbors {
    const parts = session.byRef(t.at);
    const i = parts.indexOf(t);
    const known = (page: number) => page < 0 || session.items.has(page);
    const at = (j: number, page: number) => (parts[j]?.page === t.page || known(page) ? (parts[j] ?? null) : undefined);
    return { prev: at(i - 1, t.page - 1), next: at(i + 1, t.page + 1) };
  }

  /** 가로 금 손잡이. */
  const rowHandles = $derived.by(() => {
    const out: { key: string; at: TableRef; page: number; line: RowLine; left: number; top: number; width: number; height: number }[] = [];
    if (!onLineDrop) return out;
    for (const p of places) {
      (session.items.get(p.page) ?? []).forEach((t, k) => {
        if (t.locked) return;
        for (const [i, l] of rowLines(t, neighbors(t), t.titleRows).entries()) {
          const s = toScreen(p, l.left, l.y);
          const height = Math.max(4, 2 * ROW_TOL * p.scale);
          out.push({ key: `${p.page}:${k}:${i}`, at: t.at, page: p.page, line: l, left: s.x, top: s.y - height / 2, width: (l.right - l.left) * p.scale, height });
        }
      });
    }
    return out;
  });

  /** 끄는 중인 가로 금(그 줄의 토막 모두). */
  let rowDrag = $state<{ page: number; lines: RowLine[]; dy: number } | null>(null);
  const rowPreview = $derived.by(() => {
    const d = rowDrag;
    const p = d && places.find((q) => q.page === d.page);
    if (!d || !p) return null;
    const h = rowHeight(d.lines[0].h, d.dy);
    const segs = d.lines.map((l) => {
      const s = toScreen(p, l.left, l.y - l.h + h);
      return { left: s.x, top: s.y, width: (l.right - l.left) * p.scale };
    });
    return { segs, label: mmText(h) };
  });

  /** 끄는 중인 세로 금. */
  let drag = $state<{ table: LineTable; line: number; dx: number } | null>(null);

  /** 미리 보기 선(그 표가 실린 배치된 쪽마다)과 딱지. */
  const preview = $derived.by(() => {
    const d = drag;
    if (!d) return null;
    const segs: { page: number; left: number; top: number; height: number }[] = [];
    for (const p of places)
      for (const t of session.items.get(p.page) ?? []) {
        if (!sameTableRef(t.at, d.table.at)) continue;
        for (const l of lines(t).filter((q) => q.line === d.line)) {
          const s = toScreen(p, l.x + d.dx, l.top);
          segs.push({ page: p.page, left: s.x, top: s.y, height: (l.bottom - l.top) * p.scale });
        }
      }
    const w = newWidths(d.table, d.line, d.dx);
    const label = [w.left, w.right].filter((v): v is number => v !== null).map(mmText).join(' · ');
    return { segs, label };
  });

  function toPagePx(e: MouseEvent, page: number): { x: number; y: number } | null {
    const p = places.find((q) => q.page === page);
    if (!p || !layer) return null;
    const r = layer.getBoundingClientRect();
    return { x: (e.clientX - r.left - p.left) / p.scale, y: (e.clientY - r.top - p.top) / p.scale };
  }

  let stopDrag: (() => void) | null = null;

  function begin(e: PointerEvent, h: { at: TableRef; page: number; line: number }) {
    const g = session.grid(h.at);
    const item = session.byRef(h.at)[0];
    if (!g || !item) return;
    const table: LineTable = { ...g, at: item.at, x: item.x, placeW: item.placeW };
    follow(e, h.page, (dx) => (drag = { table, line: h.line, dx: clamp(table, h.line, dx) }), () => toCmd(table, h.line, drag?.dx ?? 0));
  }

  function beginRow(e: PointerEvent, h: { at: TableRef; page: number; line: RowLine }) {
    const row = rowHandles.filter((r) => r.page === h.page && r.line.row === h.line.row && sameTableRef(r.at, h.at)).map((r) => r.line);
    follow(e, h.page, (_, dy) => (rowDrag = { page: h.page, lines: row, dy }), () => toRowCmd(h.at, h.line.row, h.line.h, rowDrag?.dy ?? 0));
  }

  /** 누른 데서 움직인 만큼(쪽 px)을 `move`에 주고, 놓으면 `cmd`가 만든 명령을 넘긴다. */
  function follow(e: PointerEvent, page: number, move: (dx: number, dy: number) => void, cmd: () => LineCmd | null) {
    const start = toPagePx(e, page);
    if (e.button !== 0 || !onLineDrop || !start) return;
    const over = covered?.(page, start.x, start.y) ?? false;
    if (over === true) return void onPaper(e);
    e.preventDefault();
    stopDrag?.();
    const rev = session.revision;
    let moved: PointerEvent | null = null;
    let released: PointerEvent | null = null;
    move(0, 0);
    const onmove = (ev: PointerEvent) => {
      moved = ev;
      const q = toPagePx(ev, page);
      if (q) move(q.x - start.x, q.y - start.y);
    };
    const onup = (ev: PointerEvent) => {
      const last = moved;
      onmove(ev);
      moved = last;
      released = ev;
      const c = cmd();
      finish();
      const drop = () => c && onLineDrop?.(c, rev);
      if (over) void over.then((yes) => yes || drop());
      else drop();
    };
    const onkey = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape') return;
      ev.preventDefault();
      ev.stopPropagation();
      finish();
    };
    const finish = () => {
      window.removeEventListener('pointermove', onmove);
      window.removeEventListener('pointerup', onup);
      window.removeEventListener('pointercancel', finish);
      window.removeEventListener('keydown', onkey, true);
      drag = null;
      rowDrag = null;
      stopDrag = null;
    };
    window.addEventListener('pointermove', onmove);
    window.addEventListener('pointerup', onup);
    window.addEventListener('pointercancel', finish);
    window.addEventListener('keydown', onkey, true);
    stopDrag = finish;
    // 글상자였으면 끌기를 거두고 그사이의 누름·움직임·뗌을 편집면에 넘긴다. Esc로 그만두었거나 내려갔으면 넘기지 않는다.
    if (over)
      void over.then((yes) => {
        if (!yes || (stopDrag !== finish && !released)) return;
        if (!released) finish();
        onPaper(e);
        if (moved) window.dispatchEvent(new PointerEvent('pointermove', moved));
        if (released) window.dispatchEvent(new PointerEvent('pointerup', released));
      });
  }

  /** 손잡이가 받은 누름을 그 아래 편집면이 받은 것으로 한다. */
  function onPaper(e: PointerEvent): void {
    layer?.dispatchEvent(new PointerEvent('pointerdown', e));
  }

  // 내려가면 끄는 중이던 것을 버린다.
  $effect(() => () => stopDrag?.());

  /** 눌림이 편집면으로 올라가지 않게 요소에 직접 단다(PictureOverlay `guard`와 같은 까닭). */
  function guard(start: (e: PointerEvent) => void) {
    return (node: HTMLElement) => {
      const down = (e: Event) => {
        e.stopPropagation();
        start(e as PointerEvent);
      };
      const keepFocus = (e: Event) => {
        e.preventDefault();
        e.stopPropagation();
      };
      node.addEventListener('pointerdown', down);
      node.addEventListener('mousedown', keepFocus);
      return () => {
        node.removeEventListener('pointerdown', down);
        node.removeEventListener('mousedown', keepFocus);
      };
    };
  }

  const boxes = $derived.by(() => {
    const out: { page: number; left: number; top: number; width: number; height: number }[] = [];
    for (const b of session.boxes()) {
      const p = places.find((q) => q.page === b.page);
      if (!p) continue;
      const s = toScreen(p, b.x, b.y);
      out.push({ page: b.page, left: s.x, top: s.y, width: b.w * p.scale, height: b.h * p.scale });
    }
    return out;
  });

  let live = $state('');
  /** 마지막으로 읽은 범위(같은 선택의 목록이 다시 와도 다시 읽지 않는다). */
  let said: string | null = null;
  $effect(() => {
    const sel = session.selection;
    if (!sel) {
      if (said !== null) live = labels.cleared;
      said = null;
      return;
    }
    const r = sel.range;
    const key = `${JSON.stringify(sel.table)}:${r.top}:${r.left}:${r.bottom}:${r.right}`;
    if (key === said) return;
    said = key;
    live = labels.chosen(r.bottom - r.top + 1, r.right - r.left + 1);
  });
</script>

<div class="table-layer" bind:this={layer}>
  {#each boxes as b, i (i)}
    <div
      class="table-cell-sel"
      data-testid="table-cell-sel"
      data-page={b.page}
      style:left="{b.left}px"
      style:top="{b.top}px"
      style:width="{b.width}px"
      style:height="{b.height}px"
    ></div>
  {/each}
  {#each handles as h (h.key)}
    <div
      class="table-line-handle"
      data-testid="table-line-handle"
      data-line={h.line}
      data-page={h.page}
      style:left="{h.left}px"
      style:top="{h.top}px"
      style:width="{h.width}px"
      style:height="{h.height}px"
      style:cursor="col-resize"
      {@attach guard((e) => begin(e, h))}
    ></div>
  {/each}
  {#each rowHandles as h (h.key)}
    <div
      class="table-line-handle"
      data-testid="table-row-handle"
      data-row={h.line.row}
      data-page={h.page}
      style:left="{h.left}px"
      style:top="{h.top}px"
      style:width="{h.width}px"
      style:height="{h.height}px"
      style:cursor="row-resize"
      {@attach guard((e) => beginRow(e, h))}
    ></div>
  {/each}
  {#if rowPreview}
    {#each rowPreview.segs as g, i (i)}
      <div class="table-row-preview" data-testid="table-row-preview" style:left="{g.left}px" style:top="{g.top}px" style:width="{g.width}px"></div>
    {/each}
    <div class="table-line-label" data-testid="table-line-label" style:left="{rowPreview.segs[0].left}px" style:top="{rowPreview.segs[0].top}px">
      {rowPreview.label}
    </div>
  {/if}
  {#if preview}
    {#each preview.segs as g, i (i)}
      <div
        class="table-line-preview"
        data-testid="table-line-preview"
        style:left="{g.left}px"
        style:top="{g.top}px"
        style:height="{g.height}px"
      ></div>
    {/each}
    {#if preview.segs[0] && preview.label}
      <div class="table-line-label" data-testid="table-line-label" style:left="{preview.segs[0].left}px" style:top="{preview.segs[0].top}px">
        {preview.label}
      </div>
    {/if}
  {/if}
</div>
<p class="sr-only" aria-live="polite" data-testid="table-live">{live}</p>

<style>
  .table-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .table-line-handle {
    position: absolute;
    pointer-events: auto;
    touch-action: none;
  }
  .table-line-preview {
    position: absolute;
    width: 0;
    border-left: 1.5px dashed var(--pic-edge, #1a5cff);
    pointer-events: none;
  }
  .table-row-preview {
    position: absolute;
    height: 0;
    border-top: 1.5px dashed var(--pic-edge, #1a5cff);
    pointer-events: none;
  }
  .table-line-label {
    position: absolute;
    transform: translate(-50%, calc(-100% - 4px));
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 11px;
    line-height: 16px;
    white-space: nowrap;
    color: var(--pic-handle, #fff);
    background: var(--pic-edge, #1a5cff);
    pointer-events: none;
  }
  .table-cell-sel {
    position: absolute;
    background: var(--selection, rgba(26, 92, 255, 0.22));
  }
</style>

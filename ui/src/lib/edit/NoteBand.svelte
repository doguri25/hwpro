<script lang="ts">
  // 각주나 미주에 커서가 있는 동안의 덧그림: 왼쪽에 얇은 금과 이름표("각주"·"미주"), 각주면 지우기 단추 하나. 본문은 흐리지 않고, 단추
  // 말고는 누르기도 막지 않는다. 단추는 글쇠로 닿지 않는다: 글쇠로는 입력 막대의 `/각주지우기`를 쓴다. 글상자는 테두리가 이미 있어
  // 읽기 도구에 알리기만 한다.
  import type { Backend, DocId, NoNote, TextPos } from '../protocol';
  import type { EditorSession } from './editor.svelte';
  import type { PagePlace } from './geometry';
  import { noteMarks, type NoteMark } from './noteBand';
  import { BOX_TEXT, ENDNOTE_TEXT, NOTE_TEXT } from './zoneText';

  let { places, editor, backend, docId, ondrop }: {
    /** 보이는 쪽들의 자리. */
    places: PagePlace[];
    editor: EditorSession;
    backend: Pick<Backend, 'docMove' | 'docSelect'>;
    docId: DocId;
    /** 이 각주를 지운다. */
    ondrop: () => void;
  } = $props();

  /** 단추를 눌러도 편집면의 초점이 남고, 종이의 누르기로 치지 않는다(ZoneBand `guard`와 같다). */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => {
      e.stopPropagation();
      e.preventDefault();
    };
    const kinds = ['pointerdown', 'mousedown', 'dblclick'] as const;
    for (const k of kinds) node.addEventListener(k, stop);
    return () => {
      for (const k of kinds) node.removeEventListener(k, stop);
    };
  }

  /** 치는 동안에는 묻지 않는다: 잠깐 멈추면 늘어난 줄까지 다시 잰다. */
  const QUIET_MS = 150;

  /** 커서가 든 각주나 미주의 글귀. 그 밖이면 null. */
  const words = $derived(editor.caret?.zone === 'footnote' ? NOTE_TEXT : editor.caret?.zone === 'endnote' ? ENDNOTE_TEXT : null);
  /** 커서가 든 각주나 미주(처음 자리)를 글로 적은 것. 그 밖이면 빈 글. */
  const note = $derived.by(() => {
    const c = editor.caret;
    if (!c || !words) return '';
    // 각주 걸음은 맨 끝이다: 표 칸에 달린 각주면 그 앞에 칸의 걸음이 있다.
    const { cell } = c.pos;
    return JSON.stringify({ ...c.pos, offset: 0, cell: [...cell.slice(0, -1), { ...cell[cell.length - 1], para: 0 }] });
  });
  let shown = $state.raw<{ note: string; marks: NoteMark[] } | null>(null);

  $effect(() => {
    void editor.revision;
    const my = note;
    if (my === '') {
      shown = null;
      return;
    }
    let stale = false;
    const ask = async () => {
      const a = await backend.docMove(docId, JSON.parse(my) as TextPos, 'docStart', null);
      const b = await backend.docMove(docId, a.pos, 'docEnd', null);
      const s = await backend.docSelect(docId, a.pos, b.pos);
      if (!stale) shown = { note: my, marks: noteMarks(a.rect, s.rects) };
    };
    // 못 물으면 앞의 것을 그대로 둔다(그사이 각주가 없어졌으면 커서가 곧 나온다).
    const t = setTimeout(() => void ask().catch(() => {}), shown?.note === my ? QUIET_MS : 0);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  const bars = $derived(
    (shown?.note === note ? shown.marks : []).flatMap((m, i) => {
      const p = places.find((q) => q.page === m.page);
      return p ? [{ i, left: p.left + m.x * p.scale, top: p.top + m.top * p.scale, height: m.height * p.scale }] : [];
    }),
  );
</script>

<div class="layer" aria-hidden="true">
  {#each bars as b (b.i)}
    <div class="bar" data-testid="note-band" style:left="{b.left}px" style:top="{b.top}px" style:height="{b.height}px">
      {#if b.i === 0}<span>{words?.label}</span>{/if}
    </div>
  {/each}
</div>
{#each bars.filter((b) => b.i === 0 && words === NOTE_TEXT) as b (b.i)}
  {@const why = editor.noteShut && NOTE_TEXT.cannotDrop[editor.noteShut as NoNote]}
  <button
    type="button"
    class="glass"
    tabindex="-1"
    style:left="{b.left}px"
    style:top="{b.top}px"
    title={why ?? undefined}
    aria-label={NOTE_TEXT.dropLabel}
    aria-disabled={why !== null}
    {@attach guard}
    onpointerenter={() => void editor.askNoteShut()}
    onclick={() => why === null && ondrop()}>{NOTE_TEXT.drop}</button
  >
{/each}
<!-- 읽기 도구에는 들어갈 때 한 번. 상자는 늘 있고 글만 바뀌어야 읽는다. -->
<p class="note-say sr-only" role="status">{words ? words.entered : editor.caret?.zone === 'textBox' ? BOX_TEXT.entered : ''}</p>

<style>
  .layer { position: absolute; inset: 0; pointer-events: none; }
  /* 종이는 어느 테마에서나 희다. */
  .bar {
    position: absolute;
    width: 2px;
    margin-left: -2px;
    border-radius: 1px;
    background: color-mix(in srgb, var(--pic-edge) 75%, transparent);
    animation: fade 0.18s ease-out;
  }
  span {
    position: absolute;
    top: 0;
    right: 7px;
    color: var(--pic-edge);
    font-size: 11px;
    font-weight: 600;
    line-height: 1.3;
    white-space: nowrap;
  }
  /* 이름표의 왼쪽, 첫 줄 높이의 가운데. */
  button {
    position: absolute;
    z-index: 5;
    height: 24px;
    margin-top: -3px;
    padding: 0 10px;
    border: 0;
    border-radius: 12px;
    color: var(--text);
    font-size: 11.5px;
    font-weight: 500;
    line-height: 24px;
    white-space: nowrap;
    transform: translateX(calc(-100% - 38px));
    animation: fade 0.18s ease-out;
  }
  button:hover { color: var(--pic-edge); }
  button[aria-disabled='true'] { opacity: 0.45; cursor: default; }
  button[aria-disabled='true']:hover { color: var(--text); }
  @keyframes fade { from { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) {
    .bar, button { animation: none; }
  }
</style>

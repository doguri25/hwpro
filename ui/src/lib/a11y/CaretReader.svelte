<script lang="ts">
  // 화면 낭독기: 커서를 옮기면 그 문단(같은 문단 안이면 그 자리의 글자)을 숨은 aria-live 자리에 싣는다.
  // 옮기는 글쇠나 누르기 뒤의 커서만 읽어, 치는 동안에는 말이 없다. 글을 치는 숨은 입력칸은 건드리지 않는다.
  import { untrack } from 'svelte';
  import type { Backend, Caret, DocId, TextPos } from '../protocol';

  let {
    ed,
    backend,
    docId,
  }: {
    ed: { readonly caret: Caret | null; readonly composing: string; readonly selection: unknown } | null;
    backend: Pick<Backend, 'docText'>;
    docId: DocId;
  } = $props();

  const MOVES = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown']);
  let said = $state('');
  let armed = false;
  let flip = false;
  let asked = 0;
  let last: { ed: object; para: string; offset: number } | null = null;

  const paraKey = (c: Caret) => JSON.stringify([c.zone ?? null, c.pos.section, c.pos.para, c.pos.cell]);

  /** `from`부터 그 문단 끝까지. 핵심부는 문단 길이를 넘는 자리를 거절하므로 다음 문단 머리까지(마지막 문단이면 컨테이너 끝까지) 읽는다. */
  async function rest(from: TextPos): Promise<string | null> {
    const get = (to: TextPos) => backend.docText(docId, from, to).catch(() => null);
    let text = (await get({ ...from, para: from.para + 1, offset: 0 })) ?? (await get({ ...from, section: from.section + 1, para: 0, offset: 0 }));
    if (text === null) {
      // 머리말·각주의 마지막 문단: 끝 자리를 반씩 좁혀 찾는다.
      let lo = from.offset;
      for (let hi = 65_536; lo < hi; ) {
        const mid = Math.ceil((lo + hi) / 2);
        if ((await get({ ...from, offset: mid })) === null) hi = mid - 1;
        else lo = mid;
      }
      text = await get({ ...from, offset: lo });
    }
    return text?.split('\n')[0] ?? null;
  }

  async function read(pos: TextPos, whole: boolean): Promise<void> {
    const mine = ++asked;
    const line = await rest(whole ? { ...pos, offset: 0 } : pos);
    const text = line === null || whole ? line : ([...line][0] ?? '');
    if (mine !== asked || text === null) return;
    const words = text === '' ? (whole ? '빈 줄' : '문단 끝') : text === ' ' ? '빈칸' : text;
    // 같은 글이 잇따라도 다시 읽히게 끝에 붙임 빈칸을 번갈아 둔다.
    flip = !flip;
    said = flip ? words : `${words}\u00a0`;
  }

  $effect(() => {
    const session = ed;
    const caret = session?.caret ?? null;
    if (!session || !caret) return;
    untrack(() => {
      const now = { ed: session, para: paraKey(caret), offset: caret.pos.offset };
      const prev = last;
      last = now;
      if (!armed || prev?.ed !== session || session.composing !== '' || session.selection !== null) return;
      if (prev.para !== now.para) void read(caret.pos, true);
      else if (prev.offset !== now.offset) void read(caret.pos, false);
    });
  });
</script>

<svelte:window
  onkeydowncapture={(e) => (armed = MOVES.has(e.code) || (e.code === 'Tab' && (ed?.caret?.pos.cell.length ?? 0) > 0))}
  onpointerupcapture={() => (armed = true)}
/>

<p class="sr-only" aria-live="polite" data-testid="caret-live">{said}</p>

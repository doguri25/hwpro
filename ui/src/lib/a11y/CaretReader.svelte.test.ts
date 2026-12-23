import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import type { Backend, Caret, TextPos } from '../protocol';
import CaretReader from './CaretReader.svelte';

const paras = ['가나 다', '라마', ''];
const backend = {
  // 핵심부처럼: 없는 문단·문단 길이를 넘는 자리는 거절하고, 뒤 구역의 자리는 끝으로 자른다.
  docText: async (_d: string, from: TextPos, to: TextPos) => {
    const end = to.section > from.section ? { para: paras.length - 1, offset: [...paras.at(-1)!].length } : to;
    if (paras[end.para] === undefined || end.offset > [...paras[end.para]!].length) throw new Error('BAD_POSITION');
    return paras
      .slice(from.para, end.para + 1)
      .map((p, i) => [...p].slice(i === 0 ? from.offset : 0, from.para + i === end.para ? end.offset : undefined).join(''))
      .join('\n');
  },
} as unknown as Backend;
const caret = (para: number, offset: number): Caret => ({ pos: { section: 0, para, offset, cell: [] }, rect: null });

class Ed {
  caret = $state.raw<Caret | null>(caret(0, 0));
  composing = $state('');
  selection = $state.raw(null);
}

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) void unmount(app);
  app = null;
});

function setup() {
  const ed = new Ed();
  const target = document.body.appendChild(document.createElement('div'));
  app = mount(CaretReader, { target, props: { ed, backend, docId: 'd' } });
  flushSync();
  const said = () => target.querySelector('[aria-live]')!.textContent!.trim();
  const move = async (key: string, to: Caret) => {
    window.dispatchEvent(new KeyboardEvent('keydown', { code: key }));
    ed.caret = to;
    flushSync();
    await new Promise((r) => setTimeout(r, 5));
    flushSync();
  };
  return { ed, said, move };
}

describe('CaretReader', () => {
  it('글쇠로 옮기면 문단이 바뀔 때는 문단을, 안에서는 글자를 싣는다', async () => {
    const { said, move } = setup();
    expect(said()).toBe('');
    await move('ArrowDown', caret(1, 0));
    expect(said()).toBe('라마');
    await move('ArrowRight', caret(1, 1));
    expect(said()).toBe('마');
    await move('End', caret(1, 2));
    expect(said()).toBe('문단 끝');
    await move('ArrowDown', caret(2, 0));
    expect(said()).toBe('빈 줄');
    await move('ArrowUp', caret(0, 2));
    expect(said()).toBe('가나 다');
    await move('ArrowRight', caret(0, 2));
    await move('ArrowLeft', caret(0, 1));
    await move('ArrowRight', caret(0, 2));
    expect(said()).toBe('빈칸');
  });

  it('치는 동안에는 읽지 않는다', async () => {
    const { ed, said, move } = setup();
    await move('KeyR', caret(0, 1));
    expect(said()).toBe('');
    ed.composing = '가';
    await move('ArrowDown', caret(1, 0));
    expect(said()).toBe('');
  });
});

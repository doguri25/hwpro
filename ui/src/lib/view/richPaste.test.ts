// 서식까지 붙이기(Ctrl+Alt+V, 막대의 `/서식까지 붙이기`): 이 앱이 마지막으로 복사한 글일 때만 모양까지, 아니면 글만 붙이고 까닭을 말한다.
import { describe, expect, test, vi } from 'vitest';
import type { CharProps, EditCmd, FormatState, TextPos } from '../protocol';
import { READ_MS } from '../ai/aiSession.svelte';
import { AI_TEXT } from '../ai/aiText';
import { RICH_TEXT } from '../edit/richText';
import { clip, commit, compose, key, sleep, tabApps, type, type TestApp } from './tabFixture';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
vi.mock('../native', async (original) => ({ ...((await original()) as Record<string, unknown>), clipMark: () => os().mark(), clipRead: () => os().read() }));

const { os, setup } = tabApps();
const DELAYS = [[0, 0], [30, 5], [3, 25]] as const;

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const ctrl = (s: TestApp, k: string, init: KeyboardEventInit = {}) => key(s.ta(), k, { ctrlKey: true, ...init });
/** Ctrl+Alt+V. 브라우저의 붙여넣기 사건으로 이어지지 않아야 한다. */
const rich = (s: TestApp, init: KeyboardEventInit = {}) => expect(ctrl(s, 'v', { altKey: true, code: 'KeyV', ...init }).defaultPrevented).toBe(true);
/** 사건 안에서 곧바로 썼으면 운영체제 클립보드에 옮긴다. */
const copy = (s: TestApp, how: 'copy' | 'cut' = 'copy') => {
  const { store } = clip(s.ta(), how);
  if (store['text/plain'] !== undefined) os().put(store['text/plain']);
  return store['text/plain'] !== undefined;
};
const paste = (s: TestApp) => {
  if (!clip(s.ta(), 'paste', { 'text/plain': os().board }).e.defaultPrevented) throw new Error('막지 않은 붙여넣기');
};
const undo = (s: TestApp) => ctrl(s, 'z');
const chars = (s: TestApp, t: string) => (key(s.ta(), t[0]), type(s.ta(), t));
const cmds = (s: TestApp) => s.fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
const look = (s: TestApp, id: string, p: number, a: number, b: number): Promise<FormatState> => s.fake.docFormat(id, at(p, a), at(p, b));

const LINES = ['굵은 제목 줄', '가운데 본문 줄', '', '끝 문단입니다'];
/** 여느 문서 `나.hwp`(꾸민 두 줄, 빈 줄, 끝 줄)를 앞에 둔다. `other`는 함께 열 다른 문서의 이름, `texts`는 `LINES`와 길이가 같은 글. */
async function app(delay = { edit: 0, ask: 0 }, other?: string, texts = LINES) {
  const put = (p: number, a: number, b: number, props: CharProps): EditCmd => ({ kind: 'FormatChars', start: at(p, a), end: at(p, b), props });
  const lines: EditCmd[] = texts.flatMap((t, i): EditCmd[] => [{ kind: 'InsertText', at: at(i, 0), text: t }, ...(i < texts.length - 1 ? [{ kind: 'SplitParagraph' as const, at: at(i, [...t].length) }] : [])]);
  const s = await setup(delay, async (fake, b) => {
    if (other) fake.addEditable(other, ['첫 줄', '']);
    await fake.docEdit(b, [
      { kind: 'DeleteRange', from: at(0, 0), to: at(0, 5) },
      ...lines,
      put(0, 0, 7, { bold: true, size: 2000 }),
      put(1, 4, 6, { italic: true, color: '#ff0000' }),
      { kind: 'FormatParas', start: at(0, 0), end: at(1, 0), props: { align: 'center' } },
    ]);
  });
  s.go('나.hwp');
  await s.calm();
  const start = s.fake.textOf(s.b);
  expect(start).toEqual(texts);
  /** 문단 `p`의 맨 앞에서 `q`의 끝까지 고른다. */
  const pick = (p: number, q = p) => {
    s.pressBody(p);
    for (let i = p; i < q; i++) key(s.ta(), 'ArrowDown', { shiftKey: true });
    key(s.ta(), 'End', { shiftKey: true });
  };
  const rest = () => s.calm(12);
  return { ...s, pick, rest };
}

describe('붙일 것을 가린다', () => {
  test('다른 앱에서 새로 복사한 뒤에는 옛 글이 아니라 그 글을 모양 없이 붙이고 까닭을 말한다', async () => {
    const s = await app();
    s.pick(0);
    await s.calm();
    expect(copy(s)).toBe(true);
    os().outside('바깥 글');
    s.pressBody(2);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)).toEqual(['굵은 제목 줄', '가운데 본문 줄', '바깥 글', '끝 문단입니다']);
    expect((await look(s, s.b, 2, 0, 3)).chars.bold).toBe(false);
    expect(s.notice()).toContain(RICH_TEXT.foreign);
  });

  test('앞선 복사가 아직 클립보드에 쓰는 중이어도 같다', async () => {
    const s = await app({ edit: 60, ask: 10 });
    s.pick(0);
    expect(copy(s)).toBe(false);
    await s.flush(5);
    os().outside('바깥 글');
    s.pressBody(2);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe('바깥 글');
    expect((await look(s, s.b, 2, 0, 3)).chars.bold).toBe(false);
  });

  test('입력칸에서 복사한 같은 글은 이 앱의 것이지만 모양이 없다', async () => {
    const s = await app();
    s.pick(0);
    await s.calm();
    copy(s);
    await s.calm();
    const el = document.body.appendChild(document.createElement('input'));
    el.value = LINES[0];
    el.setSelectionRange(0, el.value.length);
    clip(el, 'copy');
    el.remove();
    s.pressBody(2);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe(LINES[0]);
    expect((await look(s, s.b, 2, 0, 7)).chars.bold).toBe(false);
    expect(s.notice()).toContain(RICH_TEXT.plain);
  });
});

describe('앞선 복사가 아직 쓰는 중이면 온 것이 칸인지 글인지로 가린다', () => {
  /** 표의 둘째 줄 앞 두 칸을 끌어 고른다. */
  const drag = (s: TestApp) => {
    const init = (r: number, c: number) => ({ ...s.pointOf(r, c), button: 0, buttons: 1, bubbles: true, cancelable: true });
    s.view().dispatchEvent(new PointerEvent('pointerdown', init(1, 0)));
    for (const c of [0, 1]) window.dispatchEvent(new PointerEvent('pointermove', init(1, c)));
    window.dispatchEvent(new PointerEvent('pointerup', { ...init(1, 1), buttons: 0 }));
  };

  test('칸을 복사한 뒤 글을 복사하자마자 붙이면 글이 모양까지 온다', async () => {
    const s = await app({ edit: 20, ask: 4 });
    s.go('가.hwp');
    await s.calm();
    drag(s);
    copy(s);
    await s.calm();
    s.go('나.hwp');
    await s.calm();
    s.pick(0);
    expect(copy(s)).toBe(false);
    s.pressBody(2);
    rich(s);
    chars(s, '뒤');
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe(`${LINES[0]}뒤`);
    expect((await look(s, s.b, 2, 0, 7)).chars.bold).toBe(true);
    expect(s.notice()).toBe('');
  });

  test('글을 복사한 뒤 칸을 복사하자마자 붙이면 칸마다 들어간다', async () => {
    const s = await app({ edit: 20, ask: 4 });
    s.pick(0);
    await s.calm();
    expect(copy(s)).toBe(true);
    await s.calm();
    s.go('가.hwp');
    await s.calm();
    drag(s);
    expect(copy(s)).toBe(false);
    s.pressCell(2, 1);
    rich(s);
    await s.rest();
    expect(s.texts()[2]).toEqual(['G', 'D', 'E']);
    expect(s.notice()).toBe('');
  });

  test('칸을 골라 둔 채여도 글이면 전처럼 고르기를 풀고 커서 자리에 모양까지 넣는다', async () => {
    const run = async (slow: boolean) => {
      const s = await app({ edit: 20, ask: 4 });
      s.pick(0);
      if (!slow) await s.calm();
      copy(s);
      if (!slow) await s.calm();
      s.go('가.hwp');
      await (slow ? s.flush() : s.calm());
      drag(s);
      rich(s);
      await s.rest();
      const out = [s.texts(), s.notice(), cmds(s).at(-1)];
      await s.close();
      document.body.innerHTML = '';
      return out;
    };
    const want = await run(false);
    expect((want[2] as EditCmd[]).at(-1)?.kind).toBe('PasteRich');
    expect(await run(true)).toEqual(want);
  });
});

test('조합하던 글을 지우고 탭을 다녀온 문서에서 복사해도 모양까지 붙는다', async () => {
  const s = await app();
  // 저장까지 끝난 문서여야 한다: 저장을 기다리는 동안에는 상태를 다시 물어 번호를 따라잡는다.
  await s.fake.docFlush(s.b);
  await s.flush(600);
  s.pressBody(3);
  await s.calm();
  key(s.ta(), 'Process', { keyCode: 229 });
  compose(s.ta(), 'ㅎ');
  await s.calm();
  compose(s.ta(), '', false);
  commit(s.ta(), '');
  await s.calm();
  expect(s.fake.textOf(s.b)).toEqual(LINES);
  s.go('가.hwp');
  await s.calm();
  s.go('나.hwp');
  await s.calm();
  s.pick(0);
  await s.calm();
  copy(s);
  s.pressBody(2);
  rich(s);
  await s.rest();
  expect(s.fake.textOf(s.b)[2]).toBe(LINES[0]);
  expect((await look(s, s.b, 2, 0, 7)).chars.bold).toBe(true);
  expect(s.notice()).toBe('');
});

describe('모양까지 붙인다', () => {
  test('기다리지 않고 이어 눌러도 복사한 두 문단이 글자·문단 모양까지 온다. 알리지 않는다', async () => {
    for (const [edit, ask] of DELAYS) {
      const s = await app({ edit, ask });
      s.pick(0, 1);
      copy(s);
      s.pressBody(2);
      rich(s);
      await s.rest();
      expect(s.fake.textOf(s.b), `${edit}/${ask}`).toEqual([LINES[0], LINES[1], LINES[0], LINES[1], LINES[3]]);
      const [a, b] = [await look(s, s.b, 2, 0, 7), await look(s, s.b, 3, 4, 6)];
      expect([a.chars.bold, a.chars.size, a.paras.align, b.chars.italic, b.chars.color, b.paras.align]).toEqual([true, 2000, 'center', true, '#ff0000', 'center']);
      expect(s.notice()).toBe('');
      expect(cmds(s).at(-1)).toEqual([{ kind: 'PasteRich', at: at(2, 0), clip: 1 }]);
      undo(s);
      await s.rest();
      expect(s.fake.textOf(s.b)).toEqual(LINES);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('치자마자, 조합하다가 붙여도 글이 차례대로 들어가고 되돌리면 붙인 것만 사라진다', async () => {
    const s = await app({ edit: 20, ask: 4 });
    s.pick(0);
    copy(s);
    s.pressBody(3);
    chars(s, '가');
    key(s.ta(), 'Process', { keyCode: 229 });
    compose(s.ta(), '나');
    // 입력기가 쥔 글쇠로 온다.
    rich(s, { keyCode: 229 });
    commit(s.ta(), '나');
    await s.rest();
    expect(s.fake.textOf(s.b)[3]).toBe(`가나${LINES[0]}${LINES[3]}`);
    expect((await look(s, s.b, 3, 2, 9)).chars.bold).toBe(true);
    expect([(await look(s, s.b, 3, 0, 2)).chars.bold, (await look(s, s.b, 3, 9, 12)).chars.bold]).toEqual([false, false]);
    undo(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[3]).toBe(`가나${LINES[3]}`);
  });

  test('잘라내고 곧바로 붙인다: 지우기 전의 글과 모양을 기억하고, 되돌리기 두 번이면 처음과 같다', async () => {
    for (const [edit, ask] of DELAYS) {
      const s = await app({ edit, ask });
      const was = await look(s, s.b, 0, 0, 7);
      s.pick(0);
      await s.calm(8);
      expect(copy(s, 'cut')).toBe(true);
      rich(s);
      await s.rest();
      expect(s.fake.textOf(s.b), `${edit}/${ask}`).toEqual(LINES);
      expect((await look(s, s.b, 0, 0, 7)).chars).toEqual(was.chars);
      expect(s.notice()).toBe('');
      undo(s);
      await s.rest();
      expect(s.fake.textOf(s.b)[0]).toBe('');
      undo(s);
      await s.rest();
      expect(s.fake.textOf(s.b)).toEqual(LINES);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  // 지우기와 붙이기가 한 번에 들어간다(글만 붙일 때도 같다): 되돌리기는 한 번이다.
  test('고르자마자 잘라내고 붙여도 글과 모양을 잃지 않고, 되돌리면 처음과 같다', async () => {
    for (const [edit, ask] of DELAYS) {
      const s = await app({ edit, ask });
      const was = await look(s, s.b, 0, 0, 7);
      s.pick(0);
      expect(copy(s, 'cut')).toBe(false);
      rich(s);
      await s.rest();
      expect(s.fake.textOf(s.b), `${edit}/${ask}`).toEqual(LINES);
      expect((await look(s, s.b, 0, 0, 7)).chars).toEqual(was.chars);
      undo(s);
      await s.rest();
      expect(s.fake.textOf(s.b)).toEqual(LINES);
      expect((await look(s, s.b, 0, 0, 7)).chars).toEqual(was.chars);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('고른 글 위에 붙이면 그 글을 갈고, 다른 문서에도(복사한 문서를 닫은 뒤에도) 붙는다', async () => {
    const s = await app({ edit: 20, ask: 4 });
    s.pick(0);
    copy(s);
    s.pick(3);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[3]).toBe(LINES[0]);
    expect((await look(s, s.b, 3, 0, 7)).paras.align).toBe('center');
    s.go('가.hwp');
    s.pressBody(0);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.a)[0].startsWith(LINES[0])).toBe(true);
    expect((await look(s, s.a, 0, 0, 7)).chars.bold).toBe(true);
  });

  test('Ctrl+V와 Ctrl+Shift+V는 전과 같다', async () => {
    const s = await app();
    s.pick(0);
    await s.calm();
    copy(s);
    s.pressBody(2);
    await s.calm();
    paste(s);
    await s.rest();
    ctrl(s, 'V', { shiftKey: true, code: 'KeyV' });
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe(LINES[0] + LINES[0]);
    expect((await look(s, s.b, 2, 0, 14)).chars.bold).toBe(false);
    expect(cmds(s).flat().some((c) => c.kind === 'PasteRich')).toBe(false);
  });

  test('표의 칸을 복사했으면 여느 붙여넣기처럼 칸마다 들어간다', async () => {
    const run = async (put: (s: TestApp) => void) => {
      const s = await setup({ edit: 20, ask: 4 });
      const init = (r: number, c: number) => ({ ...s.pointOf(r, c), button: 0, buttons: 1, bubbles: true, cancelable: true });
      s.view().dispatchEvent(new PointerEvent('pointerdown', init(1, 0)));
      for (const c of [0, 1]) window.dispatchEvent(new PointerEvent('pointermove', init(1, c)));
      window.dispatchEvent(new PointerEvent('pointerup', { ...init(1, 1), buttons: 0 }));
      await s.calm();
      copy(s);
      s.pressCell(2, 1);
      put(s);
      await s.calm(12);
      const out = [s.texts(), cmds(s).flat().some((c) => c.kind === 'PasteRich')];
      await s.close();
      document.body.innerHTML = '';
      return out;
    };
    const want = await run(paste);
    expect((want[0] as string[][])[2]).toEqual(['G', 'D', 'E']);
    expect(await run((s) => void rich(s))).toEqual(want);
  });
});

describe('우분투의 웹뷰는 묶음 빈칸을 보통 빈칸으로 바꿔 쓴다', () => {
  const HARD = LINES.map((t) => t.replace(/ /g, '\u00a0'));

  test('그래도 이 앱에서 복사한 글로 알아보고 모양까지 붙인다. 묶음 빈칸도 남는다', async () => {
    for (const [edit, ask] of DELAYS)
      for (const last of [0, 1]) {
        os().gtk = true;
        const s = await app({ edit, ask }, undefined, HARD);
        s.pick(0, last);
        await s.calm();
        expect(copy(s)).toBe(true);
        expect(os().board).toBe(LINES.slice(0, last + 1).join('\n'));
        s.pressBody(2);
        rich(s);
        await s.rest();
        expect(s.fake.textOf(s.b), `${edit}/${ask}`).toEqual([HARD[0], HARD[1], ...HARD.slice(0, last + 1), HARD[3]]);
        expect((await look(s, s.b, 2, 0, 7)).chars.bold).toBe(true);
        expect(cmds(s).at(-1)!.map((c) => c.kind)).toEqual(['PasteRich']);
        expect(s.notice()).toBe('');
        await s.close();
        document.body.innerHTML = '';
      }
  });

  test('모양을 옮기지 못해 글만 붙일 때도 묶음 빈칸이 남는다', async () => {
    os().gtk = true;
    const s = await app(undefined, '라.odt', HARD);
    s.pick(0);
    await s.calm();
    copy(s);
    await s.flush(20);
    s.go('라.odt');
    await s.calm();
    s.pressBody(1);
    rich(s);
    await s.rest();
    const id = (await s.fake.docList()).find((d) => d.name === '라.odt')!.docId;
    expect(s.fake.textOf(id)).toEqual(['첫 줄', HARD[0]]);
    expect(s.notice()).toContain(RICH_TEXT.cannot);
  });

  test('다른 앱에서 새로 복사한 글은 여전히 가린다', async () => {
    os().gtk = true;
    const s = await app(undefined, undefined, HARD);
    s.pick(0);
    await s.calm();
    copy(s);
    os().outside('굵은 제목 글');
    s.pressBody(2);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe('굵은 제목 글');
    expect(s.notice()).toContain(RICH_TEXT.foreign);
  });
});

describe('모양을 옮기지 못하면 글만 붙인다', () => {
  // 두 형식 다 핵심부가 서식까지 붙이기를 거절한다: 글조차 들어가지 않으면 안 된다.
  test('마크다운과 ODT에서는 고른 글이 있든 없든 글만 붙이고 알린다', async () => {
    for (const name of ['다.md', '라.odt']) {
      for (const chosen of [false, true]) {
        const s = await app({ edit: 0, ask: 0 }, name);
        s.pick(0);
        await s.calm();
        copy(s);
        await s.flush(20);
        s.go(name);
        await s.calm();
        if (chosen) s.pick(0);
        else s.pressBody(1);
        rich(s);
        await s.rest();
        const id = (await s.fake.docList()).find((d) => d.name === name)!.docId;
        const what = `${name} ${chosen}`;
        expect(s.fake.textOf(id), what).toEqual(chosen ? [LINES[0], ''] : ['첫 줄', LINES[0]]);
        expect(s.notice(), what).toContain(RICH_TEXT.cannot);
        undo(s);
        await s.rest();
        expect(s.fake.textOf(id), what).toEqual(['첫 줄', '']);
        await s.close();
        document.body.innerHTML = '';
      }
    }
  });

  test('핵심부가 기억하지 못했거나 그사이 다른 것을 기억했다', async () => {
    const s = await app();
    s.pick(0);
    await s.calm();
    copy(s);
    await s.calm();
    await s.fake.docCopyRich(s.b, 0, at(1, 0), at(1, 3));
    s.pressBody(2);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)[2]).toBe(LINES[0]);
    expect(s.notice()).toContain(RICH_TEXT.plain);
    undo(s);
    await s.rest();
    expect(s.fake.textOf(s.b)).toEqual(LINES);
  });

  test('고칠 수 없는 문단이면 붙이지 않고 전과 같은 말로 알린다', async () => {
    const s = await app();
    s.fake.lockParagraph(s.b, 3);
    s.pick(0);
    await s.calm();
    copy(s);
    s.pressBody(3);
    rich(s);
    await s.rest();
    expect(s.fake.textOf(s.b)).toEqual(LINES);
    const said = s.notice();
    s.pressBody(3);
    await s.calm();
    paste(s);
    await s.rest();
    expect(said).not.toBe('');
    expect(s.notice()).toBe(said);
  });
});

const barInput = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
/** 막대에 적고 Enter를 친다. */
async function say(text: string): Promise<HTMLInputElement> {
  const bar = barInput();
  bar.focus();
  bar.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
  bar.value = text;
  bar.dispatchEvent(new Event('input', { bubbles: true }));
  await sleep(0);
  key(bar, 'Enter');
  return bar;
}

test('막대의 `/서식까지 붙이기`도 같은 일을 한다', async () => {
  const s = await app();
  s.pick(0);
  await s.calm();
  copy(s);
  s.pressBody(2);
  await s.calm();
  const bar = await say('/서식까지 붙이기');
  await s.rest();
  expect(s.fake.textOf(s.b)[2]).toBe(LINES[0]);
  expect((await look(s, s.b, 2, 0, 7)).chars.bold).toBe(true);
  expect(bar.value).toBe('');
});

// 붙이면 문서가 바뀌므로 제안은 거둔다. 그 앞에 카드가 듣기를 그쳐야 이어 친 Enter가 제안을 받지 않는다.
describe('AI 제안 카드가 듣는 중에 서식까지 붙인다', () => {
  const card = () => document.querySelector<HTMLElement>('[data-testid="ai-card"]');
  const on = () => card()?.dataset.listening !== undefined;
  const pasted = ['굵은 제목 줄', '가운데 본문 줄', '', '굵은 제목 줄'];
  const listening = async () => {
    const s = await app();
    s.pick(0);
    await s.calm();
    copy(s);
    s.pick(3);
    await s.calm();
    await say('더 공손하게');
    await s.rest();
    await s.flush(READ_MS + 60);
    expect(on()).toBe(true);
    return s;
  };

  test('종이의 Ctrl+Alt+V: 고른 글 자리에 모양까지 붙고, 이어 친 Enter는 문단을 나눈다', async () => {
    const s = await listening();
    s.ta().focus();
    for (const k of ['Control', 'Alt']) key(s.ta(), k, { ctrlKey: true, altKey: k === 'Alt' });
    expect(on()).toBe(true);
    let go = () => {};
    s.jam(s.b, new Promise<void>((r) => (go = r)));
    rich(s);
    const heard = on();
    key(s.ta(), 'Enter');
    await s.flush(20);
    go();
    await s.rest();
    expect([heard, card(), s.fake.textOf(s.b)]).toEqual([false, null, [...pasted, '']]);
    expect((await look(s, s.b, 3, 0, 7)).chars.bold).toBe(true);
    expect(s.notice()).toContain(AI_TEXT.stale);
  });

  test('막대의 Ctrl+Alt+V는 듣기만 끄고, `/서식까지 붙이기`는 붙인다', async () => {
    const s = await listening();
    expect(document.activeElement).toBe(barInput());
    key(barInput(), 'v', { ctrlKey: true, altKey: true, code: 'KeyV' });
    await s.rest();
    expect([on(), !!card(), s.fake.textOf(s.b)]).toEqual([false, true, LINES]);
    await say('/서식까지 붙이기');
    await s.rest();
    expect([card(), s.fake.textOf(s.b)]).toEqual([null, pasted]);
    expect((await look(s, s.b, 3, 0, 7)).chars.bold).toBe(true);
  });
});

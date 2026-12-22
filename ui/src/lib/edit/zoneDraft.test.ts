import { describe, expect, it } from 'vitest';
import type { TextPos } from '../protocol';
import type { Intent } from './intentQueue';
import { draftCaret, draftStep, madeSpots, shiftControls } from './zoneDraft';

const rect = { x: 113, y: 57, width: 567, height: 56 };
const at = (para: number, ...cell: [number, number, number][]): TextPos => ({
  section: 0, para, offset: 3, cell: cell.map(([control, c, p]) => ({ control, cell: c, para: p })),
});

describe('아직 없는 자리의 커서(draftCaret)', () => {
  it('왼쪽 끝, 머리말은 맨 위 줄, 꼬리말은 맨 아래 줄', () => {
    const h = draftCaret({ page: 2, which: 'header', rect });
    expect(h).toMatchObject({ page: 2, x: 113, y: 57 });
    const f = draftCaret({ page: 0, which: 'footer', rect });
    expect(f.y + f.height).toBeCloseTo(113);
    expect(f.height).toBe(h.height);
  });

  it('여백이 한 줄보다 좁으면 여백 안에 둔다', () => {
    expect(draftCaret({ page: 0, which: 'footer', rect: { ...rect, height: 5 } })).toEqual({ page: 0, x: 113, y: 57, height: 5 });
  });
});

describe('아직 없는 자리에서 입력마다 할 일(draftStep)', () => {
  const done = () => {};
  it.each<[ReturnType<typeof draftStep>, Intent[]]>([
    ['make', [
      { kind: 'type', text: '가' }, { kind: 'compose', text: 'ㄱ' }, { kind: 'paste', text: '글' }, { kind: 'enter' },
      { kind: 'zoneTool', tool: 'page', done }, { kind: 'zoneTool', tool: 'pages', done },
    ]],
    ['skip', [
      { kind: 'type', text: '' }, { kind: 'compose', text: '' }, { kind: 'paste', text: '' }, { kind: 'backspace' }, { kind: 'delete' }, { kind: 'cut' },
      { kind: 'eraseSelection' }, { kind: 'move', motion: 'left', extend: false }, { kind: 'move', motion: 'lineEnd', extend: true }, { kind: 'selectAll' },
      { kind: 'extendTo', page: 0, x: 0, y: 0 }, { kind: 'place', page: 0, x: 0, y: 0, extend: true },
    ]],
    ['say', [{ kind: 'pageBreak' }]],
    ['pass', [
      { kind: 'place', page: 0, x: 0, y: 0, extend: false }, { kind: 'undo' }, { kind: 'redo' }, { kind: 'leaveZone', done }, { kind: 'tidy', done },
      { kind: 'enterZone', page: 0, which: 'header', done }, { kind: 'probe', done }, { kind: 'zoneTool', tool: 'drop', done },
    ]],
  ])('%s', (want, list) => {
    for (const i of list) expect(`${i.kind} ${draftStep(i)}`).toBe(`${i.kind} ${want}`);
  });
});

describe('컨트롤 순번 밀림(shiftControls)', () => {
  it('만든 것 뒤의 표만 하나 밀리고, 치우면 돌아온다', () => {
    const table = at(0, [2, 1, 0], [0, 0, 1]);
    const pushed = at(0, [3, 1, 0], [0, 0, 1]);
    expect(shiftControls(table, at(0), 2, 1)).toEqual(pushed);
    expect(shiftControls(pushed, at(0), 2, -1)).toEqual(table);
    expect(shiftControls(at(0, [1, 0, 0]), at(0), 2, 1)).toEqual(at(0, [1, 0, 0]));
    expect(shiftControls(at(0, [4, 0, 0]), at(0), 2, -2)).toEqual(at(0, [2, 0, 0]));
  });

  it('본문 글과 다른 문단은 그대로다', () => {
    expect(shiftControls(at(0), at(0), 0, 1)).toEqual(at(0));
    expect(shiftControls(at(1, [2, 0, 0]), at(0), 0, 1)).toEqual(at(1, [2, 0, 0]));
  });
});

it('홀짝으로 나눈 것은 둘이다', () => {
  const m = { which: 'header' as const, at: at(0, [2, 0, 0]), edits: 0, both: true, split: false };
  expect(madeSpots(m)).toEqual([m.at]);
  expect(madeSpots({ ...m, split: true })).toEqual([m.at, at(0, [3, 0, 0])]);
});

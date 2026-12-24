// 탭을 바꿔도 하던 일이 그대로 끝난다: 남은 일이 있는 문서 보기는 숨긴 채 살려 두고, 다 하면 내린다.
import { describe, expect, test, vi } from 'vitest';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { TABLE_TEXT } from '../table/tableText';
import { clip, commit, compose, key, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });

vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
// 앱이 끌어 놓은 사진을 알리는 길만 시험이 쥔다.
const drops = vi.hoisted(() => ({ tell: (_: { dropId: number; x: number; y: number; count: number }) => {} }));
vi.mock('../native', async (original) => ({
  ...(await original<typeof import('../native')>()),
  onPicturesDropped: (cb: typeof drops.tell) => ((drops.tell = cb), () => {}),
}));

const { os, setup } = tabApps();

describe('탭을 바꿔도 앞서 한 차례대로 끝난다', () => {
  for (const leave of [false, true]) {
    const how = leave ? '탭 바꿈' : '그대로 둠';
    test(`글·Tab·붙이기(${how})`, async () => {
      const s = await setup();
      s.pressCell(1, 0);
      await s.calm();
      type(s.ta(), '가');
      key(s.ta(), 'Tab');
      clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
      if (leave) s.go('나.hwp');
      await s.calm();
      expect(s.texts()[1]).toEqual(['D가', '1', '2']);
    });

    test(`본문을 누르고 붙이기(${how})`, async () => {
      const s = await setup();
      s.pressCell(1, 0);
      await s.calm();
      s.pressBody(6);
      clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
      if (leave) s.go('나.hwp');
      await s.calm();
      expect(s.texts()[1]).toEqual(['D', 'E', 'F']);
      expect(s.texts(1)).toEqual([['1', '2']]);
    });

    test(`고른 칸 복사·아래 칸·붙이기(${how})`, async () => {
      const s = await setup();
      s.pressCell(1, 0);
      await s.calm();
      key(s.ta(), 'F5');
      await s.flush(10);
      key(s.ta(), 'ArrowRight', { shiftKey: true });
      clip(s.ta(), 'copy');
      key(s.ta(), 'ArrowDown');
      clip(s.ta(), 'paste', { 'text/plain': '옛글' });
      if (leave) s.go('나.hwp');
      await s.calm();
      expect(s.texts()).toEqual([['합침', 'C'], ['D', 'E', 'F'], ['D', 'E', 'I']]);
      expect(os().board).toBe('D\tE');
    });
  }

  // 상자는 본문 문단 0에 달려 본문에, 또는 아래 여백에 놓였다. 누른 답은 아래 여백에서는 편집 줄 밖으로 온다.
  for (const [where, y] of [['본문', 400], ['아래 여백', 1073]] as const) {
    for (const when of ['떠난 사이에', '돌아온 뒤에']) {
      test(`${where}의 글상자를 누르고 치고 붙이다 다녀오면 이어서 상자에 친다(누른 답이 ${when} 온다)`, async () => {
        const s = await setup();
        s.fake.setBox(s.a, { mark: { para: 0, offset: 1 }, paras: ['상자', '둘째'], frame: { x: 300, y, lines: 5 } });
        s.pressBody(6);
        await s.calm();
        // 누른 답을 붙잡고, 그 뒤의 요청은 돌아온 뒤에 답하게 한다(그동안 보기가 살아 있다).
        let answer = () => {};
        let rest = () => {};
        s.jam(s.a, new Promise<void>((r) => (answer = r)));
        s.press(301, y + 5);
        await s.flush();
        s.jam(s.a, new Promise<void>((r) => (rest = r)));
        if (where === '본문') {
          type(s.ta(), '가');
          key(s.ta(), 'Enter');
          clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
        }
        const was = s.view();
        const hits = () => s.fake.calls.filter((c) => c.name === 'doc_hit' && (c.args as { docId: string }).docId === s.a).length;
        const before = hits();
        s.go('나.hwp');
        type(s.ta(), '나');
        if (when === '떠난 사이에') answer();
        await s.calm();
        expect(hits() - before).toBe(when === '떠난 사이에' ? 1 : 0);
        s.go('가.hwp');
        expect(s.view()).toBe(was);
        answer();
        rest();
        await s.calm(12);
        type(s.ta(), '끝');
        await s.calm(12);
        expect(s.fake.marginTextOf(s.a, 'box')).toEqual(where === '본문' ? ['가', '1\t2끝상자', '둘째'] : ['끝상자', '둘째']);
        expect(s.fake.textOf(s.a)).toEqual(['표 앞 문단입니다.', '', '', '', '', '', '표 뒤 문단입니다.']);
        expect(s.fake.textOf(s.b)).toEqual(['나둘째 문서']);
        expect(s.views()).toHaveLength(1);
      });
    }
  }

  // 누른 뒤 떠났다 왔으면 판을 띄우지 않는다: 다른 일을 하다 돌아온 사람 앞에 갑자기 뜬다.
  test('빈 아래 여백을 누르고 답이 오기 전에 다녀오면 쪽 번호 판이 뜨지 않는다', async () => {
    const s = await setup();
    s.pressBody(6);
    await s.calm();
    let answer = () => {};
    s.jam(s.a, new Promise<void>((r) => (answer = r)));
    s.press(400, 1078);
    s.go('나.hwp');
    await s.calm();
    s.go('가.hwp');
    answer();
    await s.calm(12);
    const panel = () => document.querySelector(`[aria-label="${PAGE_NUMBER_TEXT.tool}"]`);
    expect(panel()).toBeNull();
    s.press(400, 1078);
    await s.calm();
    expect(panel()).not.toBeNull();
  });

  test('붙인 뒤 곧바로 다녀오면 종이도 그 뒤의 일도 그대로다', async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    type(s.ta(), '가');
    clip(s.ta(), 'paste', { 'text/plain': '서울특별시\t부산광역시' });
    s.go('나.hwp');
    s.go('가.hwp');
    await s.calm();
    expect(s.texts()[1]).toEqual(['서울특별시', '부산광역시', 'F']);
    expect(s.paper()).toContain('서울특별시|부산광역시|F');
    s.pressCell(1, 0);
    await s.calm();
    key(s.ta(), 'F5');
    await s.calm();
    key(s.ta(), 'Delete');
    await s.calm();
    expect(s.texts()[1]).toEqual(['', '부산광역시', 'F']);
    clip(s.ta(), 'paste', { 'text/plain': '7\t8' });
    await s.calm();
    expect(s.texts()[1]).toEqual(['7', '8', 'F']);
  });

  test('본문에 새 표를 붙이고 다녀오면 종이에도 표가 둘이다', async () => {
    const s = await setup();
    s.pressBody(6);
    await s.calm();
    clip(s.ta(), 'paste', { 'text/plain': '새칸\t2' });
    s.go('나.hwp');
    s.go('가.hwp');
    await s.calm();
    expect(s.texts(1)).toEqual([['새칸', '2']]);
    expect(s.paper()).toContain('새칸|2');
  });
});

describe('글을 조합하다가 끈 표의 금', () => {
  /** 손잡이를 눌러 오른쪽 아래로 20px 끌어 놓는다. `held`는 누른 채 하는 일이다. */
  const pull = async (s: TestApp, handle: string, held = () => {}) => {
    const el = s.view().querySelector(`[data-testid="${handle}"]`)!;
    const at = { clientX: 200, clientY: 200, button: 0, bubbles: true, cancelable: true };
    el.dispatchEvent(new PointerEvent('pointerdown', at));
    held();
    window.dispatchEvent(new PointerEvent('pointermove', { ...at, clientX: 220, clientY: 220 }));
    window.dispatchEvent(new PointerEvent('pointerup', { ...at, clientX: 220, clientY: 220 }));
    await s.calm();
  };
  const grips = [['가로 금', 'table-row-handle"][data-row="1', 'h'], ['세로 금', 'table-line-handle"][data-line="2', 'w']] as const;
  const start = async () => {
    const s = await setup({ edit: 3, ask: 1 });
    s.pressBody(0);
    await s.calm();
    return s;
  };

  for (const [name, handle, side] of grips) {
    test(`조합을 지우고 탭을 다녀와도 ${name}이 끌린다`, async () => {
      const s = await start();
      const was = (await s.box(1, 1))[side];
      compose(s.ta(), '가');
      compose(s.ta(), '', false);
      commit(s.ta(), '');
      await s.calm();
      s.go('나.hwp');
      await s.calm();
      s.go('가.hwp');
      await s.calm();
      await pull(s, handle);
      expect((await s.box(1, 1))[side]).toBeGreaterThan(was + 5);
      expect(s.notice()).not.toBe(TABLE_TEXT.lineStale);
    });

    const done = (s: TestApp) => commit(s.ta(), '가');
    const none = () => {};
    for (const [when, before, held, after] of [
      ['조합하는 중에', none, none, done],
      ['확정하자마자', done, none, none],
      ['누를 때 확정되어도', none, done, none],
    ] as const) {
      test(`${when} 끈 ${name}은 첫 번에 옮겨지고 글도 남는다`, async () => {
        const s = await start();
        const was = (await s.box(1, 1))[side];
        compose(s.ta(), '가');
        await s.calm();
        before(s);
        await pull(s, handle, () => held(s));
        expect((await s.box(1, 1))[side]).toBeGreaterThan(was + 5);
        expect(s.notice()).not.toBe(TABLE_TEXT.lineStale);
        after(s);
        await s.calm();
        expect(s.fake.textOf(s.a)[0]).toBe('가표 앞 문단입니다.');
      });
    }
  }
});

/** 크기만 있는 PNG. */
function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

// 사진과 문서를 함께 놓으면 앱은 사진을 먼저 알리고 문서를 연다: 사진을 받아 오기 전에 새 탭이 앞에 온다.
test('사진과 문서를 함께 놓으면 사진은 놓은 문서에 들어가고 문서는 새 탭으로 열린다', async () => {
  const s = await setup();
  s.pressBody(6);
  await s.calm();
  s.fake.pickedFiles = [{ name: '사진.png', bytes: png(8, 6) }];
  drops.tell({ dropId: 1, x: 200, y: 300, count: 1 });
  s.go('나.hwp');
  await s.calm(12);
  const put = s.fake.calls.filter((c) => c.name === 'doc_edit' && JSON.stringify(c.args).includes('InsertPicture'));
  expect(put.map((c) => (c.args as { docId: string }).docId)).toEqual([s.a]);
  expect(s.fake.calls.some((c) => c.name === 'pictures_done')).toBe(true);
  expect(document.body.textContent).not.toContain('먼저 열어');
});

// 누른 채로 다른 탭으로 가면 되풀이는 그 탭의 종이로 온다.
test('지우던 Backspace를 누른 채 탭을 바꿔도 다른 문서를 지우지 않고, 새로 누르면 되풀이까지 듣는다', async () => {
  const s = await setup();
  const hold = async () => {
    for (let i = 0; i < 3; i++) key(s.ta(), 'Backspace', { repeat: true });
    await s.calm();
  };
  s.pressBody(6);
  key(s.ta(), 'End');
  key(s.ta(), 'Backspace');
  await hold();
  const a = s.fake.textOf(s.a)[6];
  s.go('나.hwp');
  await s.calm();
  key(s.ta(), 'End');
  await hold();
  const b = s.fake.textOf(s.b)[0];
  key(s.ta(), 'Backspace');
  await hold();
  expect([a, b, s.fake.textOf(s.b)[0]]).toEqual(['표 뒤 문단', '둘째 문서', '둘']);
  s.go('가.hwp');
  await s.calm();
  key(s.ta(), 'End');
  await hold();
  expect(s.fake.textOf(s.a)).toEqual(['표 앞 문단입니다.', '', '', '', '', '', '표 뒤 문단']);
});

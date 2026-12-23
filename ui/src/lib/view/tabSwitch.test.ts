// 탭을 바꿔도 하던 일이 그대로 끝난다: 남은 일이 있는 문서 보기는 숨긴 채 살려 두고, 다 하면 내린다.
import { describe, expect, test, vi } from 'vitest';
import { clip, key, tabApps, type } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });

vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));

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
    test(`${where}의 글상자를 누르고 치고 붙이다 다녀오면 이어서 상자에 친다`, async () => {
      const s = await setup();
      s.fake.setBox(s.a, { mark: { para: 0, offset: 1 }, paras: ['상자', '둘째'], frame: { x: 300, y, lines: 5 } });
      s.pressBody(6);
      await s.calm();
      s.press(301, y + 5);
      if (where === '본문') {
        type(s.ta(), '가');
        key(s.ta(), 'Enter');
        clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
      }
      const was = s.view();
      s.go('나.hwp');
      type(s.ta(), '나');
      await s.flush(10);
      s.go('가.hwp');
      expect(s.view()).toBe(was);
      await s.calm(12);
      type(s.ta(), '끝');
      await s.calm(12);
      expect(s.fake.marginTextOf(s.a, 'box')).toEqual(where === '본문' ? ['가', '1\t2끝상자', '둘째'] : ['끝상자', '둘째']);
      expect(s.fake.textOf(s.a)).toEqual(['표 앞 문단입니다.', '', '', '', '', '', '표 뒤 문단입니다.']);
      expect(s.fake.textOf(s.b)).toEqual(['나둘째 문서']);
      expect(s.views()).toHaveLength(1);
    });
  }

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

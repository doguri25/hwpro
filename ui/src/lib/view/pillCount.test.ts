// 저장 알약의 "글 바뀐 곳"(`history_count`): 밖에서 바뀐 파일과, 늦게 온 앞 탭의 답.
import { describe, expect, test, vi } from 'vitest';
import { tabApps, type TestApp } from './tabFixture';

vi.setConfig({ testTimeout: 20_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pill = () => document.querySelector('.pill.current button.state')?.textContent?.trim();
const wait = async (s: TestApp) => {
  await s.flush(700);
  await s.flush(10);
};

describe('저장 알약의 수', () => {
  test('밖에서 바뀐 것을 알게 되면 원본 그대로라고 하지 않는다', async () => {
    // 받은 원본을 보관해 둔 문서여야 카드가 견준다.
    const s = await setup(undefined, async (fake, second) => fake.setOriginalKept(second, true));
    s.fake.setHistoryCount({ same: true, count: 0 });
    s.go('나.hwp');
    await wait(s);
    expect(pill()).toBe('원본 그대로');
    const asked = s.fake.calls.filter((c) => c.name === 'history_count').pop()!.args as { docId: string };
    s.fake.outside.set(asked.docId, 'changed');
    const list = await s.fake.historyList(asked.docId);
    const original = { version: 0, atMs: 0, size: 1, sources: [], original: true, readable: true, current: true };
    s.fake.historyList = async () => ({ ...list, entries: [original] });
    window.dispatchEvent(new Event('focus'));
    await wait(s);
    expect(pill()).toBe('저장됨');
    // 그 알약을 눌러 여는 카드도 같은 말을 한다.
    document.querySelector<HTMLButtonElement>('.pill.current button.state')!.click();
    await wait(s);
    const card = document.querySelector('[id^="save-card-"]')!.textContent!;
    expect(card).not.toContain('원본 그대로');
    expect(card).toContain('밖에서 바뀌었습니다');
  });

  test('늦게 온 앞 탭의 답이 지금 탭의 수를 지우지 않는다', async () => {
    const s = await setup();
    let late = () => {};
    const { historyCount } = s.fake;
    let held = true;
    s.fake.setHistoryCount({ same: false, count: 3 });
    s.fake.historyCount = async (id) => {
      const r = await historyCount.call(s.fake, id);
      if (id === s.a && held) {
        held = false;
        await new Promise<void>((done) => (late = done));
      }
      return r;
    };
    s.go('나.hwp');
    s.go('가.hwp');
    await wait(s);
    s.go('나.hwp');
    await wait(s);
    expect(pill()).toBe('저장됨 · 글 바뀐 곳 3');
    late();
    await s.flush(20);
    expect(pill()).toBe('저장됨 · 글 바뀐 곳 3');
  });
});

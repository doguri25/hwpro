// 견주기: 같은 차례의 글쇠·누르기·복사·붙이기·조합을 "그대로 둠"과 "아무 때나 다른 탭에 다녀옴"으로 돌리면 문서와 화면이 같다.
// 다녀오는 쪽(가끔 거기서 글을 복사해 와 붙인다)을 먼저 돌려 실제로 한 차례를 적고, 그 차례를 탭을 바꾸지 않고 다시 돌린다. 차례는
// 씨앗을 정한 난수로 만든다.
import { expect, test, vi } from 'vitest';
import { clip, commit, commitLeft, key, tabApps, type } from './tabFixture';
import { CELLS, dice, draw, finish, play, SEEDS, START, STEPS, waits, type Op } from './tabPlay';

vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
const { os, setup } = tabApps();

for (const seed of SEEDS) {
  test(`씨앗 ${seed}: 다녀와도 그대로 둔 것과 같다`, async () => {
    const d = dice(seed);
    const [edit, ask] = d.pick([[0, 0], [12, 2], [40, 5]]);
    const slow = { edit, ask };
    waits.copied = waits.cut = false;
    const did: Op[] = [];
    let trips = 0;
    let kept = 0;

    const s = await setup(slow);
    s.pressCell(1, 0);
    let composing = '';
    let mine = '';
    for (let i = 0; i < STEPS; i++) {
      const op = draw(d, composing);
      await play(s, op, os);
      did.push(op);
      if (op.do === 'compose') composing = op.text;
      else if (op.do === 'commit') composing = '';
      if (!d.chance(0.4)) continue;
      // 다녀온다. 조합 중이면 떠날 때 확정된다.
      trips++;
      const was = s.view();
      const left = s.ta();
      s.go('나.hwp');
      if (composing !== '') {
        commitLeft(left, composing);
        did.push({ do: 'commit', text: composing });
      }
      composing = '';
      if (d.chance(0.5)) {
        s.pressBody(0);
        type(s.ta(), 'x');
        mine += 'x';
      }
      const bring = d.chance(0.3);
      if (bring) {
        s.pressBody(0);
        key(s.ta(), 'End', { shiftKey: true });
        const { store } = clip(s.ta(), 'copy');
        if (store['text/plain'] !== undefined) os().board = store['text/plain'];
      }
      const ms = d.pick([0, 0, 5, 25, 120]);
      if (ms > 0) await s.flush(ms);
      did.push({ do: 'wait', ms });
      s.go('가.hwp');
      if (s.view() === was) kept++;
      else {
        // 하던 일이 없어 내려갔다: 커서가 문서 처음에서 시작한다. 자리를 다시 누른다.
        const [r, c] = d.pick(CELLS);
        s.pressCell(r, c);
        did.push({ do: 'cell', r, c });
      }
      if (bring) {
        clip(s.ta(), 'paste', { 'text/plain': os().board });
        did.push({ do: 'bring', text: `${mine}둘째 문서` });
        waits.copied = true;
      }
    }
    if (composing !== '') {
      commit(s.ta(), composing);
      did.push({ do: 'commit', text: composing });
    }
    const away = await finish(s, os, () => (slow.edit = slow.ask = 0));
    expect(s.fake.textOf(s.b)[0]).toBe(`${mine}둘째 문서`);
    expect(s.views()).toHaveLength(1);
    await s.close();
    document.body.innerHTML = '';

    os().board = '';
    waits.copied = waits.cut = false;
    const slow2 = { edit, ask };
    const t = await setup(slow2);
    t.pressCell(1, 0);
    for (const op of did) await play(t, op, os);
    const stay = await finish(t, os, () => (slow2.edit = slow2.ask = 0));
    expect(away, `${trips}번 다녀옴(살려 둔 보기 ${kept}번)\n${did.map((o) => JSON.stringify(o)).join('\n')}`).toEqual(stay);
    expect(away.first).toEqual(START);
  }, 60_000);
}

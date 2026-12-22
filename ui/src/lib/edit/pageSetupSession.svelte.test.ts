import { afterEach, describe, expect, test, vi } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { EditCmd } from '../protocol';
import { EditorSession } from './editor.svelte';
import { toHu, valsOf, withMargin } from './pageSetup';
import { PageSetupSession } from './pageSetupSession.svelte';
import { PAGE_SETUP_TEXT } from './pageSetupText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
});

function make(paras = ['가나다', '라마바']) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  const said: string[] = [];
  const refused: string[] = [];
  const editor = new EditorSession(fake, id, (_r, pages) => s.revised(pages));
  const s: PageSetupSession = new PageSetupSession(fake, id, editor, (m) => said.push(m), (e: BackendError) => refused.push(e.code));
  cleanup.push(() => editor.dispose());
  const asks = () => fake.calls.filter((c) => c.name === 'doc_page_setup').length;
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  /** 보낸 것이 모두 끝날 때까지. */
  const settled = async () => {
    for (let i = 0; i < 40 && (s.chosen || !editor.quiet); i++) await new Promise((r) => setTimeout(r, 5));
    expect(s.chosen).toBeNull();
  };
  return { fake, id, editor, s, said, refused, asks, sent, settled };
}
const turn = (s: PageSetupSession, on: boolean) => ({ ...s.vals(s.panel!), landscape: on });

describe('용지와 여백의 값', () => {
  test('쪽마다 수정 번호에 한 번만 묻는다', async () => {
    const { s, asks, editor } = make();
    expect(s.at(0)).toBeNull();
    await Promise.all([s.want([0]), s.want([0])]);
    await s.want([0]);
    expect(asks()).toBe(1);
    expect(s.at(0)).toMatchObject({ section: 0, landscape: false });
    // 글을 치면 낡은 값이 된다. 다시 묻는 것은 필요할 때다(타자마다 묻지 않는다).
    editor.dispatch({ kind: 'type', text: 'a' });
    await editor.idle();
    expect([s.at(0), asks()]).toEqual([null, 1]);
    await s.want([0]);
    expect(s.at(0)?.revision).toBe(editor.revision);
  });

  test('고른 값이 바로 보이고, 답이 오면 문서의 값이 된다', async () => {
    const { s, sent, settled, editor, said } = make();
    await s.open(0);
    s.choose(s.panel!, turn(s, true));
    expect(s.vals(s.panel!).landscape).toBe(true);
    expect(s.panel!.landscape).toBe(false);
    await settled();
    expect(s.panel).toMatchObject({ landscape: true, revision: editor.revision });
    expect(sent()).toEqual([[expect.objectContaining({ kind: 'SetPage', section: 0, landscape: true })]]);
    // 같은 값은 보내지 않는다.
    s.choose(s.panel!, turn(s, true));
    expect(sent()).toHaveLength(1);
    expect(said).toEqual([]);
  });

  test('답이 1초를 넘기면 바꾸는 중이라고 말하고, 답이 오면 거둔다', async () => {
    const { s, said, editor, settled } = make();
    await s.open(0);
    const real = editor.tryBatch.bind(editor);
    let go = () => {};
    editor.tryBatch = async (cmds) => {
      await new Promise<void>((r) => (go = r));
      return real(cmds);
    };
    const wait = async (landscape: boolean) => {
      vi.useFakeTimers();
      const page = s.at(0)!;
      s.choose(page, { ...s.vals(page), landscape });
      vi.advanceTimersByTime(900);
      expect(s.slow).toBe(false);
      vi.advanceTimersByTime(200);
      expect(s.slow).toBe(true);
      vi.useRealTimers();
      go();
      await settled();
      expect(s.slow).toBe(false);
    };
    await wait(true);
    // 판이 열려 있으면 판이 말한다.
    expect(said).toEqual([]);
    await s.want([0]);
    await s.open(null);
    await wait(false);
    expect(said).toEqual([PAGE_SETUP_TEXT.slow]);
  });

  test('기다리는 동안 겹쳐 고른 것은 마지막 것만 보낸다', async () => {
    const { s, sent, settled } = make();
    await s.open(0);
    const left = (mm: number) => s.choose(s.panel!, withMargin(s.vals(s.panel!), 'left', toHu(mm)));
    left(20);
    left(21);
    left(22);
    left(23);
    expect(s.vals(s.panel!).margins.left).toBe(toHu(23));
    await settled();
    expect(sent().map(([c]) => (c.kind === 'SetPage' ? c.margins.left : 0))).toEqual([toHu(20), toHu(23)]);
    expect(s.panel!.margins.left).toBe(toHu(23));
  });

  test('거절되면 바꾸기 전 모습으로 돌아가고 까닭을 한 번 알린다', async () => {
    const { fake, s, settled, said, refused, editor } = make();
    await s.open(0);
    const before = valsOf(s.panel!);
    for (const [code, text] of [
      ['PART_LOCKED', PAGE_SETUP_TEXT.locked],
      ['NOT_EDITABLE', PAGE_SETUP_TEXT.refused],
      ['SIDE_EFFECT_LOCKED', PAGE_SETUP_TEXT.refused],
    ] as const) {
      fake.rejectNextEdit(code);
      s.choose(s.panel!, turn(s, true));
      await settled();
      expect(s.vals(s.panel!)).toEqual(before);
      expect(said.splice(0)).toEqual([text]);
      expect(refused.splice(0)).toEqual([code]);
      expect(editor.error).toBeNull();
    }
    // 거절 뒤에도 바꿀 수 있다.
    s.choose(s.panel!, turn(s, true));
    await settled();
    expect(s.panel!.landscape).toBe(true);
  });

  test('앞선 것이 거절돼도 그 뒤에 고른 것이 있으면 그것만 말한다', async () => {
    const { fake, s, settled, said } = make();
    await s.open(0);
    fake.rejectNextEdit('PART_LOCKED');
    s.choose(s.panel!, turn(s, true));
    s.choose(s.panel!, withMargin(valsOf(s.panel!), 'top', toHu(10)));
    await settled();
    expect(said).toEqual([]);
    expect(s.panel).toMatchObject({ landscape: false, margins: { top: toHu(10) } });
  });

  test('끌어서 넓은 표가 새로 생기면 한 번 알린다. 판에서 고른 것은 판이 말한다', async () => {
    const { fake, id, s, settled, said } = make();
    fake.configurePage(id, (p) => ({ wide: p.margins.left > toHu(40) ? 3 : 1 }));
    await s.want([0]);
    const drag = async (mm: number) => {
      const p = s.at(0)!;
      s.choose(p, withMargin(valsOf(p), 'left', toHu(mm)), p.wide);
      await settled();
    };
    await drag(35);
    expect(said).toEqual([]);
    await drag(50);
    expect(said).toEqual([PAGE_SETUP_TEXT.wide(3)]);
    await drag(55); // 그대로 셋이면 다시 말하지 않는다
    expect(said).toHaveLength(1);
    await drag(20);
    await s.open(0);
    s.choose(s.panel!, withMargin(valsOf(s.panel!), 'left', toHu(50)));
    await settled();
    expect(s.panel!.wide).toBe(3);
    expect(said).toHaveLength(1);
  });

  test('잠긴 구역은 보내지 않는다', async () => {
    const { fake, id, s, sent } = make();
    fake.configurePage(id, { locked: true });
    await s.open(0);
    s.choose(s.panel!, turn(s, true));
    expect([s.chosen, sent()]).toEqual([null, []]);
  });

  test('쪽 수가 줄어도 판은 같은 구역에 머문다', async () => {
    const { fake, id, s, editor } = make(Array.from({ length: 120 }, (_, i) => `문단 ${i}`));
    // 쪽 0·1은 첫 구역, 그 뒤는 둘째 구역이라고 하는 문서.
    const real = fake.docPageSetup.bind(fake);
    let border = 2;
    fake.docPageSetup = async (d, p) => ({ ...(await real(d, p)), section: p < border ? 0 : 1, sections: 2 });
    const pages = (await fake.docPages(id)).pages.length;
    expect(pages).toBeGreaterThan(2);
    await s.open(1);
    expect(s.panel).toMatchObject({ section: 0 });
    border = 1; // 첫 구역이 한 쪽으로 줄었다
    const change = async () => {
      editor.dispatch({ kind: 'type', text: 'a' });
      await editor.idle();
      await new Promise((r) => setTimeout(r, 20));
    };
    await change();
    expect(s.panel).toMatchObject({ section: 0, revision: editor.revision });
    await s.open(null);
    expect(s.panel).toBeNull();
    await change();
    expect(s.panel).toBeNull();
  });

  test('먼저 물은 답이 늦게 와도 나중에 연 쪽을 덮지 않는다', async () => {
    const { fake, s } = make(Array.from({ length: 120 }, (_, i) => `문단 ${i}`));
    const real = fake.docPageSetup.bind(fake);
    fake.docPageSetup = async (d, p) => {
      if (p === 0) await new Promise((r) => setTimeout(r, 30));
      return { ...(await real(d, p)), section: p, sections: 3 };
    };
    const first = s.open(0);
    expect(await s.open(1)).toBe(true);
    expect(await first).toBe(false);
    expect(s.panel!.section).toBe(1);
  });
});

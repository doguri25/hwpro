import { describe, expect, it } from 'vitest';
// @ts-expect-error 화면 코드는 node 형을 싣지 않는다(시험에서만 쓴다).
import v8 from 'node:v8';
// @ts-expect-error
import vm from 'node:vm';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import { insertLate } from './lateInsert';

describe('insertLate', () => {
  it('넣고 난 뒤에는 붙인 파일을 붙들지 않는다(세션과 그만두기 신호가 살아 있어도)', async () => {
    v8.setFlagsFromString('--expose_gc');
    const gc = vm.runInNewContext('gc') as () => void;
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가나다']);
    const ed = new EditorSession(fake, docId, () => {});
    const quit = new AbortController();
    const host = { say: () => {}, shown: () => true, select: () => {} };
    const refs: WeakRef<File>[] = [];
    for (let i = 0; i < 5; i++) {
      // 따로 선 함수에서 만들어 시험의 변수가 파일을 붙들지 않게 한다.
      await (() => {
        const file = new File([new Uint8Array([1, 2, 3, i])], `${i}.png`, { type: 'image/png' });
        refs.push(new WeakRef(file));
        return insertLate(host, ed, fake, docId, [file], async (here) => here, quit.signal);
      })();
    }
    for (let i = 0; i < 3; i++) {
      await new Promise((r) => setTimeout(r, 0));
      gc();
    }
    expect(refs.filter((r) => r.deref()).length).toBe(0);
    expect(ed.left).toBe(false);
  });
});

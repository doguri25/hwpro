// 그림 넣기를 편집 줄의 보통 차례 하나로 묶는다: 바꾸기·올리기부터 마지막 그림까지 줄이 비지 않아, 뒤에 친 글은
// 그림 뒤에 들어간다.
import type { EditorSession } from '../edit/editor.svelte';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import type { PictureEditor } from './insert';

/** `work`는 차례를 붙든 채 돈다. `editor`로 보낸 묶음은 뒤에 온 글쇠보다 앞선다. */
export function pictureTurn(
  ed: Pick<EditorSession, 'inTurn' | 'applyBatch'>,
  work: (editor: PictureEditor, here: TextPos | null) => Promise<void>,
): Promise<void> {
  return new Promise((finished) => {
    let wake = () => {};
    let ask: { cmds: EditCmd[]; done: (r: EditResult | null) => void } | null = null;
    const turn = (start: (here: TextPos | null) => void): void => {
      let acted = false;
      void ed
        .inTurn(
          (here) => {
            const woken = new Promise<void>((r) => (wake = r));
            start(here);
            return woken;
          },
          () => {
            acted = true;
            const a = ask;
            ask = null;
            if (!a) return finished();
            const sent = ed.applyBatch(a.cmds);
            turn(() => void sent.then(a.done));
          },
        )
        .then(() => {
          if (acted) return;
          // 줄이 버려졌다(문서가 닫혔다).
          ask?.done(null);
          finished();
        });
    };
    const editor: PictureEditor = {
      applyBatch: (cmds) =>
        new Promise((done) => {
          ask = { cmds, done };
          wake();
        }),
    };
    turn((here) => void work(editor, here).finally(() => wake()));
  });
}

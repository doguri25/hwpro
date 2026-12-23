// 줄의 제 차례를 붙든 채 묻고 고치기를 거듭하는 일(칸 붙여넣기, 표 명령). 뒤에 온 글쇠와 글은 모두 끝난 뒤에 돈다.
import type { BackendError } from '../backend';
import type { EditCmd, EditResult } from '../protocol';
import type { EditorSession } from './editor.svelte';

export type Sent = { result: EditResult | null; error: BackendError | null };
export type Send = (cmds: EditCmd[]) => Promise<Sent>;

/**
 * 줄에 서서 제 차례에 `work`를 한다. `send`는 묶음을 보내고 그 답을 준다. 일이 돌려준 함수는 맨 끝에 불리고, 거기서 넣은 의도도
 * 뒤에 온 것보다 앞선다(일 안에서 줄에 넣고 기다리면 안 된다: 이 일이 끝나야 돈다). 그 함수까지 불렸거나 세션이 내려가면 풀린다.
 */
export function holdTurn(ed: EditorSession, work: (send: Send) => Promise<(() => void) | void>): Promise<void> {
  return new Promise((finish) => {
    let wake = () => {};
    let ask: { cmds: EditCmd[]; done: (s: Sent) => void } | null = null;
    let end: (() => void) | void;
    const turn = (start: () => void): void => {
      let more = false;
      void ed
        .inTurn(
          () => {
            const woken = new Promise<void>((r) => (wake = r));
            start();
            return woken;
          },
          () => {
            const a = ask;
            ask = null;
            if (!a) return end?.();
            more = true;
            const sent = ed.tryBatch(a.cmds);
            turn(() => void sent.then(a.done));
          },
        )
        .then(() => {
          if (more) return;
          // 세션이 내려가 묶음을 보내지 못했다.
          ask?.done({ result: null, error: null });
          finish();
        });
    };
    const send: Send = (cmds) =>
      new Promise((done) => {
        ask = { cmds, done };
        wake();
      });
    turn(
      () =>
        void work(send)
          .then((f) => void (end = f))
          .finally(() => wake()),
    );
  });
}

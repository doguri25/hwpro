// 줄의 제 차례를 붙든 채 묻고 고치기를 거듭하는 일(칸 붙여넣기, 표 명령). 뒤에 온 글쇠와 글은 모두 끝난 뒤에 돈다.
import type { BackendError } from '../backend';
import type { EditCmd, EditResult } from '../protocol';
import type { EditorSession } from './editor.svelte';
import type { Keep } from './intentQueue';

export type Sent = { result: EditResult | null; error: BackendError | null };
/** `keep`은 `EditorSession.applyBatch`의 것이다. */
export type Send = (cmds: EditCmd[], keep?: Keep) => Promise<Sent>;

/**
 * 줄에 서서 제 차례에 `work`를 한다. `send`는 묶음을 보내고 그 답을 준다. 일이 돌려준 함수는 맨 끝에 불리고, 거기서 넣은 의도도
 * 뒤에 온 것보다 앞선다(일 안에서 줄에 넣고 기다리면 안 된다: 이 일이 끝나야 돈다). 그 함수까지 불렸거나 일이 버려지면 풀린다.
 *
 * 묶음을 하나라도 보냈으면 세션이 내려가도 끝까지 간다: 걸음 사이에 그만두면 문서에 반쪽(빈 표)이 남는다. 보내기 전에 내려가면
 * 버리고, `through`면 그때도 끝까지 간다. `moves`면 커서를 옮기는 일이다(`EditorSession.inTurn`). 내려간 뒤의 일은 화면과 알림을 건드리지 말고(`EditorSession.left`) 핵심부의 답만 기다려야
 * 한다(닫기와 끝내기가 기다린다). 버려진 뒤의 `send`는 둘 다 null이다.
 */
export function holdTurn(ed: EditorSession, work: (send: Send) => Promise<(() => void) | void>, { through = false, moves = false } = {}): Promise<void> {
  return new Promise((finish) => {
    const NOTHING: Sent = { result: null, error: null };
    let wake = () => {};
    let ask: Parameters<Send> | null = null;
    /** 답을 기다리는 `send`. */
    let answer: ((s: Sent) => void) | null = null;
    let over = false;
    let end: (() => void) | void;
    const turn = (start: () => void, through: boolean): void => {
      let more = false;
      void ed
        .inTurn(
          () => {
            const woken = new Promise<void>((r) => (wake = r));
            start();
            return woken;
          },
          () => {
            const asked = ask;
            ask = null;
            if (!asked) return end?.();
            more = true;
            const sent = ed.tryBatch(...asked);
            turn(() => void sent.then((s) => answer?.(s)), true);
          },
          { through, moves },
        )
        .then(() => {
          if (more) return;
          over = true;
          answer?.(NOTHING);
          finish();
        });
    };
    const send: Send = (...what) =>
      over
        ? Promise.resolve(NOTHING)
        : new Promise((done) => {
            answer = done;
            ask = what;
            wake();
          });
    turn(
      () =>
        void work(send)
          .then((f) => void (end = f))
          .finally(() => wake()),
      through,
    );
  });
}

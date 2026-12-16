// 의도 줄: 문서마다 요청은 하나만 난다. 그동안 온 의도는 여기서 기다리며 합쳐진다.
// 의도는 보낼 때(take 뒤) 최신 커서·선택으로 명령이 된다.
import type { BackendError } from '../backend';
import type { CharProps, EditCmd, EditResult, Motion, TextPos } from '../protocol';
import { pendingCmd, samePending } from '../format/pending';

export type Intent =
  /** `pending`: 선택 없이 켠 글자 모양(다음 글 모양, T15). 있으면 넣은 글만 덮는 `FormatChars`를 함께 보낸다. */
  | { kind: 'type'; text: string; pending?: CharProps } | { kind: 'compose'; text: string }
  | { kind: 'enter' } | { kind: 'backspace' } | { kind: 'delete' }
  /** `later`가 있으면 보낼 때 그 글(null이면 text)을 붙인다(아직 클립보드에 쓰는 중인 앞선 복사의 글). */
  | { kind: 'paste'; text: string; later?: Promise<string | null> } | { kind: 'cut' } | { kind: 'eraseSelection' }
  | { kind: 'undo' } | { kind: 'redo' }
  | { kind: 'move'; motion: Motion; extend: boolean }
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean }
  | { kind: 'extendTo'; page: number; x: number; y: number }
  /** 문서를 고치지 않는 물음: 앞선 의도가 모두 끝난 때의 선택 글(복사용)을 `done`으로 돌려준다. */
  | { kind: 'probe'; done: (text: string | null) => void }
  /** 명령 묶음(모두 바꾸기): 줄 순서대로 한 요청으로 보낸다. 선택은 지우지 않는다. 거절이면 `done(null, 오류)`, 줄이 버려지면 `done(null, null)`. */
  | { kind: 'batch'; cmds: EditCmd[]; done: (r: EditResult | null, e: BackendError | null) => void };

export class IntentQueue {
  private items: Intent[] = [];
  private flying: Intent | null = null;

  push(i: Intent): void {
    const last = this.items.at(-1);
    // compose는 마지막 것만, compose 뒤의 type은 그 compose를 버린다(편집이 조합 칸을 비운다), 끌기는 마지막 자리만.
    if (last && last.kind === 'compose' && (i.kind === 'compose' || i.kind === 'type')) this.items.pop();
    else if (last && last.kind === 'extendTo' && i.kind === 'extendTo') this.items.pop();
    this.items.push(i);
  }

  /** 날고 있는 것이 있으면 null. 꺼낼 때 앞쪽 연속 type을 하나로 합친다(다음 글 모양이 같은 것끼리만). */
  take(): Intent | null {
    if (this.flying || this.items.length === 0) return null;
    let i = this.items.shift()!;
    if (i.kind === 'type') {
      let text = i.text;
      const pending = i.pending;
      for (let n = this.items[0]; n?.kind === 'type' && samePending(n.pending, pending); n = this.items[0]) {
        text += n.text;
        this.items.shift();
      }
      i = pending ? { kind: 'type', text, pending } : { kind: 'type', text };
    }
    this.flying = i;
    return i;
  }

  /** 줄에 남은 의도를 모두 버린다(날고 있는 것은 그대로). 기다리던 물음·묶음은 null로 답한다. */
  clear(): void {
    const dropped = this.items;
    this.items = [];
    for (const i of dropped) {
      if (i.kind === 'probe') i.done(null);
      else if (i.kind === 'batch') i.done(null, null);
    }
  }

  /** 날던 요청이 끝났다. */
  done(): void {
    this.flying = null;
  }

  get busy(): boolean {
    return this.flying !== null;
  }

  /** 줄에 있는 type과 날고 있는 type의 글(미리 보이기용). */
  pendingText(): string {
    let s = this.flying?.kind === 'type' ? this.flying.text : '';
    for (const i of this.items) if (i.kind === 'type') s += i.text;
    return s;
  }

  get size(): number {
    return this.items.length;
  }
}

/**
 * 친 글(`type`·조합 확정)의 명령: 선택 지우기, 넣기, 그리고 다음 글 모양이 있으면 넣은 글만 덮는 글자 모양.
 * 한 요청(묶음 하나, 되돌리기 한 번)으로 보낸다. 모양이 "끔"뿐이어도 보낸다(앞 글자에서 물려받은 모양을 끈다).
 */
export function typeCmds(erase: EditCmd[], at: TextPos, text: string, pending: CharProps | null | undefined): EditCmd[] {
  const cmds: EditCmd[] = [...erase, { kind: 'InsertText', at, text }];
  if (pending && text !== '') cmds.push(pendingCmd(at, text, pending));
  return cmds;
}

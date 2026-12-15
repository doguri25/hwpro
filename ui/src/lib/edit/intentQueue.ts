// 의도 줄: 문서마다 요청은 하나만 난다. 그동안 온 의도는 여기서 기다리며 합쳐진다.
// 의도는 보낼 때(take 뒤) 최신 커서·선택으로 명령이 된다.
import type { Motion } from '../protocol';

export type Intent =
  | { kind: 'type'; text: string } | { kind: 'compose'; text: string }
  | { kind: 'enter' } | { kind: 'backspace' } | { kind: 'delete' }
  | { kind: 'paste'; text: string } | { kind: 'cut' } | { kind: 'eraseSelection' }
  | { kind: 'undo' } | { kind: 'redo' }
  | { kind: 'move'; motion: Motion; extend: boolean }
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean }
  | { kind: 'extendTo'; page: number; x: number; y: number };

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

  /** 날고 있는 것이 있으면 null. 꺼낼 때 앞쪽 연속 type을 하나로 합친다. */
  take(): Intent | null {
    if (this.flying || this.items.length === 0) return null;
    let i = this.items.shift()!;
    if (i.kind === 'type') {
      let text = i.text;
      while (this.items[0]?.kind === 'type') text += (this.items.shift() as { text: string }).text;
      i = { kind: 'type', text };
    }
    this.flying = i;
    return i;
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

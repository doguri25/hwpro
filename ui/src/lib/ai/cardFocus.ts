// 제안 카드가 글쇠를 듣는 규칙. 카드(AiCard), 그 층(FeatureLayer), 앱은 여기 있는 것만 따른다.
//   가. 실제 초점은 글을 치던 칸(막대의 입력칸이나 종이의 편집면)에 그대로 둔다. 카드는 '듣는 중' 표시만 켠다. 단추가 초점을 가지면
//       웹뷰가 입력기를 끄므로, 이어 친 한글의 첫 글쇠가 자모로 들어가 버린다. 단추가 초점을 받는 것은 사용자가 Tab으로 간 때뿐이다.
//   나. 듣는 동안 그 칸의 글쇠는 먼저 카드에 묻고, 카드에 적힌 것(`cardKey`)만 카드가 받는다. 글이 들어오면(글자, 조합, Space, 붙여
//       넣기) 듣기를 끄고 그 칸이 여느 때처럼 받는다. 종이에 들어가면 문서가 바뀌었으니 제안을 거두고 알린다(AiSession).
//       반영의 답을 기다리는 동안에도 같다: 다시 친 Enter 따위는 카드가 받아서 버리고, 글을 친 뒤의 것은 문서로 간다.
//   다. 카드가 스스로 듣기 시작하는 것은 답이 왔거나 앞에 열린 것이 닫혀서 뜰 때뿐이다(`mayListen`). 치던 글이 있거나, 스스로
//       찾아간 단추에 있거나, 사용자가 다른 곳을 눌러서 뜬 것이면 듣지 않는다. 다른 곳을 누르면 듣기를 끈다.
//   라. 제안이 앞의 것 때문에 기다리는 동안에도 물러난 카드(검사, 메모 따위)는 다시 뜨지 않는다(`stage`).

import { repeats } from '../heldKey';

/** 카드에 적힌 글쇠가 하는 일. `drop`은 누르고 있는 글쇠의 되풀이라 버린다. */
export type CardKey = 'accept' | 'close' | 'next' | 'back' | 'toggle' | 'drop';

/** 카드에 적힌 글쇠면 할 일, 아니면 null. 입력기가 쥔 글쇠와 꾸밈 붙은 글쇠(줄 바꾸기, 쪽 나누기 따위)는 글 칸의 것이다. */
export function cardKey(e: KeyboardEvent): CardKey | null {
  if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return null;
  // 맥의 delete 글쇠는 Backspace로 온다.
  const k = ({ Enter: 'accept', Escape: 'close', ArrowRight: 'next', ArrowLeft: 'back', Delete: 'toggle', Backspace: 'toggle' } as const)[e.key];
  return k === undefined ? null : repeats(e) ? 'drop' : k;
}

/** 듣지 않고 떠 있기만 한 카드도 종이에서 부르는 글쇠: 카드에 적힌 것 가운데 커서만 옮기는 → ← 말고. */
export function callsCard(e: KeyboardEvent): boolean {
  return cardKey(e) !== null && !e.key.startsWith('Arrow');
}

/** 초점이 갈 곳을 잃었다. */
export function nowhere(el: Element | null = document.activeElement): boolean {
  return !el || el === document.body;
}

/**
 * 제안이 온 문서에서 무엇이 보이는가. `ahead`: 앞에 열린 것(설정, 저장 카드, 부채, 닫기 물음 따위)이 있다. `working`: 물러날 카드에서
 * 일하고 있다. `up`이면 제안 카드가 뜨고, `aside`면 그 자리를 쓰는 다른 카드가 물러난다.
 */
export function stage(here: boolean, ahead: boolean, working: boolean): { up: boolean; aside: boolean } {
  return { up: here && !ahead && !working, aside: here && !working };
}

/** 카드가 뜬 까닭. `came`: 답이 왔거나 그 문서로 돌아왔다. `freed`: 앞에 열린 것이 닫혔다. `left`: 사용자가 다른 곳을 눌러 앞의 것이 닫혔거나, 하던 카드를 막 떠났다. */
export type Cause = 'left' | 'freed' | 'came';

/**
 * 막 뜬 카드가 스스로 듣기 시작해도 되는가. 앞의 것이 닫히며 돌려놓은 초점은 사용자가 고른 곳이 아니므로 어디든 괜찮다. `atText`:
 * 초점이 막대나 종이에 있다. `composing`: 종이에서 조합하는 글.
 */
export function mayListen(cause: Cause, atText: boolean, composing: string): boolean {
  if (cause === 'left' || typing(composing)) return false;
  return cause === 'freed' || atText || nowhere();
}

/** 글을 치고 있다(칸에 적어 둔 글이 있거나 종이에서 조합하는 중). */
export function typing(composing: string): boolean {
  const el = document.activeElement;
  const field = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
  return (field && el.value !== '') || composing !== '';
}

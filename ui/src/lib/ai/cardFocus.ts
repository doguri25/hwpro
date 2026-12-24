// 제안 카드의 초점과 글쇠 규칙. 카드(AiCard), 그 층(FeatureLayer), 앱은 여기 있는 것만 따른다. 카드가 초점을 가져간 뒤에도 사용자는
// 치던 글을 이어 칠 수 있다: 그 글이 사라지거나 읽지 않은 제안을 받으면 안 된다.
//   가. 카드에 초점이 있어도 글은 사라지지 않는다. 글자는 글을 치던 곳(막대나 종이)으로 초점을 돌려 거기에 들어간다(`cardKey`의 text).
//       종이에 들어가면 문서가 바뀌었으니 제안을 거두고 알린다(AiSession).
//   나. 반영은 꾸밈 없는 Enter와 단추 누르기뿐이다. Space는 글자다. Tab으로 스스로 찾아간 단추에서만 Space가 그 단추를 누른다: 글쇠와
//       화면 읽기로 쓰는 사람에게는 그것이 단추의 약속이고, 카드가 데려온 초점은 Tab으로 온 것이 아니라서 치던 글과 헷갈리지 않는다.
//   다. 카드가 스스로 초점을 가져가는 것은 답이 왔거나 앞에 열린 것이 닫혀서 뜰 때뿐이다(`mayTake`). 사용자가 방금 다른 곳을 누르거나
//       그리로 옮겨 가서 뜬 것이면 가져가지 않는다. 치던 글이 있거나 다른 단추에 있어도 그렇다.
//   라. 제안이 앞의 것 때문에 기다리는 동안에도 물러난 카드(검사, 메모 따위)는 다시 뜨지 않는다(`stage`). 제안이 사라져
//       돌아올 때는 초점을 두고 온다: 물러날 때 초점이 없던 카드다(FeatureLayer의 `seat`).
//   마. 카드 안 어디에 초점이 있어도 카드에 적힌 글쇠가 듣는다(`cardKey`).
// `data-rest`는 쉬는 곳이다. 할 일이 없으면 카드가 초점을 가져가도 된다: 종이(편집면과 그 스크롤 상자), 입력 막대, 앞의 것이 닫히면
// 초점이 돌아오는 알약의 단추(문서 이름과 저장 상태).
import { typesText } from '../keys';

/** 카드에 초점이 있을 때의 글쇠 하나가 할 일. `drop`은 버리고, null은 그대로 둔다(단추의 Enter, Tab, 창 글쇠). */
export type CardKey = 'text' | 'accept' | 'close' | 'next' | 'back' | 'toggle' | 'drop' | null;

/** `tabbed`: 사용자가 Tab으로 그 단추에 갔다. */
export function cardKey(e: KeyboardEvent, tabbed: boolean): CardKey {
  const ime = e.isComposing || e.keyCode === 229;
  const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
  const button = e.target instanceof Element && !!e.target.closest('button');
  switch (e.key) {
    case 'Enter':
      // 누르고 있는 Enter, 조합을 끝맺는 Enter, 꾸밈 붙은 Enter(줄 바꾸기나 쪽 나누기를 치려던 것)는 단추도 누르지 않게 버린다.
      return ime || e.repeat || !plain ? 'drop' : button ? null : 'accept';
    case 'Escape':
      return ime ? 'drop' : 'close';
    case 'ArrowRight':
      return plain && !ime ? 'next' : null;
    case 'ArrowLeft':
      return plain && !ime ? 'back' : null;
    // 맥의 delete 글쇠는 Backspace로 온다.
    case 'Delete':
    case 'Backspace':
      return !plain ? null : ime || e.repeat ? 'drop' : 'toggle';
    case ' ':
      return typesText(e, true) ? (tabbed && button ? null : 'text') : null;
    default:
      return typesText(e) ? 'text' : null;
  }
}

/** 카드에도 적혀 있는 글쇠: 카드가 떠 있을 때 종이에서 치면 문서를 고치지 않고 카드로 간다. */
export function forCard(e: KeyboardEvent): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return false;
  return e.key === 'Enter' || e.key === 'Delete' || e.key === 'Backspace' || e.key === 'Escape';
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

/** 누르면 초점을 받는 곳. 종이는 스크롤 상자가 `tabindex`를 가진다. */
const TAKES = 'button, input, textarea, select, a[href], [tabindex]';

/** 초점이 어디서 어떻게 옮겨 다니는지 적어 둔다. 창에 하나 두고 `listen`으로 사건을 듣는다. */
export class FocusTrail {
  /** 마지막으로 글을 칠 수 있던 곳(막대의 입력칸이나 종이의 편집면). */
  private text: HTMLElement | null = null;
  /** 바로 이 일에서 사용자가 초점을 옮겼다. 그 일로 뜨는 카드는 같은 일 안에서 뜬다. 누른 것을 떼거나 다음 글쇠를 치면 지난 일이다. */
  private now = false;
  /** 마지막 입력이 Tab이다. */
  private tab = false;

  listen(): () => void {
    const press = (e: Event) => {
      this.tab = false;
      if (e.target instanceof Element && e.target.closest(TAKES)) this.moved();
    };
    // 브라우저는 입력을 타이머보다 먼저 처리한다: 바쁠 때는 누름과 떼기 사이에 `moved`의 타이머가 돌지 않을 수 있다.
    const up = () => void (this.now = false);
    const key = (e: KeyboardEvent) => {
      this.now = false;
      this.tab = e.key === 'Tab';
    };
    const focus = (e: Event) => {
      const el = e.target;
      if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) if (el.matches('[data-rest]')) this.text = el;
    };
    window.addEventListener('pointerdown', press, true);
    window.addEventListener('pointerup', up, true);
    window.addEventListener('keydown', key, true);
    document.addEventListener('focusin', focus, true);
    return () => {
      window.removeEventListener('pointerdown', press, true);
      window.removeEventListener('pointerup', up, true);
      window.removeEventListener('keydown', key, true);
      document.removeEventListener('focusin', focus, true);
    };
  }

  /** 사용자가 초점을 스스로 옮겼다(다른 곳을 눌렀거나, 일하던 카드를 둔 채 떠났다). */
  moved(): void {
    this.now = true;
    setTimeout(() => (this.now = false));
  }

  get moving(): boolean {
    return this.now;
  }

  get byTab(): boolean {
    return this.tab;
  }

  /** 글을 치던 곳으로 초점을 돌린다: 지금 친 글자가 거기에 들어간다. 그곳이 사라졌거나 다른 문서의 것이면 `paper`로 지금 종이에 준다. */
  toText(paper: () => void): void {
    if (this.text?.isConnected && !this.text.closest('[inert]')) this.text.focus({ preventScroll: true });
    else paper();
  }
}

/** 막 뜬 카드가 초점을 가져가도 되는가(사용자가 방금 옮긴 초점인지는 뜬 때 `moving`으로 본다). `composing`: 종이에서 조합하는 글. */
export function mayTake(composing: string): boolean {
  const el = document.activeElement;
  return !typing(composing) && (nowhere(el) || !!el?.matches('[data-rest]'));
}

/** 글을 치고 있다(칸에 적어 둔 글이 있거나 종이에서 조합하는 중). 초점을 빼앗으면 치던 글이 끊긴다. */
export function typing(composing: string): boolean {
  const el = document.activeElement;
  const field = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
  return (field && el.value !== '') || composing !== '';
}

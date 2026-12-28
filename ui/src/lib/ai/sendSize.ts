// 시험 전용: 자리를 재지 않는 jsdom에서 보낼 글의 카드가 한 화면을 넘는 척한다.

/** 한 화면은 `room`px, 글은 문단마다 20px인 것처럼 잰다. 돌려주는 함수를 부르면 되돌린다. */
export function sized(room: number): () => void {
  const list = (el: Element) => el.classList.contains('body') && !!el.closest('.send');
  const count = () => document.querySelectorAll('.send li').length;
  const size = (name: 'clientHeight' | 'scrollHeight' | 'offsetTop' | 'offsetHeight', px: (el: HTMLElement) => number | null) => {
    const mine = Object.getOwnPropertyDescriptor(HTMLElement.prototype, name);
    const was = mine ?? Object.getOwnPropertyDescriptor(Element.prototype, name)!;
    const get = function (this: HTMLElement) {
      return px(this) ?? (was.get ? was.get.call(this) : was.value);
    };
    Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get });
    return () => {
      if (mine) Object.defineProperty(HTMLElement.prototype, name, mine);
      else delete (HTMLElement.prototype as unknown as Record<string, unknown>)[name];
    };
  };
  const row = (el: Element) => (el.matches('.send li') ? [...el.parentElement!.children].indexOf(el) : null);
  const undo = [
    size('clientHeight', (el) => (list(el) ? room : null)),
    size('scrollHeight', (el) => (list(el) ? count() * 20 : null)),
    size('offsetTop', (el) => (row(el) === null ? null : row(el)! * 20)),
    size('offsetHeight', (el) => (row(el) === null ? null : 20)),
  ];
  return () => undo.forEach((f) => f());
}

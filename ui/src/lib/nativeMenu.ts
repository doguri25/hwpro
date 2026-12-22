// 오른쪽을 누르면 웹뷰가 띄우는 기본 메뉴(뒤로·새로 고침)를 막는다. 이 메뉴는 떠 있는 동안 글쇠를 모두 가져가 글이
// 써지지 않고, "새로 고침"은 화면을 처음부터 다시 연다. 보이는 글 칸(입력 막대·찾기·API 키)에서는 붙여넣기 따위를
// 쓸 수 있게 그대로 둔다. 문서의 숨은 입력칸은 글 칸으로 치지 않는다(메뉴 글쇠가 한/영·한자 글쇠 곁에 있어 잘못 눌리기 쉽다).

const NOT_TEXT = ['button', 'checkbox', 'color', 'file', 'hidden', 'image', 'radio', 'range', 'reset', 'submit'];

/** 이 자리에서는 기본 메뉴를 그대로 띄우는가. */
export function keepsNativeMenu(target: EventTarget | null): boolean {
  if (target instanceof HTMLInputElement) return !target.disabled && !NOT_TEXT.includes(target.type);
  if (target instanceof HTMLTextAreaElement) return !target.disabled && !target.classList.contains('surface');
  return false;
}

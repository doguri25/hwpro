// 서식까지 붙이기(Ctrl+Alt+V)의 알릴 말. 모두 옮겼으면 알리지 않는다.
import { PAINTER_TEXT } from '../format/painter';
import type { LeftOut, RichDropped } from '../protocol';

export const RICH_TEXT = {
  foreign: '글만 붙였습니다. 이 앱에서 복사한 글이 아닙니다.',
  /** 이 앱의 글이지만 모양이 없다: 입력칸의 글, 표의 칸, 너무 긴 글, 마크다운·odt에서 복사한 글. */
  plain: '글만 붙였습니다. 서식은 함께 복사되지 않은 글입니다.',
  /** 모두 보기에는 커서가 없다. */
  grid: '모두 보기에서는 붙일 수 없습니다. 쪽을 눌러 돌아간 뒤 붙이세요.',
  cannot: '글만 붙였습니다. 여기서는 서식을 바꿀 수 없습니다.',
} as const;

const KINDS = [['tables', '표'], ['pictures', '그림'], ['notes', '각주'], ['others', '다른 개체']] as const;

/** 옮기지 않은 것(`dropped`)과 이 문서에 없어 뺀 것(`leftOut`)을 알리는 글. 없으면 빈 글. */
export function richNotice(dropped: RichDropped, leftOut: readonly LeftOut[] = []): string {
  const out = KINDS.flatMap(([k, name]) => (dropped[k] > 0 ? [`${name} ${dropped[k]}개`] : []));
  const last = out.pop();
  return [
    ...(last ? [`${out.length > 0 ? `${out.join(', ')}와 ` : ''}${last}는 빼고 붙였습니다.`] : []),
    ...(dropped.fields > 0 ? [`링크나 누름틀 ${dropped.fields}개는 보이는 글만 붙였습니다.`] : []),
    ...(leftOut.length > 0 ? [`${PAINTER_TEXT.leftOut(leftOut)}.`] : []),
  ].join(' ');
}

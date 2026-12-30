// 그림과 표의 캡션: 막대의 `/캡션`을 읽고, 두 도구의 같은 줄을 만든다. 번호(그림 1)는 핵심부가 매기고 여기서는 그 뒤의 글만 다룬다.
import type { ToolItem } from '../chrome/contextTool';
import type { CaptionInfo, CaptionSet, CaptionSide } from '../protocol';
import { CAPTION_MAX_CHARS } from '../protocol';

export const CAPTION_TEXT = {
  name: '캡션',
  hint: '글·위로·아래로·없음',
  write: '글 적기',
  top: '위에',
  bottom: '아래에',
  none: '없애기',
  back: '돌아가기',
  pick: '캡션을 달 그림을 누르거나 표 안에 커서를 두세요.',
  box: '글상자에는 아직 캡션을 달 수 없습니다.',
  nested: '칸 안의 표에는 캡션을 달 수 없습니다.',
  locked: '원본 서식을 지키려고 여기의 캡션은 고칠 수 없습니다.',
  fixed: '번호와 글 말고 다른 것이 들어 있는 캡션이라 고칠 수 없습니다. 없앨 수는 있습니다.',
  long: `캡션은 ${CAPTION_MAX_CHARS}자까지 적을 수 있습니다.`,
  absent: '없앨 캡션이 없습니다.',
  unchanged: '이미 그런 캡션입니다.',
  put: '캡션을 달았습니다.',
  changed: '캡션을 고쳤습니다.',
  gone: '캡션을 없앴습니다.',
  grid: '모두 보기에서는 캡션을 달 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  noDoc: '그림이나 표가 있는 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;

const SIDES: Record<string, CaptionSide> = { 위로: 'top', 위에: 'top', 아래로: 'bottom', 아래에: 'bottom', 왼쪽으로: 'left', 왼쪽에: 'left', 오른쪽으로: 'right', 오른쪽에: 'right' };

/** `/캡션` 뒤의 글. `위로`·`아래로` 따위는 자리만 옮기고, `없음`은 없앤다(null). 그 밖은 번호 뒤에 놓을 글이고, 비었으면 번호만 남는다. */
export function parseCaption(arg: string): CaptionSet | null | { error: string } {
  const t = arg.replace(/\s+/g, ' ').trim();
  if (t === '없음' || t === CAPTION_TEXT.none) return null;
  if (Object.hasOwn(SIDES, t)) return { side: SIDES[t] };
  return [...t].length > CAPTION_MAX_CHARS ? { error: CAPTION_TEXT.long } : { text: t };
}

/** 지금 캡션에 그렇게 할 수 없는 까닭. 할 수 있으면 null. */
export function noCaption(set: CaptionSet | null, now: CaptionInfo | undefined): string | null {
  if (set === null) return now ? null : CAPTION_TEXT.absent;
  if (!now) return null;
  const same = (set.text === undefined || set.text === now.text) && (set.side === undefined || set.side === now.side);
  return same ? CAPTION_TEXT.unchanged : now.fixed ? CAPTION_TEXT.fixed : null;
}

export const captionSay = (set: CaptionSet | null, now: CaptionInfo | undefined): string => (set === null ? CAPTION_TEXT.gone : now ? CAPTION_TEXT.changed : CAPTION_TEXT.put);

/** 막대에 채울 글: 지금 글을 이어서 고치게 한다. */
export const captionBar = (now: CaptionInfo | undefined): string => `/${CAPTION_TEXT.name} ${now && !now.fixed ? now.text : ''}`;

const PREFIX = 'caption:';

/** 도구의 둘째 줄. */
export function captionTools(now: CaptionInfo | undefined): ToolItem[] {
  const fixed = !!now?.fixed;
  return [
    { id: `${PREFIX}write`, label: CAPTION_TEXT.write, disabled: fixed },
    { id: `${PREFIX}top`, label: CAPTION_TEXT.top, pressed: now?.side === 'top', disabled: fixed },
    { id: `${PREFIX}bottom`, label: CAPTION_TEXT.bottom, pressed: now?.side === 'bottom', disabled: fixed },
    { id: `${PREFIX}none`, label: CAPTION_TEXT.none, disabled: !now, danger: true },
    { id: 'back', label: CAPTION_TEXT.back },
  ];
}

/** 그 줄의 항목이면 할 일: `write`는 막대를 채우고, 나머지는 캡션을 바꾼다. 다른 항목이면 null. */
export function pickCaption(id: string): { write: true } | { caption: CaptionSet | null } | null {
  switch (id) {
    case `${PREFIX}write`: return { write: true };
    case `${PREFIX}top`: return { caption: { side: 'top' } };
    case `${PREFIX}bottom`: return { caption: { side: 'bottom' } };
    case `${PREFIX}none`: return { caption: null };
  }
  return null;
}

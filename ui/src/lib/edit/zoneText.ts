// 머리말·꼬리말을 만들고 고치는 화면(N5 ⑥)과 각주(N6 ①), 미주, 글상자의 글귀, 띠의 단추를 켜고 끄는 표, 그 자리를 표 칸과 가르는 함수.
import type { Caret, CaretZone, EndnoteShut, MarginKind, NoEndnote, NoNote, ZoneInfo } from '../protocol';

/** 커서가 표 칸 안인가. 머리말·꼬리말·각주·미주·글상자 자리에도 `cell`에 걸음이 있어 `cell`만으로는 표 칸과 가를 수 없다. */
export const inTableCell = (c: Caret | null | undefined): boolean => !!c && !c.zone && c.pos.cell.length > 0;

/** 머리말이나 꼬리말인가(각주·미주·글상자나 본문이면 거짓). */
export const isMargin = (z: CaretZone | null | undefined): z is MarginKind => z === 'header' || z === 'footer';

/** 커서가 머리말·꼬리말에 놓인 표의 칸 안인가: 머리말 걸음 뒤에 표 걸음이 하나 더 있다. */
export const inMarginCell = (c: Caret | null | undefined): boolean => isMargin(c?.zone) && c!.pos.cell.length > 1;

export const MARGIN_NAMES: Readonly<Record<MarginKind, string>> = { header: '머리말', footer: '꼬리말' };

/** 띠의 단추. */
export type ZoneToolId = 'oddEven' | 'firstHidden' | 'page' | 'pages' | 'drop';

export const ZONE_TEXT = {
  /** 명령 목록의 안내. */
  commandHint: '지금 보는 쪽의 것 고치기',
  /** 만들 수 없는 쪽이거나, 만들기를 핵심부가 거절했다. */
  none: (w: MarginKind) => `원본 서식을 지키려고 이 쪽에는 ${MARGIN_NAMES[w]}을 만들 수 없습니다.`,
  inTable: (w: MarginKind) => `표 안에 놓인 ${MARGIN_NAMES[w]}은 아직 고칠 수 없습니다.`,
  failed: (w: MarginKind) => `${MARGIN_NAMES[w]}에 들어가지 못했습니다. 다시 한번 해 보세요.`,
  // ---- 띠 ----
  apply: { both: '모든 쪽에 똑같이 바뀝니다', odd: '홀수 쪽에 똑같이 바뀝니다', even: '짝수 쪽에 똑같이 바뀝니다' },
  inherited: '앞 구역과 함께 바뀝니다',
  hidden: '이 쪽에서는 감춰져 있습니다',
  locked: (w: MarginKind) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}은 고칠 수 없습니다`,
  later: (w: MarginKind) => `이 구역에는 ${MARGIN_NAMES[w]}이 여럿이라 아직 맨 앞의 것만 고칠 수 있습니다`,
  draft: '글을 치면 만들어집니다',
  /** 저장해도 그대로인지 해 보는 중(`editor.zoneSlow`). */
  slow: '원본 서식이 그대로인지 확인하는 중입니다. 큰 문서는 시간이 걸립니다.',
  // ---- 띠의 단추 ----
  tools: { oddEven: '홀짝 따로', firstHidden: '첫 쪽 감추기', page: '쪽 번호', pages: '전체 쪽수', drop: '지우기' } satisfies Record<ZoneToolId, string>,
  toolsName: (w: MarginKind) => `${MARGIN_NAMES[w]} 정리`,
  /** 꺼진 단추와, 켜져 있었지만 핵심부가 거절한 단추의 까닭. */
  cannot: {
    oddEven: (w) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}은 홀짝을 나누거나 합칠 수 없습니다.`,
    firstHidden: (w) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}은 첫 쪽에서 감추거나 보일 수 없습니다.`,
    page: (w) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}에는 쪽 번호를 넣을 수 없습니다.`,
    pages: (w) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}에는 전체 쪽수를 넣을 수 없습니다.`,
    drop: (w) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}은 지울 수 없습니다.`,
  } satisfies Record<ZoneToolId, (w: MarginKind) => string> as Record<ZoneToolId, (w: MarginKind) => string>,
  noSplit: (w: MarginKind) => `표나 그림이 든 ${MARGIN_NAMES[w]}은 나눌 수 없습니다.`,
  firstFixed: (w: MarginKind) => `이 구역은 첫 쪽의 ${MARGIN_NAMES[w]}을 감추도록 정해져 있습니다.`,
  notYet: (w: MarginKind) => `${MARGIN_NAMES[w]}에 글을 친 뒤에 할 수 있습니다.`,
  joined: (w: MarginKind) => `지금 고치던 ${MARGIN_NAMES[w]}이 모든 쪽에 쓰이고 다른 쪽 것은 사라졌습니다. Ctrl+Z로 되돌립니다.`,
  dropped: (w: MarginKind, inherited: boolean) => `${MARGIN_NAMES[w]}을 ${inherited ? '앞 구역과 함께 ' : ''}지웠습니다. Ctrl+Z로 되돌립니다.`,
  outside: (w?: MarginKind) => `${w ? MARGIN_NAMES[w] : '머리말이나 꼬리말'}에 들어간 뒤에 할 수 있습니다.`,
  // ---- 입력 막대의 줄 ----
  commands: { oddEven: '홀짝', firstHidden: '첫쪽감추기', pages: '전체쪽수' },
  commandHints: { oddEven: '홀수 쪽과 짝수 쪽을 따로', firstHidden: '구역의 첫 쪽에서 감추기', page: '커서 자리에 지금 쪽 번호', pages: '커서 자리에 전체 쪽수', drop: '여기서 지우고 본문으로' },
  // ---- 그 안에서 아직 안 되는 일 ----
  table: '머리말·꼬리말에서는 아직 표를 넣거나 고칠 수 없습니다. Esc로 본문에 나온 뒤 하세요.',
  tableShape: '머리말·꼬리말에 든 표는 아직 칸에 든 글과 그 글자·문단 모양만 고칠 수 있습니다. 줄과 칸, 배경과 테두리는 바꿀 수 없습니다.',
  picture: '머리말·꼬리말에는 아직 그림을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  textBox: '머리말·꼬리말에는 아직 글상자를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  style: '머리말·꼬리말에는 아직 스타일을 입힐 수 없습니다. 글자와 문단 모양은 바꿀 수 있습니다.',
  pageBreak: '머리말·꼬리말에서는 쪽을 나눌 수 없습니다. Esc로 본문에 나온 뒤 나누세요.',
  pageSetup: '머리말·꼬리말에서는 용지를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  ai: '머리말·꼬리말의 글은 아직 AI로 고칠 수 없습니다.',
  summary: '머리말·꼬리말에는 녹음 글을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  // ---- 막는 문서 ----
  grid: '모두 보기에서는 머리말·꼬리말을 고칠 수 없습니다. 쪽을 눌러 돌아간 뒤 고치세요.',
  noDoc: '머리말·꼬리말을 고칠 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;

/** 넣고 지울 수 있는 것: 각주와 미주. */
export type NoteKind = Extract<CaretZone, 'footnote' | 'endnote'>;

export const NOTE_TEXT = {
  label: '각주',
  /** 읽기 도구에 한 번. */
  entered: '각주. Esc로 본문에 돌아갑니다.',
  // ---- 넣기와 지우기(N6 ②) ----
  commandHint: '커서 자리에 넣고 바로 쓰기',
  dropCommandHint: '이 각주를 지우고 본문으로',
  drop: '지우기',
  dropLabel: '이 각주 지우기',
  dropped: '각주를 지웠습니다. Ctrl+Z로 되돌립니다.',
  outside: '각주에 들어간 뒤에 지울 수 있습니다. 밖에서는 번호 바로 뒤에서 지웁니다.',
  inNote: '각주 안에는 각주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  inMargin: '머리말·꼬리말에는 각주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  cannotMake: {
    place: '여기에는 아직 각주를 넣을 수 없습니다. 본문에 커서를 두고 넣으세요.',
    locked: '원본 서식을 지키려고 이 문단에는 각주를 넣을 수 없습니다.',
    numbers: '각주 번호를 다르게 매긴 문서라 각주를 넣을 수 없습니다.',
  } satisfies Record<NoNote, string>,
  cannotDrop: {
    place: '여기 달린 각주는 아직 지울 수 없습니다.',
    locked: '원본 서식을 지키려고 이 각주는 지울 수 없습니다.',
    numbers: '각주 번호를 다르게 매긴 문서라 각주를 지울 수 없습니다.',
  } satisfies Record<NoNote, string>,
  grid: '모두 보기에서는 각주를 넣거나 지울 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  noDoc: '각주를 넣을 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
  // ---- 그 안에서 아직 안 되는 일 ----
  table: '각주에는 아직 표를 넣을 수 없습니다. Esc로 본문에 나온 뒤 하세요.',
  picture: '각주에는 아직 그림을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  textBox: '각주에는 아직 글상자를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  style: '각주에는 아직 스타일을 입힐 수 없습니다. 글자와 문단 모양은 바꿀 수 있습니다.',
  pageBreak: '각주에서는 쪽을 나눌 수 없습니다. Esc로 본문에 나온 뒤 나누세요.',
  pageSetup: '각주에서는 용지를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  pageNumber: '각주에서는 쪽 번호를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  ai: '각주의 글은 아직 AI로 고칠 수 없습니다.',
  summary: '각주에는 녹음 글을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
} as const;

export const ENDNOTE_TEXT = {
  label: '미주',
  /** 읽기 도구에 한 번. */
  entered: '미주. Esc로 본문에 돌아갑니다.',
  /** 누른 미주의 글을 고칠 수 없는 까닭. */
  shut: {
    place: '표 칸이나 글상자에 달린 미주는 아직 고칠 수 없습니다.',
    layout: '구역이 여럿이거나 단 너비가 서로 다른 문서의 미주는 아직 고칠 수 없습니다.',
    object: '그림이나 표, 수식이 든 미주 문단은 아직 고칠 수 없습니다. 같은 미주의 다른 문단은 고칠 수 있습니다.',
    locked: '원본 서식을 지키려고 이 미주는 고칠 수 없습니다.',
  } satisfies Record<EndnoteShut, string>,
  // ---- 넣기와 지우기 ----
  commandHint: '커서 자리에 넣고 바로 쓰기',
  dropCommandHint: '이 미주를 지우고 본문으로',
  dropped: '미주를 지웠습니다. Ctrl+Z로 되돌립니다.',
  outside: '미주에 들어간 뒤에 지울 수 있습니다. 밖에서는 번호 바로 뒤에서 지웁니다.',
  /** 그 안에서는 미주를 넣을 수 없는 까닭. */
  inside: {
    header: '머리말·꼬리말에는 미주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
    footer: '머리말·꼬리말에는 미주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
    footnote: '각주 안에는 미주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
    endnote: '미주 안에는 미주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
    textBox: '글상자에는 아직 미주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  } satisfies Record<CaretZone, string>,
  cannotMake: {
    place: '여기에는 아직 미주를 넣을 수 없습니다. 표 밖의 본문에 커서를 두고 넣으세요.',
    layout: '구역이 여럿이거나 단 너비가 서로 다른 문서에는 아직 미주를 넣을 수 없습니다.',
    locked: '원본 서식을 지키려고 이 문단에는 미주를 넣을 수 없습니다.',
    numbers: '미주 번호를 다르게 매긴 문서라 미주를 넣을 수 없습니다.',
  } satisfies Record<NoEndnote, string>,
  cannotDrop: {
    place: '여기 달린 미주는 아직 지울 수 없습니다.',
    layout: '구역이 여럿이거나 단 너비가 서로 다른 문서의 미주는 아직 지울 수 없습니다.',
    locked: '원본 서식을 지키려고 이 미주는 지울 수 없습니다.',
    numbers: '미주 번호를 다르게 매긴 문서라 미주를 지울 수 없습니다.',
  } satisfies Record<NoEndnote, string>,
  grid: '모두 보기에서는 미주를 넣거나 지울 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  noDoc: '미주를 넣을 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
  // ---- 그 안에서 아직 안 되는 일 ----
  shape: '미주는 아직 글만 고칠 수 있습니다. 글자와 문단 모양은 바꿀 수 없습니다.',
  note: '미주 안에는 각주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  table: '미주에는 아직 표를 넣을 수 없습니다. Esc로 본문에 나온 뒤 하세요.',
  picture: '미주에는 아직 그림을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  textBox: '미주에는 아직 글상자를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  style: '미주에는 아직 스타일을 입힐 수 없습니다.',
  pageBreak: '미주에서는 쪽을 나눌 수 없습니다. Esc로 본문에 나온 뒤 나누세요.',
  pageSetup: '미주에서는 용지를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  pageNumber: '미주에서는 쪽 번호를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  ai: '미주의 글은 아직 AI로 고칠 수 없습니다.',
  summary: '미주에는 녹음 글을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
} as const;

export const BOX_TEXT = {
  /** 읽기 도구에 한 번. */
  entered: '글상자. Esc로 본문에 돌아갑니다.',
  /** 고친 글이 상자 밖으로 넘쳐 커서가 보이지 않는다. */
  cut: '글상자보다 글이 길어 넘친 줄이 보이지 않습니다. 손잡이를 끌어 늘리면 보이고, 글은 그대로 저장됩니다.',
  // ---- 그 안에서 아직 안 되는 일 ----
  note: '글상자에는 아직 각주를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  tableSeat: '글상자 안의 표는 아직 자리와 크기, 제목 줄, 캡션을 바꿀 수 없습니다. 줄과 칸, 배경과 테두리는 바꿀 수 있습니다.',
  pictureSeat: '글상자 안의 그림은 글자처럼만 놓이고 캡션을 달 수 없습니다. 크기와 자르기, 돌리기는 됩니다.',
  textBox: '글상자 안에는 글상자를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  style: '글상자에는 아직 스타일을 입힐 수 없습니다. 글자와 문단 모양은 바꿀 수 있습니다.',
  pageBreak: '글상자에서는 쪽을 나눌 수 없습니다. Esc로 본문에 나온 뒤 나누세요.',
  pageSetup: '글상자에서는 용지를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  pageNumber: '글상자에서는 쪽 번호를 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  ai: '글상자의 글은 아직 AI로 고칠 수 없습니다.',
  summary: '글상자에는 녹음 글을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
} as const;

/** 머리말·꼬리말이나 각주, 미주, 글상자 안에서 안 되는 일의 까닭. */
export const refusedIn = (z: CaretZone, what: 'textBox' | 'style' | 'pageBreak' | 'pageSetup' | 'ai' | 'summary'): string => (z === 'textBox' ? BOX_TEXT : textOf(z))[what];

const textOf = (z: Exclude<CaretZone, 'textBox'>) => (z === 'footnote' ? NOTE_TEXT : z === 'endnote' ? ENDNOTE_TEXT : ZONE_TEXT);

/** 표나 그림을 넣을 수 없는 까닭(글상자에는 넣을 수 있다). */
export const noObjectsIn = (z: Exclude<CaretZone, 'textBox'>, what: 'table' | 'picture'): string => textOf(z)[what];

/**
 * 띠 한 줄: 무엇에 들어와 있고, 고치면 어디까지 바뀌는가. 아직 없음 > 고칠 수 없음 > 감춤 > 이어받음 > 적용 쪽 가운데 하나만
 * 말한다.
 */
export function zoneBandText(z: Pick<ZoneInfo, 'which' | 'exists' | 'apply' | 'inherited' | 'hidden' | 'locked' | 'later'>): string {
  const what = !z.exists ? ZONE_TEXT.draft
    : z.later ? ZONE_TEXT.later(z.which)
    : z.locked ? ZONE_TEXT.locked(z.which)
    : z.hidden ? ZONE_TEXT.hidden
    : z.inherited ? ZONE_TEXT.inherited
    : ZONE_TEXT.apply[z.apply ?? 'both'];
  return `${MARGIN_NAMES[z.which]} · ${what}`;
}

export interface ZoneTool {
  id: ZoneToolId;
  label: string;
  /** 켜고 끄는 단추만. */
  pressed?: boolean;
  /** 꺼진 까닭. 켜져 있으면 null. */
  why: string | null;
}

/**
 * 띠의 단추와 켜짐. 켜져 있어도 핵심부가 거절할 수 있다(그때는 `ZONE_TEXT.cannot`·`noSplit`로 알린다). 만들기 전(`exists`가
 * 거짓)에는 쪽 번호 둘만 켠다.
 */
export function zoneTools(z: Pick<ZoneInfo, 'which' | 'exists' | 'locked' | 'later' | 'oddEven' | 'firstHidden' | 'canArrange'>): ZoneTool[] {
  const shut = z.later ? `${ZONE_TEXT.later(z.which)}.` : z.locked ? `${ZONE_TEXT.locked(z.which)}.` : null;
  const arrange = (id: ZoneToolId) => (!z.exists ? ZONE_TEXT.notYet(z.which) : z.canArrange ? null : (shut ?? ZONE_TEXT.cannot[id](z.which)));
  const tool = (id: ZoneToolId, why: string | null, pressed?: boolean): ZoneTool => ({
    id, label: ZONE_TEXT.tools[id], why, ...(pressed === undefined ? {} : { pressed }),
  });
  const field = z.exists ? shut : null;
  return [
    tool('oddEven', arrange('oddEven'), z.exists && !!z.oddEven),
    tool('firstHidden', z.exists && z.firstHidden === 'fixed' ? ZONE_TEXT.firstFixed(z.which) : arrange('firstHidden'), z.exists && (z.firstHidden === 'on' || z.firstHidden === 'fixed')),
    tool('page', field),
    tool('pages', field),
    tool('drop', arrange('drop')),
  ];
}

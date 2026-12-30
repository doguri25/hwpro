// 다른 형식으로 저장 카드의 화면 글. 달라지는 것 하나가 한 줄이다.
import { ro } from '../export/exportText';
import type { ConvertNote, ConvertThing, DocFormat } from '../protocol';

/** 바꿔 저장할 수 있는 형식. */
export type ConvertTarget = Exclude<DocFormat, 'hwp3' | 'hml'>;

/** 형식의 이름. */
export const FORMAT_NAMES: Readonly<Record<DocFormat, string>> = { hwp: 'hwp', hwpx: 'hwpx', hwp3: '옛 hwp', hml: 'hml', md: '마크다운', odt: 'odt' };

export const CONVERT_TEXT = {
  commandName: '다른형식',
  commandHint: (to: string) => `${to}${ro(to)} 바꿔 저장`,
  choose: '바꿀 형식',
  title: (to: string) => `${to}${ro(to)} 저장`,
  close: '닫기',
  nameLabel: '파일 이름',
  originalLabel: '이 문서',
  original: (format: string) => `${format} 그대로 둡니다`,
  looking: '바꾸면 달라지는 것을 살펴보는 중입니다…',
  same: '글, 표, 그림, 쪽 나눔이 모두 그대로입니다.',
  changes: '바꾸면 달라지는 것',
  /** 마크다운과 odt처럼 담는 것이 다른 형식. */
  sameWords: '글이 모두 그대로 있고 빠지는 것이 없습니다.',
  howWords: '바꾼 파일을 빛글에서 다시 읽어 글을 견주었습니다. 모양은 여는 프로그램에 따라 다를 수 있습니다.',
  how: '바꾼 파일을 빛글에서 다시 열어 견주었습니다. 한컴 한글에서는 조금 다르게 보일 수 있습니다.',
  save: '저장할 곳 고르기',
  saving: '잠시만 기다려 주세요…',
  again: '그사이 고친 것이 있어 다시 살펴봤습니다. 보고 다시 눌러 주세요.',
  retry: '다시 살펴보기',
  failed: '다른 형식으로 바꾸지 못했습니다. 이 문서는 그대로입니다.',
  inAppOnly: '파일로 저장하는 것은 앱에서만 됩니다.',
  saved: (name: string, watching = true) => `저장했습니다: ${name}.` + (watching ? ' 지금은 원본을 고치고 있습니다.' : ''),
  open: '바꾼 파일 열기',
  noDoc: '문서를 연 뒤에 쓸 수 있습니다.',
  noWay: (from: string, to: string) => `${from} 문서는 ${to}${ro(to)}만 바꿔 저장할 수 있습니다.`,
  already: (format: string) => `이미 ${format} 문서입니다. 따로 저장하려면 /사본을 쓰세요.`,
} as const;

/** 바꿔 저장할 수 있는 형식들. 첫째가 먼저 권하는 것이다. 핵심부 `convert::targets`와 같다. */
export function convertTo(format: DocFormat | null | undefined): readonly ConvertTarget[] {
  if (!format) return [];
  if (format === 'hwp') return ['hwpx', 'md', 'odt'];
  return format === 'hwpx' ? ['hwp', 'md', 'odt'] : ['hwpx'];
}

/** 고칠 수는 없어도 바꿔 저장할 수 있는 옛 형식인가. */
export function isOldFormat(format: DocFormat | null | undefined): boolean {
  return format === 'hwp3' || format === 'hml';
}

/** 한글 형식끼리 바꾸는가. 이때만 쪽마다의 모습까지 견준다. */
export function comparesPages(from: DocFormat, to: ConvertTarget): boolean {
  return from !== 'md' && from !== 'odt' && (to === 'hwp' || to === 'hwpx');
}

/** 사람이 친 형식 이름(`마크다운`, `md`). 모르는 말이면 null. */
export function readTarget(word: string): ConvertTarget | null {
  const w = word.trim().toLowerCase();
  if (w === '마크다운' || w === 'markdown') return 'md';
  return (['hwp', 'hwpx', 'md', 'odt'] as const).find((f) => f === w) ?? null;
}

/** 이름과 토씨(이/가). */
const THINGS: Readonly<Record<ConvertThing, readonly [name: string, subject: '이' | '가']>> = {
  table: ['표', '가'],
  picture: ['그림', '이'],
  box: ['글상자', '가'],
  shape: ['도형', '이'],
  equation: ['수식', '이'],
  chart: ['차트', '가'],
  ole: ['끼워 넣은 개체', '가'],
  form: ['양식 단추', '가'],
  headFoot: ['머리말과 꼬리말', '이'],
  masterPage: ['바탕쪽', '이'],
  note: ['각주와 미주', '가'],
  memo: ['메모', '가'],
  slot: ['누름틀', '이'],
  link: ['링크', '가'],
  bookmark: ['책갈피', '가'],
  field: ['날짜나 상호 참조', '가'],
  number: ['쪽 번호', '가'],
  ruby: ['덧말이나 겹친 글자', '가'],
  other: ['빛글이 모르는 개체', '가'],
  tracked: ['변경 내용 추적 기록', '이'],
  script: ['스크립트', '가'],
  history: ['문서 이력', '이'],
  signature: ['전자 서명', '이'],
  font: ['글꼴과 글자 크기, 색, 밑줄, 정렬', '이'],
  page: ['쪽 크기와 여백, 쪽 나눔', '이'],
  columns: ['다단', '이'],
  listing: ['문단 번호와 글머리표', '가'],
  raised: ['위첨자와 아래첨자', '가'],
  pageMark: ['구역 가운데의 쪽 감추기와 새 쪽 번호', '가'],
};

/** 쪽을 이만큼까지만 적고 나머지는 수로 말한다. */
const PAGES_MAX = 5;

function pagesOf(pages: readonly number[]): string {
  const shown = pages.slice(0, PAGES_MAX).map((p) => p + 1).join(', ');
  return pages.length > PAGES_MAX ? `${shown}쪽을 비롯한 ${pages.length}쪽` : `${shown}쪽`;
}

/** 달라지는 것 한 줄. */
export function convertLine(n: ConvertNote): string {
  switch (n.kind) {
    case 'text':
      return `글이 달라지는 문단이 ${n.count}개 있습니다.`;
    case 'lost':
      return `${THINGS[n.what][0]} ${n.count}개가 빠집니다.`;
    case 'dropped':
      return `${THINGS[n.what].join('')} 빠집니다.`;
    case 'moved':
      return `${THINGS[n.what][0]} ${n.count}개의 자리나 내용이 달라집니다.`;
    case 'looks':
      return `글자나 문단 모양이 달라지는 문단이 ${n.count}개 있습니다.`;
    case 'pages':
      return `${n.from}쪽이던 문서가 ${n.to}쪽이 됩니다.`;
    case 'drawn':
      return `${pagesOf(n.pages)}에서 줄이나 그림의 자리가 달라집니다.`;
    case 'flat':
      if (n.what === 'raised') return `${THINGS.raised[0]} ${n.count}곳은 보통 글자로 남습니다.`;
      return n.what === 'table' || n.what === 'box' ? `${THINGS[n.what][0]} ${n.count}개는 틀 없이 글만 남습니다.` : `${THINGS[n.what][0]} ${n.count}개는 보이는 글로만 남습니다.`;
    case 'unmerged':
      return `합친 칸 ${n.count}개가 나뉘고, 글은 첫 칸에 남습니다.`;
    case 'beside':
      return `그림 ${n.count}개는 문서 옆 폴더에 따로 둡니다. 문서를 옮길 때 함께 옮겨 주세요.`;
    case 'uncut':
      return `자른 그림 ${n.count}개는 잘라 낸 부분까지 그대로 들어갑니다.`;
    case 'outside':
      return `이 문서의 폴더 밖에 있는 그림 ${n.count}개가 새 파일 안에 들어갑니다.`;
  }
}

// 링크와 책갈피 만들기(`/링크`, `/책갈피`)의 화면 글.
import type { AnchorDone } from '../edit/intentQueue';

const num = (n: number) => n.toLocaleString('en-US');
const short = (s: string) => ([...s].length > 40 ? `${[...s].slice(0, 40).join('')}…` : s);

export const ANCHOR_TEXT = {
  link: {
    commandName: '링크',
    commandHint: '고른 글에 주소나 책갈피 걸기',
    /** 주소를 적기 전의 안내 줄. */
    guideName: '링크 주소',
    guideHint: '고른 글에 웹이나 메일 주소 걸기',
    now: (address: string) => `지금은 ${short(address)}`,
    offName: '링크 없음',
    offHint: '글은 두고 링크만 떼기',
    toMark: '책갈피로 가는 링크',
    /** 책갈피가 없는 형식(마크다운)에서 문서 안의 갈 곳은 제목이다. */
    toTitle: '제목으로 가는 링크',
    titleHint: '고른 글에 주소나 제목 걸기',
    titleDone: {
      noMark: '이 문서에 그런 제목이 없습니다.',
      address: '걸 수 없는 주소입니다. 웹 주소(example.com)나 메일 주소를 적으세요. 제목으로 보내려면 제목 앞에 #을 붙입니다.',
      half: '다른 링크에 반만 걸친 글입니다. 통째로 고르거나 그 밖의 글을 고르세요.',
      locked: '원본 서식을 지키려고 이 문단의 링크는 바꿀 수 없습니다.',
    } as Partial<Record<AnchorDone, string>>,
    ask: '걸 주소를 이어 적으세요. 보기: /링크 example.com',
    /** 붙임 파일의 이름을 적었다. */
    file: '파일로 가는 링크는 걸 수 없습니다. 웹 주소나 메일 주소, #책갈피를 적어 주세요.',
    titleFile: '파일로 가는 링크는 걸 수 없습니다. 웹 주소나 메일 주소, #제목을 적어 주세요.',
    noDoc: '링크를 걸 문서를 먼저 여세요.',
  },
  bookmark: {
    commandName: '책갈피',
    commandHint: '자리에 이름 달기 · 달린 책갈피로 가기',
    guideName: '책갈피 이름',
    newHint: '커서 자리에 새로 달기',
    goHint: '그 자리로 가기',
    dropName: '책갈피 지우기',
    dropHint: '글은 두고 책갈피만 지우기',
    ask: '달 이름을 이어 적으세요. 보기: /책갈피 둘째 장',
    askDrop: '지울 책갈피의 이름을 이어 적으세요.',
    none: '지울 책갈피가 없습니다.',
    noDoc: '책갈피를 볼 문서를 먼저 여세요.',
    noFormat: '마크다운에는 책갈피가 없습니다. /링크 뒤에 #과 제목을 적으면 그 제목으로 가는 링크가 됩니다.',
    long: '책갈피의 이름은 100자까지 적을 수 있습니다.',
    nowhere: '그 책갈피의 자리는 보일 수 없습니다.',
    failed: '책갈피를 읽지 못했습니다. 다시 한번 해 보세요.',
    page: (n: number) => `${num(n)}쪽`,
  },
  viewOnly: '이 문서는 보기만 됩니다.',
  /** 답(`AnchorDone`)마다의 알림. `failed`는 편집 세션이 까닭을 알려 말하지 않는다. */
  done: {
    linked: '링크를 걸었습니다. Ctrl+Z로 되돌립니다.',
    moved: '링크의 주소를 바꿨습니다. Ctrl+Z로 되돌립니다.',
    unlinked: '링크를 뗐습니다. 글은 그대로입니다.',
    marked: '책갈피를 달았습니다. /책갈피로 찾아갑니다.',
    unmarked: '책갈피를 지웠습니다. Ctrl+Z로 되돌립니다.',
    pick: '링크를 걸 글을 먼저 고르세요.',
    many: '링크는 한 문단 안에서만 걸 수 있습니다. 한 문단만 고르세요.',
    half: '다른 링크나 누름틀에 반만 걸친 글입니다. 통째로 고르거나 그 밖의 글을 고르세요.',
    noLink: '여기에는 뗄 링크가 없습니다. 링크 안에 커서를 두고 하세요.',
    address: '걸 수 없는 주소입니다. 웹 주소(example.com)나 메일 주소를 적으세요. 책갈피로 보내려면 이름 앞에 #을 붙입니다.',
    noMark: '이 문서에 그런 책갈피가 없습니다. /책갈피로 확인하세요.',
    spot: '책갈피를 달 자리에 먼저 커서를 두세요.',
    taken: '같은 이름의 책갈피가 이미 있습니다.',
    fixed: '이 자리의 책갈피는 아직 지울 수 없습니다.',
    place: '여기에는 아직 링크나 책갈피를 달 수 없습니다. 미주가 아닌 글에서 하세요.',
    locked: '원본 서식을 지키려고 이 문단의 링크와 책갈피는 바꿀 수 없습니다.',
    grid: '모두 보기에서는 할 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
    failed: '',
  } satisfies Record<AnchorDone, string>,
} as const;

/** 인자를 이어 적는 막대의 글. */
export const LINK_BAR = `/${ANCHOR_TEXT.link.commandName} `;
export const BOOKMARK_BAR = `/${ANCHOR_TEXT.bookmark.commandName} `;
export const DROP_BOOKMARK_BAR = `/${ANCHOR_TEXT.bookmark.dropName} `;

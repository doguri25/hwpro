// 메모 보기와 달기(`/메모`)의 화면 글.
const num = (n: number) => n.toLocaleString('en-US');

export const MEMO_TEXT = {
  commandName: '메모',
  commandHint: '받은 문서에 달린 메모 보기',
  /** 메모를 달 수 있는 문서의 명령 줄. */
  addHint: '글을 골라 메모 달기 · 달린 메모 보기',
  /** 달기의 답(`MemoAdd`)마다의 알림. `failed`는 편집 세션이 까닭을 알려 말하지 않는다. */
  added: {
    added: '메모를 달았습니다. Ctrl+Z로 되돌립니다.',
    pick: '메모를 달 글을 먼저 고르세요.',
    many: '메모는 한 문단 안에서만 달 수 있습니다. 한 문단만 고르세요.',
    taken: '이미 메모가 달린 글입니다. /메모로 확인하세요.',
    place: '여기에는 아직 메모를 달 수 없습니다. 본문이나 표 칸의 글을 고르세요.',
    locked: '원본 서식을 지키려고 이 문단에는 메모를 달 수 없습니다.',
    format: '이 형식에는 아직 메모를 달 수 없습니다. 달린 메모는 /메모로 봅니다.',
    long: '메모는 4,000자까지 적을 수 있습니다.',
    changed: '고른 글이 바뀌었습니다. 맞으면 Enter를 한 번 더 누르세요.',
    grid: '모두 보기에서는 메모를 달 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
    failed: '',
  },
  kept: '적던 메모는 남아 있습니다. 글을 고르고 /메모를 치면 이어 적습니다.',
  addTitle: '메모 달기',
  field: '메모 글',
  addHelp: 'Enter 달기 · Shift+Enter 줄 바꿈 · Esc 닫기',
  author: '메모에 적을 이름',
  authorHelp: '비워 두면 이름 없이 답니다. 적은 이름은 문서에 남아 받는 사람에게 보입니다.',
  /** 메모가 든 문서를 열었을 때 한 번. */
  opened: (n: number) => `메모 ${num(n)}개가 있습니다. /메모로 봅니다.`,
  none: '이 문서에는 메모가 없습니다.',
  noDoc: '메모를 볼 문서를 먼저 여세요.',
  title: (n: number) => `메모 ${num(n)}개`,
  /** 메모에 적힌 글이 없다. */
  empty: '(적힌 글 없음)',
  page: (n: number) => `${num(n)}쪽`,
  /** 묶은 개체 안처럼 커서가 갈 수 없는 자리. */
  nowhere: '자리를 보일 수 없음',
  capped: (n: number) => `앞의 ${num(n)}개만 보입니다.`,
  help: '↑↓ 옮기기 · Enter 그 자리로 · Esc 닫기',
  failed: '메모를 읽지 못했습니다. 다시 한번 해 보세요.',
} as const;

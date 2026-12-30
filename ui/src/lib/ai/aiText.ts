// 말로 고치기(첫 바퀴 D3)의 화면 글. 사용자 말로: 무엇이 잘못됐고 어떻게 하면 되는지.
import { eulReul, iGa } from '../chrome/openText';
import { AI_CHANGES_MAX, AI_PROMPT_MAX_CHARS, type AiMiss, type AiPart, type AiReady, type ErrorCode } from '../protocol';

export const AI_TEXT = {
  /** 처리 중 한 줄 알림. */
  asking: 'AI가 고칠 곳을 찾고 있습니다…',
  /** 앞의 부탁이 답을 기다리는데 또 적었다(보내지 않는다). */
  busy: 'AI의 답을 기다리고 있습니다. 답이 온 뒤에 다시 보내 주세요.',
  /** 받은 제안을 두고 또 적었다(보내지 않는다). */
  pending: '받은 AI 제안이 있습니다. 먼저 반영하거나 닫아 주세요.',
  /** 다른 문서를 보는 동안 제안이 왔다. */
  away: 'AI 제안이 왔습니다. 이 문서로 돌아오면 볼 수 있습니다.',
  /** 앞에 설정이나 기록 같은 것이 열려 있는 동안 제안이 왔다. */
  behind: 'AI 제안이 왔습니다. 앞에 열린 것을 닫으면 볼 수 있습니다.',
  /** 부탁 글이 한도를 넘었다(보내지 않는다). */
  promptLong: `부탁하는 글이 너무 깁니다. ${AI_PROMPT_MAX_CHARS.toLocaleString('ko-KR')}자 안으로 줄여 다시 보내 주세요.`,
  /** 요청 중 Esc. */
  cancelled: '그만두었습니다',
  /** 요청 중(또는 카드를 띄운 뒤) 문서가 바뀌었다. */
  stale: '문서가 바뀌어 제안을 버렸습니다',
  /** 답을 기다리는 동안 그 문서를 고쳤다: 답이 와도 쓸 수 없어 부탁을 거둔다. */
  staleAsk: '문서가 바뀌어 AI에 한 부탁을 거두었습니다. 다시 부탁해 주세요.',
  /** Enter를 누른 뒤 보내기 전에 고른 곳이 바뀌었다. */
  movedAsk: '고른 곳이 바뀌어 보내지 않았습니다. 다시 부탁해 주세요.',
  /** 바꿀 곳이 없는 답. */
  nothing: 'AI가 바꿀 곳을 찾지 못했습니다. 요청을 조금 바꿔 다시 적어 주세요.',
  /** 반영한 뒤. `n`곳을 넣었고 카드에는 `total`곳이 있었다. */
  applied: (n: number, total: number) =>
    n < total
      ? `AI 제안 ${total}곳 가운데 ${n}곳을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.`
      : n === 1
        ? 'AI 제안을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.'
        : `AI 제안 ${n}곳을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.`,
  /** 핵심부가 받지 않았다. 카드를 그대로 둔다. */
  rejected: '반영하지 못했습니다. 문서는 그대로이고 제안은 남아 있습니다.',
  /** 모두 뺐다. */
  empty: '반영할 곳이 없습니다.',
  /** 제안 카드. */
  cardLabel: (at: number, total: number) => (total === 1 ? 'AI 제안' : `AI 제안 ${at + 1} / ${total}`),
  /** `total`곳 가운데 `left`곳을 넣는다. */
  cardTitle: (left: number, total: number) => (left === 0 ? AI_TEXT.empty : total === 1 ? '이렇게 고칠까요?' : `${left}곳을 이렇게 고칠까요?`),
  before: '고치기 전',
  after: '고친 뒤',
  accept: '반영',
  /** 아직 보지 않은 곳이 있을 때의 Enter. */
  next: '다음',
  /** 글쇠 안내(여러 곳일 때만). Enter와 Esc는 단추에 적혀 있다. `skipped`: 지금 곳을 뺐다. */
  keys: (skipped: boolean) => `← → 다른 곳 · Delete ${skipped ? '다시 넣기' : '빼기'}`,
  skipped: '이 곳은 뺐습니다.',
  dropped: (n: number) => `문서에 넣을 수 없는 제안 ${n}곳은 버렸습니다.`,
  /** 한 번에 보일 수를 넘어 살펴보지 않은 제안이 있다. 카드와, 카드가 사라진 뒤의 알림에 적는다. */
  more: (n: number) => `한 번에 ${AI_CHANGES_MAX}곳까지만 보입니다. 아직 ${n}곳이 더 있으니, 반영한 뒤 남은 곳을 골라 다시 부탁해 주세요.`,
  moreLeft: (n: number) => `아직 보지 않은 제안이 ${n}곳 있습니다. 남은 곳을 골라 다시 부탁해 주세요.`,
  /** 빈칸만 넣는 곳의 딱지. */
  space: '빈칸',
  // ---- 맞춤법과 문장 검토 (`/맞춤법`) ----
  reviewHint: 'AI로 맞춤법과 어색한 문장 찾기. 고른 글이 있으면 그 글만',
  reviewOnHint: (n: number) => `앞서 보던 데서 이어 보기. ${count(n)}문단 남음`,
  reviewNoDoc: '먼저 문서를 여세요.',
  reviewNoRest: '이어서 볼 곳이 없습니다. 처음부터 보려면 /맞춤법',
  reviewing: 'AI가 맞춤법과 문장을 살피고 있습니다…',
  reviewNothing: 'AI가 고칠 곳을 찾지 못했습니다.',
  /** 문서가 길어 나눠 본다. 보내는 내용 카드와, 카드를 다 본 뒤의 알림에 적는다. */
  reviewPart: (n: number) => `문서가 길어 앞부분만 보냅니다. 남은 ${count(n)}문단은 이 검토를 마친 뒤 이어서 봅니다.`,
  reviewLeft: (n: number) => `남은 ${count(n)}문단도 보려면 /맞춤법 이어서`,
  /** 문서 전체를 볼 때 보지 않는 곳. */
  reviewAside: '머리말, 각주, 글상자의 글과 숫자뿐인 칸은 보내지 않습니다.',
  reviewLabel: (at: number, total: number) => (total === 1 ? '맞춤법·문장 검토' : `맞춤법·문장 검토 ${at + 1} / ${total}`),
  reviewTake: '받아들이기',
  /** 다 봤다: 받아들인 것을 넣는다. */
  reviewDone: (n: number) => `${n}곳 반영`,
  reviewSkip: '넘기기',
  reviewBack: '다시 받기',
  /** 아직 보지 않은 곳을 남기고 여태 받아들인 것만 넣는다. */
  reviewHere: '여기까지 반영',
  reviewSkipped: '이 곳은 넘겼습니다.',
  reviewEmpty: '받아들인 곳이 없습니다. 닫으려면 Esc',
  reviewKeys: '← → 다른 곳',
  reviewed: (n: number, total: number) => `${total}곳 가운데 ${n}곳을 고쳤습니다. Ctrl+Z로 되돌릴 수 있습니다.`,
  // ---- 문서마다 AI 끄기 (`/ai 끄기`) ----
  lookHint: '이 문서에서 AI를 쓸 수 있는지 보기',
  offHint: '이 문서의 글과 녹음을 AI로 보내지 않기',
  onHint: '이 문서에서 다시 AI 쓰기',
  offDone: '이 문서에서 AI를 껐습니다. 글도, 이 문서의 녹음 목록에 있는 녹음도 AI로 보내지 않습니다. 켜려면 /ai 켜기',
  onDone: '이 문서에서 다시 AI를 쓸 수 있습니다.',
  isOn: '이 문서에서는 AI를 쓸 수 있습니다. 끄려면 /ai 끄기',
  offUsage: '/ai 끄기나 /ai 켜기로 적어 주세요.',
  offNoDoc: '먼저 문서를 여세요.',
  offClearAsk: '끈 기록을 비우면 전에 AI를 끈 문서도 모두 풀립니다. 비우려면 Enter를 한 번 더 누르세요.',
  offCleared: '끈 기록을 비웠습니다. 모든 문서에서 AI를 쓸 수 있으니, 보내면 안 되는 문서는 다시 꺼 주세요.',
  offClearFailed: '끈 기록을 비우지 못했습니다. 디스크 공간과 권한을 확인하고 다시 해 주세요.',
  offFailed: (off: boolean) => `AI를 ${off ? '끄지' : '켜지'} 못했습니다. 디스크 공간과 권한을 확인하고 다시 해 주세요.`,
  /** 저장은 됐는데 새 파일의 번호를 끈 기록에 적지 못했다. */
  offLost: 'AI 끔을 적지 못했습니다. 앱을 다시 켜면 풀릴 수 있습니다. 디스크 공간과 권한을 확인해 주세요.',
  // ---- 보낼 글 보기 ----
  /**
   * 막대의 딱지. 커서가 있는 문단 하나면 그렇게 적는다. `bare`(아래 둘도 같다): 앞뒤 글을 빼고 보낸다. 가린 수와 글자 수는 앞뒤 글까지 센
   * 것이라 적지 않는다.
   */
  chip: (r: AiReady, bare = false) =>
    (r.kind === 'caret' && r.parts.length === 1 ? '커서 문단 보냄' : `${paras(r, bare)} 보냄`) + (r.masked && !bare ? ` · 가림 ${count(r.masked)}곳` : ''),
  chipLabel: (chip: string) => `${chip}. 누르면 보내는 내용을 보입니다(Shift+Enter)`,
  /** 막대 위에 저절로 뜨는 띠. `heard`는 화면 읽기로 한 번 알린다. */
  stripTitle: '보낼 글',
  heard: (r: AiReady, bare = false) =>
    [`보낼 글 ${paras(r, bare)}`, bare ? '앞뒤 글은 빼고 보냅니다' : '', r.locked ? AI_TEXT.sendLocked(r.locked) : ''].filter(Boolean).join('. '),
  /** 띠의 Enter가 보내지 않고 카드로 펴는 때. */
  sendOpen: '모두 보기',
  /** 띠에 다 들지 않은, 통째로 고른 글: 앱이 덧붙인 앞뒤 문단은 보이지 않았으니 빼고 보낸다. */
  sendBare: '앞뒤 글 빼고 보내기',
  /** 눈에 보이지 않는 글자가 있던 자리에 적는다. */
  hidden: (n: number) => `숨은 글자 ${count(n)}개`,
  /** 보내는 내용 카드. */
  sendTitle: 'Claude로 보내는 내용',
  sendSize: (r: AiReady, bare = false) =>
    bare ? paras(r, bare) : [paras(r), `${count(r.chars)}자`, r.masked ? `가림 ${count(r.masked)}곳` : ''].filter(Boolean).join(' · '),
  sendFirst: '고르지 않고 보내는 것은 처음이라 먼저 보여 드립니다. 다음부터는 막대 위에 뜨는 글을 보고 Enter 한 번으로 보냅니다.',
  sendMany: '양이 많아 보내기 전에 보여 드립니다.',
  /** 문단의 일부만 골랐다: 고르지 않은 나머지도 나간다. */
  sendPartly: '고른 글이 든 문단은 통째로 보냅니다. 고치는 것은 고른 글뿐입니다.',
  sendLocked: (n: number) => `잠긴 ${count(n)}문단은 빠졌습니다.`,
  /** 문서 전체를 보낼 때: 살피지 않은 글과, 종이만 보아서는 있는 줄 모르는 글의 수. */
  sendLetter: (outside: number, faint: number) =>
    [
      outside ? `본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등) ${count(outside)}문단은 살피지 않았고 보내지 않습니다.` : '',
      faint ? `종이에서 잘 보이지 않는 글이 ${count(faint)}문단에 있습니다.` : '',
    ].filter(Boolean).join(' '),
  /** 숨은 글자는 종이에서 고를 때도 있는 줄 모른다. */
  sendVeiled: (n: number) => (n ? `숨은 글자가 ${count(n)}개 있습니다.` : ''),
  /** 흰 종이의 흰 글이나 깨알 같은 글이 든 문단에 붙이는 딱지. */
  faint: '종이에서 잘 보이지 않는 글',
  sendAsk: '부탁하는 말',
  sendChosen: '고른 글',
  /** 고칠 문단이 아닌데 함께 보내는 것. */
  sendRole: { target: '', around: '앞뒤 글', label: '이름표' },
  sendNote: '이 글만 Claude로 보냅니다. 가리지 못한 개인정보가 있을 수 있습니다.',
  sendOk: '보내기',
  /** 아직 다 보이지 않았다: 보내는 대신 아래로 넘긴다. */
  sendDown: '아래 더 보기',
  sendRest: (n: number) => `아래로 ${count(n)}문단 더`,
  /** 막대를 끌어 건너뛰었다. */
  sendUp: '건너뛴 곳 보기',
  sendSkipped: '위에 보지 않은 글이 있습니다',
  sendBack: '돌아가기',
} as const;

/** 글이 든 문단. 빈 문단은 적지도 세지도 않는다. */
export const filled = (p: AiPart): boolean => p.text.trim() !== '';
const paras = (r: AiReady, bare = false): string =>
  `${bare ? '고른 ' : ''}${count(r.parts.filter((p) => filled(p) && (!bare || p.role === 'target')).length)}문단`;

function count(n: number): string {
  return n.toLocaleString('ko-KR');
}

/** 고칠 곳을 추리지 못했다(아무것도 보내지 않았다). */
export function missText({ why, word, count: n = 0 }: AiMiss): string {
  const w = `'${word ?? ''}'`;
  const pick = '고칠 곳을 선택하고 다시 적어 주세요.';
  switch (why) {
    case 'none':
      return `${w}${eulReul(w)} 문서에서 찾지 못했습니다. ${pick}`;
    case 'zoneOnly':
      return `${w}${iGa(w)} 머리말, 각주, 글상자에만 있습니다. 그곳은 AI로 고칠 수 없습니다.`;
    case 'many':
      return `${w}${iGa(w)} ${count(n)}곳 있습니다. 고칠 곳을 고르거나, 모두 고치려면 '모두'를 넣어 다시 적어 주세요.`;
    case 'tooMany':
      return `${count(n)}문단은 한 번에 보내기에 너무 많습니다. ${pick}`;
    case 'locked':
      return word === undefined
        ? '커서가 있는 문단은 원본 서식을 지키려고 잠겨 있어 고칠 수 없습니다. 다른 곳을 선택해 주세요.'
        : `${w}${iGa(w)} 있는 곳은 원본 서식을 지키려고 잠겨 있어 고칠 수 없습니다.`;
    case 'masked':
      return '가린 개인정보의 일부만 AI로 고칠 수는 없습니다. 그 값을 모두 고르거나 직접 고쳐 주세요.';
    case 'blank':
      return `${word === undefined ? '고른' : w} 칸이 비어 있습니다. 빈 칸에는 직접 적어 주세요.`;
    case 'noTarget':
      return `어디를 고칠지 알 수 없습니다. ${pick}`;
  }
}

/** 검토할 글이 없다(아무것도 보내지 않았다). */
export function reviewMissText({ why }: AiMiss): string {
  switch (why) {
    case 'locked':
      return '원본 서식을 지키려고 잠긴 글뿐이라 고칠 수 있는 곳이 없습니다.';
    case 'masked':
      return '고른 글이 가린 개인정보의 일부뿐이라 볼 것이 없습니다.';
    default:
      return '맞춤법을 볼 글이 없습니다.';
  }
}

/** AI 오류 코드의 한 줄. 여기 없는 코드는 핵심부 문구를 그대로 쓴다. */
export const AI_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  AI_NO_KEY: '/설정에서 API 키를 넣으면 AI가 도와줍니다.',
  AI_KEY_INVALID: 'API 키가 맞지 않거나 쓸 권한이 없습니다. /설정에서 키를 다시 넣거나 Claude 콘솔에서 키의 권한을 확인해 주세요.',
  AI_OFFLINE: 'AI에 연결하지 못했습니다. 인터넷 연결을 확인하거나 잠시 뒤 다시 적어 주세요. 문서는 그대로입니다.',
  AI_LIMIT: 'AI 사용 한도에 닿았습니다. 잠시 뒤 다시 적어 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요. 문서는 그대로입니다.',
  AI_TIMEOUT: 'AI 답이 너무 늦어 그만두었습니다. 고른 곳이나 부탁한 분량을 줄여 다시 적거나 잠시 뒤 다시 적어 주세요. 문서는 그대로입니다.',
  AI_TOO_LONG: '한 번에 부탁할 수 있는 양을 넘었습니다. 고칠 곳을 나눠 골라 다시 적어 주세요. 문서는 그대로입니다.',
  // 스스로 정한 사용 한도와 여러 작업 공간에 걸친 키도 이 코드로 온다(기술문서 "AI 계층").
  AI_REFUSED:
    'AI가 이 요청을 처리하지 못했습니다. 요청을 바꿔 다시 적어 주세요. 계속되면 Claude 콘솔에서 사용 한도와 키 설정을 확인해 주세요. 문서는 그대로입니다.',
  AI_NOT_FOUND: 'AI 제안을 문서에 넣을 수 없어 버렸습니다. 고칠 곳을 다시 선택하고 적어 주세요.',
  // 보내기 전에 핵심부가 거른 것: 고른 글이 모두 잠겼다.
  PART_LOCKED: '고른 곳은 원본 서식을 지키려고 잠겨 있어 고칠 수 없습니다. 다른 곳을 선택해 주세요.',
  AI_OFF: '이 문서에서는 AI를 껐습니다. 켜려면 /ai 켜기',
  AI_OFF_FULL: 'AI를 끈 기록이 가득 차서 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기',
  AI_OFF_UNREAD: 'AI를 끈 기록을 읽을 수 없어 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기',
  AI_STALE: AI_TEXT.stale,
  AI_CANCELLED: AI_TEXT.cancelled,
};

/** 오류를 알림 글로. */
export function aiErrorText(code: ErrorCode, message: string): string {
  return AI_ERROR_TEXT[code] ?? message;
}

// 녹음 요약(첫 바퀴 E3)의 화면 글과, 문서에 넣을 글 만들기.
import type { RecSummary, SummaryTodo } from '../backend';
import type { BlockKind, ErrorCode } from '../protocol';
import { AI_ERROR_TEXT } from '../ai/aiText';
import type { ParaLine } from './insertLines';

export const SUMMARY_TEXT = {
  cardLabel: '녹음 요약',
  summarize: '요약하기',
  /** 처음 보내기 전에 한 번(녹음 패널의 단추 옆, 또는 `/요약`의 첫 카드). */
  notice: '받아 적은 글만 AI로 보냅니다. 소리는 보내지 않고, 전화번호·주민등록번호 같은 것은 가립니다. 놓치는 것이 있을 수 있습니다.',
  busy: '요약하는 중…',
  cancel: '그만두기',
  cancelled: '요약을 그만두었습니다.',
  /** 카드와 문서에 넣는 글이 함께 쓰는 갈래 이름. */
  summary: '요약',
  decisions: '결정 사항',
  todos: '할 일',
  owner: '담당',
  due: '기한',
  ungrounded: '근거를 찾지 못함',
  stale: '글이 바뀌었습니다. 다시 요약할 수 있습니다.',
  skipped: (n: number) => `근거를 찾지 못한 항목 ${n}개는 넣지 않습니다.`,
  jump: (clock: string) => `받아 적은 글의 ${clock}로 가기`,
  moreSources: (n: number) => `외 ${n}곳`,
  insert: '문서에 넣기',
  again: '다시 요약',
  copy: '복사',
  close: '닫기',
  escKey: 'Esc',
  inserted: '요약을 문서에 넣었습니다. Ctrl+Z로 되돌릴 수 있습니다.',
  noCaret: '넣을 자리를 먼저 눌러 주세요.',
  copied: '요약을 복사했습니다.',
  copyFailed: '요약을 복사하지 못했습니다.',
  /** `/요약`: 이 문서에 녹음이 하나도 없다. */
  noRecording: '이 문서에서 녹음한 것이 없습니다. /녹음으로 시작해 보세요.',
  /** `/요약`: 녹음은 있는데 받아 적은 글이 없다. */
  noTranscript: '받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요.',
  stopFirst: '녹음을 멈춘 뒤에 요약할 수 있습니다.',
  /** 멈췄지만 받아 적기가 아직 끝나지 않았다. */
  finishing: '받아 적기를 마무리하고 있습니다. 잠시 뒤에 다시 눌러 주세요.',
  failed: '요약하지 못했습니다. 다시 해 주세요.',
} as const;

const ALL_OFF = '녹음한 문서에서 /ai 켜기를 치거나 /ai 끈 기록 비우기로 모두 풀 수 있습니다. 녹음은 그대로입니다.';

/** 요약 오류의 한 줄. 키 안내는 말로 고치기와 같은 글을 쓴다. 여기 없는 코드는 핵심부 문구 그대로. */
const SUMMARY_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  AI_NO_KEY: AI_ERROR_TEXT.AI_NO_KEY,
  AI_KEY_INVALID: AI_ERROR_TEXT.AI_KEY_INVALID,
  AI_OFFLINE: 'AI에 연결하지 못했습니다. 인터넷 연결을 확인하거나 잠시 뒤 다시 요약해 주세요. 녹음은 그대로입니다.',
  AI_LIMIT: 'AI 사용 한도에 닿았습니다. 잠시 뒤 다시 요약해 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요. 녹음은 그대로입니다.',
  AI_TIMEOUT: 'AI 답이 너무 늦어 그만두었습니다. 잠시 뒤 다시 요약해 주세요. 녹음은 그대로입니다.',
  AI_REFUSED:
    'AI가 이 녹음을 요약하지 못했습니다. 잠시 뒤 다시 요약해 주세요. 계속되면 Claude 콘솔에서 사용 한도와 키 설정을 확인해 주세요. 녹음은 그대로입니다.',
  AI_CANCELLED: SUMMARY_TEXT.cancelled,
  NO_TRANSCRIPT: SUMMARY_TEXT.noTranscript,
  REC_BUSY: SUMMARY_TEXT.stopFirst,
  AI_TOO_LONG: '받아 적은 글이 너무 길어 한 번에 요약할 수 없습니다.',
  // 녹음은 다른 문서를 보면서도 열 수 있다. 닫은 사이 바깥에서 바뀐 문서의 녹음과 문서 번호가 없는 녹음은 어느 문서의 것인지 모른다.
  AI_OFF:
    'AI를 끈 문서의 녹음이거나 어느 문서의 것인지 알 수 없어 요약하지 않습니다. 그 문서가 있으면 /ai 켜기를 치고 다시 요약해 주세요. 녹음은 그대로입니다.',
  AI_OFF_FULL: `AI를 끈 기록이 가득 차서 모든 요약을 막았습니다. ${ALL_OFF}`,
  AI_OFF_UNREAD: `AI를 끈 기록을 읽을 수 없어 모든 요약을 막았습니다. ${ALL_OFF}`,
};

export function summaryErrorText(code: ErrorCode, message: string): string {
  return SUMMARY_ERROR_TEXT[code] ?? message;
}

/** 할 일의 담당·기한 글(`담당: 총무, 기한: 금요일`). 둘 다 없으면 빈 글. */
export function todoMeta(t: SummaryTodo): string {
  return [t.owner ? `${SUMMARY_TEXT.owner}: ${t.owner}` : '', t.due ? `${SUMMARY_TEXT.due}: ${t.due}` : ''].filter(Boolean).join(', ');
}

/** 근거를 찾지 못한 항목 수(문서에 넣지 않는다). */
export function ungroundedCount(r: RecSummary): number {
  return [...r.decisions, ...r.todos].filter((x) => !x.grounded).length;
}

/** 문서에 넣을 조각과 그 종류. 근거 없는 항목은 빼고, 남은 항목이 없는 갈래는 제목째 뺀다. */
function summaryParts(r: RecSummary): ParaLine[] {
  const of = (block: BlockKind) => (text: string): ParaLine => ({ text, block });
  const [head, body, item] = [of({ kind: 'heading', value: 2 }), of({ kind: 'body' }), of({ kind: 'bullet' })];
  const out: ParaLine[] = [head(SUMMARY_TEXT.summary), body(r.summary)];
  const decisions = r.decisions.filter((d) => d.grounded);
  if (decisions.length > 0) out.push(head(SUMMARY_TEXT.decisions), ...decisions.map((d) => item(d.text)));
  const todos = r.todos.filter((t) => t.grounded);
  if (todos.length > 0) {
    out.push(head(SUMMARY_TEXT.todos));
    for (const t of todos) {
      const meta = todoMeta(t);
      out.push(item(meta ? `${t.text} (${meta})` : t.text));
    }
  }
  return out;
}

/** 마크다운에 넣을 문단들(제목·목록). 항목은 한 문단이고, 요약 글은 줄마다 문단 하나다(빈 줄은 뺀다). */
export function summaryParaLines(r: RecSummary): ParaLine[] {
  return summaryParts(r).flatMap(({ text, block }): ParaLine[] =>
    block.kind === 'bullet'
      ? [{ text: text.replace(/\s*[\r\n]+\s*/g, ' '), block }]
      : text.split(/\r\n|\r|\n/).filter((l) => l.trim() !== '').map((l) => ({ text: l, block })),
  );
}

/** 마크다운이 아닌 문서에 넣을(그리고 복사할) 글: 제목은 글만, 항목은 `- `를 붙인다. */
export function summaryInsertText(r: RecSummary): string {
  return summaryParts(r)
    .map((l) => (l.block.kind === 'bullet' ? `- ${l.text}` : l.text))
    .join('\n');
}

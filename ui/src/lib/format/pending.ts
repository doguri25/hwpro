// 다음 글 모양(계획 "화면 모형" — 다음 글 모양, T15): 선택 없이 낸 글자 명령은 문서에 보내지 않고 쌓아 두었다가,
// 다음에 친 글(글쇠·조합 확정)을 넣을 때 그 글만 덮는 `FormatChars`로 함께 보낸다(묶음 하나, 되돌리기 한 번).
// 쌓인 값은 편집 세션(문서·탭마다 하나)이 들고, 우리가 친 글로 커서가 옮겨 가는 동안만 남는다.
import { NO_SHADE, type CharProps, type CharVals, type EditCmd, type FormatState, type TextPos } from '../protocol';
import { announceText } from './formatText';
import { colorName, shadeName } from './units';

const KEYS = ['font', 'size', 'bold', 'italic', 'underline', 'color', 'spacing', 'ratio', 'strike', 'shade', 'code'] as const satisfies readonly (keyof CharProps)[];

type Vals = Partial<CharVals & { code: boolean }>;

/** 값이 있는 항목만 남긴 사본. 없으면 null. */
function clean(p: CharProps | null | undefined): Vals | null {
  if (!p) return null;
  const out: Record<string, unknown> = {};
  for (const k of KEYS) if (p[k] != null) out[k] = p[k];
  return Object.keys(out).length > 0 ? (out as Vals) : null;
}

/**
 * 쌓기: 뒤에 온 값이 같은 항목을 덮고, 다른 항목은 남는다. 끔(`false`)도 남긴다: 핵심부에서 친 글은 앞 글자의 모양을
 * 물려받으므로 굵은 글 뒤에서 "굵게 끔"이면 `bold:false`를 꼭 보내야 한다. 값이 하나도 없으면 null.
 */
export function stackPending(cur: CharProps | null, add: CharProps): CharProps | null {
  return clean({ ...clean(cur), ...clean(add) });
}

/** 같은 다음 글 모양인가(키 차례·null 항목은 따지지 않는다). 의도 줄이 친 글을 합칠 때 쓴다. */
export function samePending(a: CharProps | null | undefined, b: CharProps | null | undefined): boolean {
  const x = clean(a);
  const y = clean(b);
  if (x === null || y === null) return x === y;
  return KEYS.every((k) => x[k] === y[k]);
}

/**
 * 커서 자리의 지금 값 위에 쌓인 값을 얹는다. 켜고 끄기(쌓인 켬 위에서 다시 누르면 끔)와 단계 명령(쌓인 크기에서
 * 한 칸)의 기준이 된다. 쌓인 값이 없으면 받은 값 그대로, 지금 값을 모르면 null.
 */
export function withPending(state: FormatState | null, p: CharProps | null): FormatState | null {
  const q = clean(p);
  if (state === null || q === null) return state;
  const { code, ...vals } = q;
  // 형광펜을 쌓아 두었으면 다음 글은 커서가 든 칠과 다르다: 그 칠의 범위를 말하지 않는다.
  const { shadeRun, ...rest } = state;
  const run = shadeRun && vals.shade === undefined ? { shadeRun } : {};
  // 마크다운의 취소선은 답의 `strike`가 말한다(다른 형식에는 없다).
  const marks = {
    ...(state.strike === undefined || vals.strike === undefined ? {} : { strike: vals.strike }),
    ...(code === undefined ? {} : { code }),
  };
  return { ...rest, ...run, ...marks, chars: { ...state.chars, ...vals }, charsFirst: { ...state.charsFirst, ...vals } };
}

/**
 * 풀기 규칙: 이 의도 뒤에도 다음 글 모양이 남는가. 우리가 친 글(`type`, 조합 확정도 `type`으로 온다)과 조합 중 글, Enter와 쪽
 * 나누기(나누고 이어 친다), 문서를 건드리지 않는 물음, 모양 명령(다음 글 모양을 쌓거나, 커서만 있을 때의 문단 모양·스타일)만 남는다.
 * 다른 커서 옮기기·누르기·선택·되돌리기·다시 하기·지우기·붙여넣기·바깥 묶음(모두 바꾸기·그림)은 푼다. 글만 붙이면 그 글에는
 * 입히고 푼다(`textToCmds`의 `look`). 문서(탭)를 바꾸면 편집 세션이 새로 서므로 따로 풀 것이 없다. 편집 세션은 이 규칙을 의도가 줄에서 제 차례에 실행될 때 적용한다(누른 차례).
 */
export function keepsPending(kind: string): boolean {
  return kind === 'type' || kind === 'compose' || kind === 'enter' || kind === 'pageBreak' || kind === 'probe' || kind === 'remember' || kind === 'format' || kind === 'tidy' || kind === 'memo' || kind === 'memoChange' || kind === 'anchor';
}

/** `at`에 넣은 글 `text`만 덮는 글자 모양 명령. 핵심부의 길이는 글자(스칼라) 수다(서로게이트 쌍은 한 글자). */
export function pendingCmd(at: TextPos, text: string, props: CharProps): EditCmd {
  const start: TextPos = { ...at, cell: at.cell.map((c) => ({ ...c })) };
  const end: TextPos = { ...start, cell: start.cell.map((c) => ({ ...c })), offset: at.offset + Array.from(text).length };
  return { kind: 'FormatChars', start, end, props };
}

/** 글자 모양 하나를 고른 읽어 주기 글(글자 도구). 첫 값만 읽는다. */
export function charPropsSay(p: CharProps): string {
  if (p.bold != null) return announceText.toggle('굵게', p.bold);
  if (p.italic != null) return announceText.toggle('기울임', p.italic);
  if (p.underline != null) return announceText.toggle('밑줄', p.underline);
  if (p.strike != null) return announceText.toggle('취소선', p.strike);
  if (p.shade != null) return announceText.shade(shadeName(p.shade));
  if (p.size != null) return announceText.size(p.size);
  if (p.color != null) return announceText.value('색', colorName(p.color) ?? p.color);
  return '';
}

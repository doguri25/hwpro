// 편집 세션: 문서 하나의 커서·선택·조합과 의도 줄. 의도는 보낼 때 최신 커서·선택으로 명령이 되고,
// 요청은 하나씩만 난다. 결과마다 수정 번호와 커서를 갱신해 부르는 쪽(DocView)에 알린다.
//
// 내려가기(dispose: 탭 바꾸기·보기 다시 만들기·닫기): 줄에 남은 고침(글 넣기·지우기·나누기·합치기·붙여넣기·되돌리기)과
// 조합 중이던 글(확정으로)은 버리지 않고 끝까지 핵심부에 보낸다. 화면 상태(커서·선택·미리 보이기)와 알림 콜백은 더
// 바꾸지 않고, 다음 명령의 위치는 화면 밖의 "그림자 커서"로 이어 간다. 커서 옮기기·누르기는 버린다. 여러 걸음인 일(`holdTurn`)은
// 시작했으면 남은 걸음도 간다.
// 내려간 세션이 다 보낼 때까지는 `drained(docId)`로 기다린다(닫기·앱 끝내기가 쓴다).
import { BackendError } from '../backend';
import type { Backend, Caret, CaretAt, CaretRect, CaretSpot, CaretZone, CharProps, ControlShift, DocId, EditCmd, EditResult, FormatState, MarginKind, NoEndnote, NoNote, PicRef, RichCopy, Selection, TextPos, ZoneInfo } from '../protocol';
import { keepsPending, stackPending } from '../format/pending';
import { wordAt } from '../memo/wordAt';
import type { MemoAdd, MemoAsk, MemoChange, MemoPlace, MemoTarget } from '../memo/memoSession.svelte';
import type { TextRange } from '../memo/wordAt';
import type { Memo, NoMemo } from '../protocol';
import { FindMark } from '../find/findMarks';
import { clean } from '../table/cellClip';
import { followAll, shiftAfter, shiftPos, shiftsOf } from './follow';
import { blockMark, checkMark, type BlockMark } from '../markdown/blockKinds';
import { hasMarkSign, inlineMark, type InlineMark } from '../markdown/inlineMarks';
import { due, inTime, textOf, type Copied } from './clipboard';
import { ownCopy } from './copies';
import { IntentQueue, lands, picks, places, typeCmds, type AnchorAsk, type AnchorDone, type FormatBuild, type FormatOutcome, type FormatStep, type Intent, type Keep, type ZoneEntry } from './intentQueue';
import { LINE_BREAK_TEXT } from './lineBreakText';
import { PAGE_BREAK_TEXT } from './pageBreakText';
import { RICH_TEXT, richNotice } from './richText';
import { behindNote, textToCmds } from './textCmds';
import { draftCaret, draftStep, madeSpots, type Made } from './zoneDraft';
import { SLOT_TEXT } from './slotText';
import { UNDO_TEXT } from './undoText';
import { BOX_TEXT, ENDNOTE_TEXT, inMarginCell, inTableCell, NOTE_TEXT, refusedIn, ZONE_TEXT, zoneTools, type NoteKind, type ZoneToolId } from './zoneText';

/** 직전 편집 요청 왕복이 이보다 길면 조합 중 글은 핵심부에 보내지 않고 미리 보이기만 한다. */
export const COMPOSE_LIVE_MAX_MS = 40;
/** 선택 글을 미리 받아 두는 한도(UTF-8 바이트). */
const SELECTION_TEXT_MAX = 1 << 20;
/** 머리말·꼬리말 만들기·정리의 답을 이만큼(ms) 기다려도 오지 않으면 확인하는 중이라고 말한다. */
export const ZONE_SLOW_MS = 1000;

/** 문단 맨 앞부터 친 글을 이 길이까지만 기억한다(줄머리 기호는 `###### `이 가장 길다). */
const HEAD_MAX = 10;

const DOC_START: TextPos = { section: 0, para: 0, offset: 0, cell: [] };

/** 문서를 더 쓸 수 없는 오류. 그 밖의 오류는 "이 고침만 거절"(문서는 그대로)이다. */
const FATAL: ReadonlySet<string> = new Set(['ENGINE_GONE', 'ENGINE_PANIC', 'UNKNOWN_DOC']);
/** 그 그림 하나 때문인 거절(쪽을 그릴 수 없다). 다른 그림은 그 자리에 넣을 수 있다. */
const PICTURE_ONLY = 'PICTURE_UNRENDERABLE';
/** 문서를 고치지 않는 의도. 이 길의 실패는 "고침 거절"이 아니다. */
const NAVIGATION: ReadonlySet<Intent['kind']> = new Set(['move', 'place', 'extendTo', 'probe', 'remember', 'goto', 'turn', 'selectAll', 'enterZone', 'leaveZone', 'tidy']);
/** 그 가운데 사용자가 시킨 일일 수 있는 것: 복사할 글 묻기와 제 차례의 일(칸 붙이기, 표 글쇠). */
const WORK: ReadonlySet<Intent['kind']> = new Set(['probe', 'turn']);

/** 내려가서 남은 고침을 보내는 중인 세션들의 "다 보냄" 약속(문서별). */
const draining = new Map<DocId, Set<Promise<void>>>();

function track(docId: DocId, p: Promise<void>): void {
  let set = draining.get(docId);
  if (!set) draining.set(docId, (set = new Set()));
  set.add(p);
  void p.then(() => {
    set.delete(p);
    if (set.size === 0 && draining.get(docId) === set) draining.delete(docId);
  });
}

/** 이 문서의 내려간 세션들이 남은 고침을 다 보낼 때 풀린다(없으면 바로). 오류로 끝나도 풀린다. */
export function drained(docId: DocId): Promise<void> {
  const set = draining.get(docId);
  return set ? Promise.all([...set]).then(() => {}) : Promise.resolve();
}

/** 내려간 세션이 아직 보내는 중인 문서들. */
export function drainingDocs(): DocId[] {
  return [...draining.keys()];
}

export function samePos(a: TextPos, b: TextPos): boolean {
  return (
    a.section === b.section &&
    a.para === b.para &&
    a.offset === b.offset &&
    a.cell.length === b.cell.length &&
    a.cell.every((c, i) => c.control === b.cell[i].control && c.cell === b.cell[i].cell && c.para === b.cell[i].para)
  );
}

/** 같은 글 목록(본문, 같은 칸, 같은 머리말) 안의 두 자리인가. */
function sameList(a: TextPos, b: TextPos): boolean {
  if (a.section !== b.section || a.cell.length !== b.cell.length) return false;
  const last = a.cell.length - 1;
  return (last < 0 || a.para === b.para) && a.cell.every((c, i) => c.control === b.cell[i].control && c.cell === b.cell[i].cell && (i === last || c.para === b.cell[i].para));
}

/** 같은 머리말(꼬리말) 안의 두 자리인가. 그 안의 표 칸도 같은 머리말이다. */
const sameMargin = (a: TextPos, b: TextPos): boolean => a.section === b.section && a.para === b.para && a.cell[0]?.control === b.cell[0]?.control;

/** 어디에 달린 글(각주·미주·글상자) 안의 커서인가. */
const attached = (c: Caret | null): c is Caret => c?.zone === 'footnote' || c?.zone === 'endnote' || c?.zone === 'textBox';

/** 글 차례로 `a`가 `b`보다 앞이면 음수, 뒤면 양수. 한쪽이 다른 쪽을 품거나 같은 글 목록이면 0. */
function pathOrder(a: TextPos, b: TextPos): number {
  const flat = (p: TextPos) => [p.section, p.para, ...p.cell.flatMap((s) => [s.control, s.cell, s.para])];
  const [x, y] = [flat(a), flat(b)];
  const i = x.findIndex((v, k) => v !== y[k]);
  return i < 0 || i >= y.length ? 0 : x[i] - y[i];
}

/** 각주·미주의 커서 `c`에서 끌어 간 `hit`이 글 차례로 앞이면 음수, 뒤면 양수. 글로 알 수 없으면 0. */
function noteSide(hit: Caret | null, c: Caret): number {
  if (!hit || c.zone === 'textBox') return 0;
  // 들어갈 수 없는 미주의 자리는 그 번호가 달린 곳이다.
  if (hit.zone === c.zone || (hit.shut && c.zone === 'endnote')) return pathOrder(hit.pos, c.pos);
  // 미주는 본문이 다 끝난 뒤에 온다.
  return !hit.zone && c.zone === 'endnote' ? -1 : 0;
}

/** 각주·미주 안의 자리에서 그 번호가 달린 문단(본문이나 칸)의 처음. 각주 걸음은 맨 끝에 있다. */
const noteHost = (p: TextPos): TextPos => ({ ...p, offset: 0, cell: p.cell.slice(0, -1) });

const clamp = (v: number, lo: number, hi: number): number => Math.min(Math.max(v, lo), hi);

const sameRect = (a: CaretRect | null, b: CaretRect | null): boolean =>
  a === b || (!!a && !!b && a.page === b.page && a.x === b.x && a.y === b.y && a.height === b.height);

/** 용지만 바꾸는 묶음. */
/** 메모 글의 길이 상한(글자, 핵심부 `memo_make.rs`의 `TEXT_MAX`). */
const MEMO_TEXT_MAX = 4000;

const onlyPage = (i: Intent): boolean => i.kind === 'batch' && i.cmds.every((c) => c.kind === 'SetPage');

/** 같은 컨테이너 안 두 위치의 앞뒤. */
function comparePos(a: TextPos, b: TextPos): number {
  if (a.section !== b.section) return a.section - b.section;
  if (a.para !== b.para) return a.para - b.para;
  const n = Math.min(a.cell.length, b.cell.length);
  for (let i = 0; i < n; i++) {
    const x = a.cell[i];
    const y = b.cell[i];
    if (x.control !== y.control) return x.control - y.control;
    if (x.cell !== y.cell) return x.cell - y.cell;
    if (x.para !== y.para) return x.para - y.para;
  }
  if (a.cell.length !== b.cell.length) return a.cell.length - b.cell.length;
  return a.offset - b.offset;
}

/** 아직 종이에 그려지지 않은 넣은 글. after = 그 글을 넣은 뒤의 커서. */
interface Piece {
  rev: number;
  text: string;
  after: CaretRect | null;
}

/** 커서가 떠난 자리에 남은, 아직 종이에 그려지지 않은 글. at = 그 글이 시작하는 자리. */
interface LeftRun {
  at: CaretRect;
  pieces: Piece[];
}

const near = (a: number, b: number): boolean => Math.abs(a - b) < 0.01;
const sameSpot = (a: CaretRect | null, b: CaretRect | null): boolean => !!a && !!b && a.page === b.page && near(a.x, b.x) && near(a.y, b.y);

/** 글 자리 하나를 고침에 맞춰 옮겨 둔 것(`EditorSession.follow`). */
export interface Follower {
  /** 지금 자리. 셈할 수 없는 고침(되돌리기, 모두 바꾸기 따위)이 끼었으면 null. */
  at(): TextPos | null;
  release(): void;
}

export class EditorSession {
  caret = $state.raw<Caret | null>(null);
  selection = $state.raw<Selection | null>(null);
  revision = $state(0);
  preferredX = $state<number | null>(null);
  /** 입력기가 조합 중인 글(확정 전). */
  composing = $state('');
  /** 커서 앞의 아직 종이에 없는 글(넣었지만 안 그려진 글 + 줄·날고 있는 type + 조합 중 글). 커서가 떠난 자리의 것은 `leftRuns`. */
  preview = $state('');
  /** 비지 않은 선택의 글(복사용). 1MiB를 넘거나 선택이 없으면 null. */
  selectionText = $state<string | null>(null);
  /**
   * 마지막 오류: 치명 오류(ENGINE_GONE·ENGINE_PANIC·UNKNOWN_DOC, 문서를 더 쓸 수 없음)와 커서 옮기기·누르기의 실패.
   * 다음 요청이 성공해도 지우지 않는다. 고침 요청이 거절된 것(EDIT_FAILED·BAD_POSITION 등, 문서는 그대로)은
   * 여기 남기지 않고 `onRejected`로 알린다.
   */
  error = $state.raw<BackendError | null>(null);
  /**
   * 다음 글 모양(T15): 선택 없이 낸 글자 명령을 쌓아 둔 값. 다음에 친 글(글쇠·조합 확정)에 함께 입힌다. 우리가 친 글로
   * 커서가 옮겨 가는 동안은 남고, 그 밖의 까닭(다른 커서 옮기기·누르기·선택·되돌리기 등, `keepsPending`)이면 풀린다.
   * 쌓기·풀기·친 글에 싣기는 모두 의도가 줄에서 제 차례에 실행될 때 일어난다(누른 차례). 그래서 이 값은 줄에 앞서
   * 들어온 의도까지 실행된 때의 것이다. 세션이 문서(탭)마다 따로이므로 문서를 바꾸면 새 세션에서 비어 있다. 없으면 null.
   */
  pending = $state.raw<CharProps | null>(null);
  /** 미리 보이는 글이 시작하는 자리(그려진 종이 기준). 없으면 커서 자리. */
  private base = $state.raw<CaretRect | null>(null);
  private behind = $state.raw<LeftRun[]>([]);

  /** 커서가 떠난 자리에서 그려지기를 기다리는 글. 종이가 그려지면 빠진다. */
  get leftRuns(): { at: CaretRect; text: string }[] {
    return this.behind.map((r) => ({ at: r.at, text: r.pieces.map((p) => p.text).join('') }));
  }

  /** 덧그림이 쓸 커서: 미리 보이는 글이 있으면 그 글이 시작하는 자리, 아니면 지금 커서. */
  get overlayCaret(): CaretRect | null {
    return this.preview !== '' && this.base ? this.base : this.caretRect;
  }

  /** 깜빡이는 커서가 서는 곳. 아직 없는 머리말·꼬리말이면 그 여백 안이다(`caret`은 들어오기 전 본문 자리에 그대로 있다). */
  get caretRect(): CaretRect | null {
    return this.draft ? draftCaret(this.draft) : (this.caret?.rect ?? null);
  }

  /** 들어온 머리말(꼬리말)에 대해 핵심부가 준 것. 커서가 나가면 뜻이 없다(`zone`으로 읽는다). */
  private zoneInfo = $state.raw<ZoneInfo | null>(null);
  /** 마지막 본문 자리(머리말에 들어가 있는 동안은 들어오기 전 자리, 각주면 그 번호가 달린 자리, 글상자면 그 도형이 달린 자리). */
  private back: TextPos | null = null;
  /** 돌아온 커서가 설 번호(`Caret.after`): 각주나 미주에서 나오면 그 번호의 뒤다. */
  private backAfter: number | undefined;
  /** `back`을 물어 둔 각주나 글상자. 그 밖이면 null. */
  private note: TextPos | null = null;
  /** 마지막으로 들어간 글상자(`syncAttached`가 안다). 표 칸에 달린 글상자인지는 길만 보고는 모른다. */
  private box = $state.raw<PicRef | null>(null);
  /** 들어가 있는 각주를 지울 수 없는 까닭(`askNoteShut`이 채운다). 지울 수 있거나 아직 모르면 null. */
  noteShut = $state<NoEndnote | null>(null);
  /**
   * 머리말·각주·글상자에서 본문으로 돌아오며 놓은 커서, 보던 자리를 지키는 답 뒤에 네모만 다시 맞춘 커서, 모두 바꾸기가 그 자리에 둔 커서.
   * 이 커서로는 화면을 넘기지 않는다(보던 곳은 화면이 되돌린다).
   */
  returned: Caret | null = null;
  /** 문서를 열며 맨 앞에 둔 커서. */
  private first: Caret | null = null;
  /** 마지막으로 눌러서 놓은 커서. 누른 뒤 화면을 넘겼으면 늦게 온 이 커서를 따라 되돌아가지 않는다(쪽 보기가 읽는다). */
  placed: Caret | null = null;
  /** 커서 자리에 마지막으로 한 일이 조합하던 글을 그대로 끝맺은 것이다(`IntentQueue.settled`). */
  get settled(): boolean {
    return this.queue.settled;
  }
  /** 미리 보이는 글이 남은 채 커서를 옮기거나 그 자리를 고친 횟수. 덧그림의 커서가 그대로여도 화면이 커서를 찾아가게 한다. */
  moves = $state(0);
  /** 지금 도는 의도가 커서를 놓거나 옮겼거나, 친 글이 아닌 것으로 그 자리를 고쳤다. */
  private wentTo = false;

  /**
   * 들어갔지만 아직 없는 머리말·꼬리말(핵심부의 답). 첫 글쇠에서 만든다. 그때까지 문서도 `caret`도 그대로이고, 핵심부에는 이
   * 자리를 보내지 않는다.
   */
  private draft = $state.raw<ZoneInfo | null>(null);
  /** 만들기·정리의 답이 늦다: 핵심부가 저장해 보고 견주는 중이다(큰 문서). 띠가 그렇게 말한다. */
  zoneSlow = $state(false);
  /** 이번에 들어와서 만든 것. 비운 채 나가면 치운다. */
  private made: Made | null = null;
  /** 만든 것이 사라졌다. `back`으로 돌아오면 다시 만든 것으로 친다. `pair`: 만들기와 첫 입력을 함께 되돌렸다. */
  private vanished: { made: Made; back: 'undo' | 'redo'; pair: boolean } | null = null;
  /** 머리말의 상태(홀짝·감추기·적용 쪽)가 바뀌었을 수 있다. 의도가 끝날 때 다시 묻는다. */
  private stale = false;
  /** 거절된 만들기를 부른 조합이 아직 끝나지 않았다. 그 조합의 글은 받지 않는다. */
  private deaf = false;
  /** 글상자에서 넘친 줄에 커서가 있다고 이미 알렸다. 커서가 다시 보이면 잊는다. */
  private cutSaid = false;
  /** 오래된 되돌리기 기록을 비운다고 이미 알렸다. */
  private forgotSaid = false;

  /** 들어가 있는 머리말·꼬리말. 아직 없으면 `exists`가 거짓이다. 본문이나 표 칸이면 null. */
  get zone(): ZoneInfo | null {
    const z = this.zoneInfo;
    return this.draft ?? (z && this.caret?.zone === z.which ? z : null);
  }

  /** 들어가 있는 여백이나 각주, 글상자(핵심부에 상태를 묻기 전에도 안다). 본문이나 표 칸이면 null. 각주와 글상자에는 `zone`이 없다. */
  get zoneKind(): CaretZone | null {
    return this.draft?.which ?? this.caret?.zone ?? null;
  }

  /** 커서가 든 글상자. 표 칸에 달린 것이면 핵심부에 물어 본 뒤에 안다(그때까지 null). */
  get boxAt(): PicRef | null {
    const c = this.caret;
    if (c?.zone !== 'textBox') return null;
    const { section, para, cell } = c.pos;
    if (cell.length === 1) return { section, para, cell: [], control: cell[0].control };
    const { box } = this;
    const step = box && cell[box.cell.length];
    return box && step?.control === box.control && sameList({ section, para, offset: 0, cell: [...box.cell, step] }, { ...c.pos, cell: cell.slice(0, box.cell.length + 1) }) ? box : null;
  }

  /** 커서가 표 칸 안인가. */
  get inCell(): boolean {
    return !this.draft && (inTableCell(this.caret) || this.inBoxCell);
  }

  /** 커서가 글상자에 든 표의 칸 안인가: 글상자까지의 걸음 뒤에 표 걸음이 더 있다. 막 들어와 글상자를 아직 모르면(`boxAt`) 거짓이다. */
  get inBoxCell(): boolean {
    const box = this.boxAt;
    return !!box && this.caret!.pos.cell.length > box.cell.length + 1;
  }

  /** 커서가 머리말·꼬리말에 놓인 표의 칸 안인가(표 세션은 이 표를 모른다. 칸의 글과 모양만 고친다). */
  get inMarginCell(): boolean {
    return !this.draft && inMarginCell(this.caret);
  }

  /** 들어가 있는 머리말이 놓인 쪽: 커서가 보이는 쪽, 감췄거나 아직 없으면 들어온 쪽. */
  get zonePage(): number | null {
    const z = this.zone;
    return z && (z.hidden || this.draft ? z.page : (this.caret?.rect?.page ?? z.page));
  }

  /** 비지 않은 선택이 있는가. */
  get hasSelection(): boolean {
    const s = this.selection;
    return s !== null && !samePos(s.anchor, s.focus);
  }

  /** 줄머리 기호(`# `·`- `·`1. `)를 치면 그 문단의 종류를 정한다(마크다운). 위쪽(DocView)이 켠다. */
  blocks = false;
  /** 문단을 목록과 보통 문단으로 바꿀 수 있는 형식인가(`docCaps`). 그러면 항목 맨 앞의 Backspace는 목록에서 먼저 나온다. */
  lists = false;
  /** 문단 안에서 줄을 나눌 수 있는 형식인가(`docCaps`). 아니면 Shift+Enter는 까닭만 알린다. */
  breaks = true;
  /** 글자·문단 모양을 바꿀 수 있는 형식인가(`docCaps`). 아니면 서식까지 붙이기는 글만 붙인다. */
  formats = true;
  /** 본문 문단 `para`의 맨 앞부터 이어서 친 글. 고침마다 잊고, 글 넣기와 지우기만 이어 적는다(핵심부에 묻지 않으려고). */
  private head: { section: number; para: number; text: string } | null = null;

  private queue = new IntentQueue();
  private followers = new Set<{ pos: TextPos | null }>();
  /**
   * 지금 보내는 묶음이 커서를 그대로 둘 것인가(`insertLate`, `applyBatch`의 `keep`). `follows`면 묶음이 커서가 선 글도 지우는지 셈해
   * 옮겨 두고, `at`이 있으면 커서 대신 그 자리다. 뒤늦은 넣기는 순번을 맞출 때(`renumber`) 이미 옮겼다.
   */
  private late: { cmds: EditCmd[]; stay: () => boolean; follows: boolean; at?: TextPos } | null = null;
  private lastRtt = 0;
  /** 조합을 시작할 때의 커서(임시 글이 없는 문서 기준). 조합이 없으면 null. */
  private composeAnchor: TextPos | null = null;
  private composeAnchorRect: CaretRect | null = null;
  /** `composeAnchor`가 각주 번호의 뒤면 그 번호(`Caret.after`). */
  private composeAfter: number | undefined;
  /** 선택을 시작한 커서가 각주 번호의 뒤였으면 그 자리와 번호. */
  private anchorSide: { pos: TextPos; after: number } | null = null;
  /** 핵심부 조합 칸에 임시 글이 있다. */
  private slotFilled = false;
  /** 핵심부에 넣은 임시 글과 그 수정 번호. */
  private slotShown: Piece | null = null;
  private pieces: Piece[] = [];
  private paperRev = new Map<number, number>();
  private running = false;
  private idleWaiters: (() => void)[] = [];
  private disposed = false;
  /** 내려가면 풀린다(제 차례의 일이 기다리던 것을 그만 기다린다). */
  private markGone: () => void = () => {};
  private readonly leftWaiters = new Set<() => void>();
  private readonly gone = new Promise<void>(
    (r) =>
      (this.markGone = () => {
        r();
        for (const f of this.leftWaiters) f();
        this.leftWaiters.clear();
      }),
  );
  /** 내려간 뒤의 커서·선택(화면 상태는 건드리지 않고 다음 명령의 위치만 이어 간다). */
  private ghostCaret: Caret | null = null;
  private ghostSel: Selection | null = null;
  private ghostDraft: ZoneInfo | null = null;
  /**
   * 같은 문서의 내려간 세션이 아직 보내는 중이면 그것이 끝날 때까지 첫 요청을 미룬다(옛 고침과 새 고침이 섞이지 않게).
   * 받은 원본으로 되돌리기는 이와 따로, 되돌리기 전에 남은 고침을 모두 보낸다(App의 settleFor).
   */
  private gate: Promise<void> | null = null;
  /**
   * 되돌리기를 물었는데 핵심부에 되돌릴 것이 없을 때(`doc_undo`가 null) 부른다(M3g: 지난 모습으로 돌아간 뒤 Ctrl/Cmd+Z는
   * 그 돌아가기를 되돌린다). true를 주면 그 일을 받은 것이다. 위쪽(App)이 단다.
   */
  onUndoEmpty: (() => boolean) | null = null;
  /** 거절은 아니지만 알릴 것이 있을 때(쪽 나누기: 칸 안이라 보내지 않음, 앞 문단 끝에서 나눔). 위쪽(DocView)이 단다. */
  onNote: ((msg: string) => void) | null = null;
  /** 보던 자리를 지키는 답 뒤의 `refit`. 뒤 의도는 이것이 끝난 뒤에 돈다. */
  private staying: Promise<void> | null = null;
  /** 모양 명령(`format`)이 보낸 묶음과 그때의 선택: 그 결과를 반영할 때 선택을 거두지 않는다. 선택이 null이면 커서를 그대로 둔다. */
  private hold: { cmds: EditCmd[]; sel: Selection | null; text: string | null } | null = null;
  // 시간 표지(scripts/measure-edit.mjs가 읽는다. 개발 빌드 전용): 글 넣기 의도마다 번호, 보낸 요청이 품은 마지막 번호와 그 수정 번호.
  private markSeq = 0;
  private markPainted = 0;
  private markRevs: { upto: number; rev: number; page: number | null }[] = [];

  constructor(
    private backend: Backend,
    private docId: DocId,
    /**
     * 수정 번호가 바뀔 때마다. edited는 문서를 실제로 고친 요청(편집·되돌리기·다시 하기)일 때 true, 조합 갱신이면 false.
     * `stay`는 보던 자리를 지키라는 답(`EditResult.keepCaret`)일 때만 있고, 커서·선택의 네모를 다시 맞춘 뒤 풀린다. 표의 모양을 막
     * 바꾼 답에는 없다: 화면을 그대로 두면 된다(커서가 밀렸어도 끌던 금이 그 자리에 남는다).
     */
    private onRevision: (rev: number, pageCount: number, edited: boolean, stay?: Promise<void>) => void,
    private now: () => number = () => performance.now(),
    /** 고침이 거절됐을 때(문서는 그대로). 세션은 미리 보기·조합 칸을 치우고 커서를 다시 맞춘 뒤 이어서 받는다. */
    private onRejected: (e: BackendError) => void = () => {},
  ) {
    if (draining.has(docId)) {
      this.gate = drained(docId).then(() => {
        this.gate = null;
        this.pump();
      });
    }
  }

  /** 내려갔다. */
  get left(): boolean {
    return this.disposed;
  }

  /** 내려가면(문서를 닫음) 풀린다. */
  whenLeft(): Promise<void> {
    return this.gone;
  }

  /** 고침을 보내고 답을 받았다(고른 칸을 쥔 쪽이 표의 자리를 맞춘다). 목록을 다시 묻기 전에 부른다. 순번을 민 고침은 `onShift`로 알린다. */
  onSent?: (cmds: readonly EditCmd[], r: EditResult) => void;

  /** 그림이나 쪽 컨트롤(쪽 번호, 머리말 따위), 사라진 메모가 컨트롤 순번을 밀었다(고른 그림·칸을 쥔 쪽이 맞춘다). 목록을 다시 묻기 전에 부른다. */
  onShift?: (shift: ControlShift) => void;

  /**
   * 되돌리기·다시 하기가 글을 바꿨다: 표와 그림이 어디로 갔는지 답에 없으므로, 고른 그림·칸을 쥔 쪽은 푼다. 목록을 다시 묻기 전에
   * 부른다. 글을 바꾸지 않았으면(`keepCaret`) 부르지 않고, 순번을 민 것만 `onShift`로 알린다.
   */
  onTurned?: () => void;

  /** `whenLeft`와 같되 뗄 수 있다: 내려가면 `f`를 부른다(이미 내려갔으면 바로). 돌려주는 것으로 뗀다. */
  onLeft(f: () => void): () => void {
    if (this.disposed) f();
    else this.leftWaiters.add(f);
    return () => void this.leftWaiters.delete(f);
  }

  /** `pos`를 뒤에 나가는 고침에 맞춰 옮겨 둔다. 다 쓰면 `release`. */
  follow(pos: TextPos): Follower {
    const f: { pos: TextPos | null } = { pos };
    this.followers.add(f);
    return { at: () => f.pos, release: () => void this.followers.delete(f) };
  }

  /**
   * 뒤늦게 끼어드는 넣기(바꾸기를 마친 사진). 명령은 제 차례에 `build`가 만든다. 조합을 끊지 않으며, `stay()`가 참이거나
   * 조합 중이면 커서·선택을 그대로 둔다. 거절이면 `onRejected`로 알리고 null, 내려간 세션도 null. 그 그림 때문에 쪽을 그릴 수
   * 없다는 거절은 알리지 않고 던진다(부르는 쪽이 그 그림만 건너뛴다).
   */
  insertLate(build: () => EditCmd[], stay: () => boolean): Promise<EditResult | null> {
    if (this.disposed) return Promise.resolve(null);
    return new Promise((resolve, reject) => {
      this.queue.push({ kind: 'batch', cmds: [], build, stay, done: (r, e) => (e?.code === PICTURE_ONLY ? reject(e) : resolve(r)) });
      this.pump();
    });
  }

  /** 커서 옮기기 말고 남은 일이 있다. */
  get owes(): boolean {
    return this.queue.some((i) => !lands(i) && (WORK.has(i.kind) || !NAVIGATION.has(i.kind)));
  }

  /** 커서가 새로 놓이는 중이다(누른 곳의 답이 아직 오지 않았다 따위): 본문인지 글상자인지 아직 모른다. */
  get landing(): boolean {
    return this.queue.some(places);
  }

  /** 줄이 비었고 날고 있는 요청도 없다. 복사한 글의 모양을 기억시키는 일은 문서도 화면도 바꾸지 않아 세지 않는다. */
  get quiet(): boolean {
    return this.gate === null && !this.queue.some((i) => i.kind !== 'remember');
  }

  /**
   * 복사할 선택 글을 지금 바로 줄 수 있으면 그 글(복사·잘라내기 사건 안에서 동기로 쓴다). 줄에 선택 넓히기가 남아 있거나
   * 날고 있으면(옛 선택일 수 있다), 선택이 없거나 글을 아직(또는 너무 커서) 갖고 있지 않으면 null.
   */
  copyTextNow(): string | null {
    return this.quiet && this.hasSelection ? this.selectionText : null;
  }

  /**
   * 지금 줄에 있는 의도가 모두 끝난 때의 선택 글(그 뒤에 온 누르기·글쇠는 끼지 않는다). 선택이 없으면 null.
   * 글을 갖고 있지 않으면(너무 큰 선택) 핵심부에 묻는다.
   */
  copyText(): Promise<string | null> {
    if (this.disposed) return Promise.resolve(null);
    return new Promise((done) => {
      this.queue.push({ kind: 'probe', done });
      this.pump();
    });
  }

  /**
   * 지금 줄에 있는 의도가 모두 끝난 때의 선택을 글자·문단 모양까지 핵심부에 기억시킨다(`docCopyRich`). 복사할 글을 얻는 때에 함께
   * 부른다: 뒤에 낸 잘라내기보다 먼저 돈다. 기억하지 못했으면 null.
   */
  copyRich(): Promise<RichCopy | null> {
    if (this.disposed) return Promise.resolve(null);
    return new Promise((done) => {
      this.queue.push({ kind: 'remember', done });
      this.pump();
    });
  }

  /**
   * 다음 글 모양에 글자 모양을 쌓는다(뒤에 온 값이 같은 항목을 덮는다). 줄에 먼저 온 의도가 끝난 차례에 쌓으므로 그
   * 뒤에 친 글부터 입는다. 그 차례에 선택이 있거나(그때는 선택에 바로 입힌다) 내려간 세션이면 받지 않고 false.
   */
  async addPending(props: CharProps): Promise<boolean> {
    const out = await this.formatWith(async () => ({ pending: props }));
    return out?.ok ?? false;
  }

  /** 커서 자리에서 쪽을 나눈다(막대 `/쪽나누기`. 글쇠와 같은 의도다). 나눴으면(이미 나뉜 자리도) true. */
  pageBreak(): Promise<boolean> {
    if (this.disposed) return Promise.resolve(false);
    return new Promise((done) => this.dispatch({ kind: 'pageBreak', done }));
  }

  /**
   * `page`쪽의 머리말(꼬리말)에 들어간다(`at`은 누른 곳, 쪽 px). 들어가지 못했으면 커서는 그대로다. 까닭은 부르는 쪽이 알린다.
   * `after`는 먼저 끝나야 하는 물음이다(앞선 누르기의 `docHit`): 본문 자리를 묻는 요청이 뒤에 닿으면 핵심부가 들어온 쪽을 잊는다. 그동안
   * 친 글은 줄에서 기다린다. 누른 곳이 여백에 놓인 글상자면 머리말이 아니라 그 안에 커서를 놓는다('box').
   */
  enterZone(page: number, which: MarginKind, at?: { x: number; y: number }, after?: Promise<Caret | null>): Promise<ZoneEntry> {
    if (this.disposed) return Promise.resolve('failed');
    return new Promise((done) => this.dispatch({ kind: 'enterZone', page, which, at, after, done }));
  }

  /** 머리말·꼬리말에서는 들어오기 전 본문 자리로, 각주와 글상자에서는 그것이 달린 자리(본문이나 표 칸)로 나온다. 본문이면 아무 일도 없다. */
  leaveZone(): Promise<void> {
    if (this.disposed) return Promise.resolve();
    return new Promise((done) => this.dispatch({ kind: 'leaveZone', done }));
  }

  /**
   * 이번에 만든 머리말·꼬리말이 비었으면 치운다(저장·탭 바꾸기 앞). 먼저 온 의도가 끝난 뒤에 돈다. 치웠으면 그 자리에 만들기 전
   * 모습으로 머문다. 치우지 못해도 풀린다.
   */
  tidy(): Promise<void> {
    if (this.disposed) return Promise.resolve();
    return new Promise((done) => {
      this.queue.push({ kind: 'tidy', done });
      this.pump();
    });
  }

  /** 띠의 단추. 했으면 true. 꺼져 있으면 false, 거절됐으면 까닭을 `onNote`로 알리고 false다. */
  zoneTool(tool: ZoneToolId): Promise<boolean> {
    if (this.disposed) return Promise.resolve(false);
    return new Promise((done) => this.dispatch({ kind: 'zoneTool', tool, done }));
  }

  /**
   * 커서 자리(골랐으면 고른 글의 끝)에 각주나 미주를 넣고 그 번호 뒤에 선다(막대 `/각주`, `/미주`). 넣었으면 true. 넣을 수 없으면
   * 넣기 전에 까닭을 `onNote`로 알리고 false.
   */
  makeNote(note: NoteKind = 'footnote'): Promise<boolean> {
    if (this.disposed) return Promise.resolve(false);
    return new Promise((done) => this.dispatch({ kind: 'note', act: 'make', note, done }));
  }

  /** 들어가 있는 각주나 미주를 지우고 번호가 있던 자리에 선다(띠의 단추, 막대 `/각주지우기`, `/미주지우기`). 그 밖이면 까닭을 알리고 false. */
  dropNote(note: NoteKind = 'footnote'): Promise<boolean> {
    if (this.disposed) return Promise.resolve(false);
    return new Promise((done) => this.dispatch({ kind: 'note', act: 'drop', note, done }));
  }

  /**
   * 글에 메모를 단다(막대 `/메모 내용`, 메모 카드). `target`이 `word`면 고른 글, 없으면 커서가 닿은 낱말이고, `selection`이면 고른
   * 글만, 자리면 그 범위다. 고른 것과 커서는 그대로다. 달지 못하면 까닭을 답한다(알리는 것은 부른 쪽).
   */
  addMemo(text: string, author: string, target: MemoTarget): Promise<MemoAdd> {
    if (this.disposed) return Promise.resolve('failed');
    return new Promise((done) => this.dispatch({ kind: 'memo', text, author, target, done }));
  }

  /** 단 메모의 글을 바꾸거나 지운다(`text`가 null). 고른 것과 커서는 그대로다. 못 하면 까닭을 답한다(알리는 것은 부른 쪽). */
  changeMemo(memo: Memo, text: string | null): Promise<MemoChange> {
    if (this.disposed) return Promise.resolve('failed');
    return new Promise((done) => this.dispatch({ kind: 'memoChange', memo, text, done }));
  }

  /** 링크를 걸거나 떼고, 책갈피를 달거나 지운다. 고른 것과 커서는 그대로다. 못 하면 까닭을 답한다(알리는 것은 부른 쪽). */
  anchor(ask: AnchorAsk): Promise<AnchorDone> {
    if (this.disposed) return Promise.resolve('failed');
    return new Promise((done) => this.dispatch({ kind: 'anchor', ask, done }));
  }

  /** 고른 글에 메모를 달 카드를 열 수 있나. 고른 글이 없으면 null. 앞서 온 의도가 끝난 뒤에 본다. */
  async memoTarget(): Promise<MemoAsk | null> {
    await this.idle();
    const sel = this.disposed ? null : this.selRange();
    if (!sel) return null;
    const [start, end] = [sel.from, sel.to];
    // 자리와 수정 번호는 같은 때에 읽고, 묻는 동안의 고침도 따라가게 곧바로 지킨다.
    const revision = this.revision;
    const place = this.memoPlace(start, end);
    const no = (why: NoMemo): MemoAsk => (place.release(), { why });
    if (this.draft || this.zoneKind) return no('place');
    const why = await this.backend.docFormat(this.docId, start, end).then((f) => f.noMemo, () => undefined);
    if (why) return no(why);
    const quote = await this.backend.docText(this.docId, start, end).catch(() => '');
    return { place, quote, revision };
  }

  /**
   * 한자로 바꿀 글: 고른 글, 없으면 커서가 닿은 낱말. `caret`은 낱말 안의 커서(글자 순번)이고 고른 글이면 null이다. 여러 문단을 골랐으면 `many`,
   * 낱말이 없으면 null.
   */
  async wordSpot(): Promise<{ start: TextPos; end: TextPos; text: string; caret: number | null; revision: number } | 'many' | null> {
    await this.idle();
    const sel = this.disposed ? null : this.selRange();
    const [revision, here] = [this.revision, this.here()];
    if (sel && (sel.from.para !== sel.to.para || JSON.stringify(sel.from.cell) !== JSON.stringify(sel.to.cell))) return 'many';
    const range = sel ? { start: sel.from, end: sel.to } : this.disposed || this.unplaced ? null : await wordAt(this.backend, this.docId, here, this.hereAfter()).catch(() => null);
    if (!range) return null;
    const text = await this.backend.docText(this.docId, range.start, range.end).catch(() => '');
    return text === '' || this.disposed ? null : { ...range, text, caret: sel ? null : here.offset - range.start.offset, revision };
  }

  /** 고른 글을 뒤의 고침에 맞춰 지킨다. 시작 바로 앞에 친 글도 따라가게 `FindMark`로 지킨다. */
  private memoPlace(start: TextPos, end: TextPos): MemoPlace {
    const first = new FindMark(start, (p) => this.follow(p));
    const last = this.follow(end);
    return {
      at: () => {
        const [a, b] = [first.at(), last.at()];
        return a && b && a.para === b.para && a.offset < b.offset ? { start: a, end: b } : null;
      },
      release: () => (first.release(), last.release()),
    };
  }

  private async insertMemo({ text: raw, author, target }: Extract<Intent, { kind: 'memo' }>): Promise<MemoAdd> {
    if (this.disposed) return 'failed';
    await this.leaveSlot();
    // 카드는 자리가 정해져 있어 지금 커서가 어디든 된다.
    if (target === 'word' && (this.draft || this.zoneKind)) return 'place';
    // 핵심부가 받지 않는 글자(워드에서 붙인 줄 바꿈 U+000B 따위)는 여기서 거른다.
    const text = clean(raw).replace(/[\uFFFC\uFFFE\uFFFF]/g, '');
    if ([...text].length > MEMO_TEXT_MAX) return 'long';
    if (text.trim() === '') return 'failed';
    const sel = this.selRange();
    const picked = sel && { start: sel.from, end: sel.to };
    let range: TextRange | null;
    if (target === 'word') {
      // 커서를 놓은 적이 없으면(문서를 막 열었거나 탭을 다녀왔다) 맨 앞 낱말에 달지 않는다.
      range = picked ?? (this.unplaced ? null : await wordAt(this.backend, this.docId, this.here(), this.hereAfter()));
    } else {
      // 카드에 적힌 글과 다른 글에는 달지 않는다.
      const same = async (r: TextRange | null) => !!r && (await this.backend.docText(this.docId, r.start, r.end).catch(() => null)) === target.quote;
      const at = target.place.at();
      if (await same(at)) range = at;
      else if (await same(picked)) range = picked;
      else return picked ? 'changed' : 'pick';
    }
    if (!range) return 'pick';
    const { noMemo } = await this.backend.docFormat(this.docId, range.start, range.end);
    if (this.disposed) return 'failed';
    if (noMemo) return noMemo;
    const cmds: EditCmd[] = [{ kind: 'AddMemo', start: range.start, end: range.end, text, author }];
    this.hold = { cmds, sel: sel ? this.selection : null, text: sel ? this.selectionText : null };
    try {
      await this.send(cmds);
    } catch (e) {
      // 먼저 물을 때는 됐는데 넣어 보니 글자가 움직이는 문단이다. 문서도 고른 것도 그대로다.
      if (e instanceof BackendError && e.code === 'PART_LOCKED') return 'locked';
      throw e;
    } finally {
      this.hold = null;
    }
    return 'added';
  }

  private async replaceMemo({ memo, text: raw }: Extract<Intent, { kind: 'memoChange' }>): Promise<MemoChange> {
    if (this.disposed) return 'failed';
    await this.leaveSlot();
    const text = raw === null ? null : clean(raw).replace(/[\uFFFC\uFFFE\uFFFF]/g, '');
    if (text !== null && [...text].length > MEMO_TEXT_MAX) return 'long';
    if (text !== null && text.trim() === '') return 'failed';
    // 목록을 읽은 뒤에 앞의 글을 고쳤을 수 있다: 제 차례에 다시 읽어 지금 자리를 안다. 번호가 겹치는 메모면 자리까지 같은 것만이다.
    const same = (await this.backend.docMemos(this.docId)).memos.filter((m) => m.number === memo.number);
    const now = same.length === 1 ? same[0] : same.find((m) => JSON.stringify(m.start) === JSON.stringify(memo.start));
    if (this.disposed) return 'failed';
    if (!now?.start) return now ? 'place' : 'gone';
    const why = text === null ? now.noDrop : now.noEdit;
    if (why) return why;
    const at = { at: now.start, number: now.number };
    const cmds: EditCmd[] = [text === null ? { kind: 'DropMemo', ...at } : { kind: 'SetMemo', ...at, text }];
    const sel = this.selRange();
    this.hold = { cmds, sel: sel ? this.selection : null, text: sel ? this.selectionText : null };
    try {
      await this.send(cmds);
    } catch (e) {
      if (e instanceof BackendError && e.code === 'PART_LOCKED') return 'locked';
      throw e;
    } finally {
      this.hold = null;
    }
    return 'changed';
  }

  private async changeLink(address: string | null): Promise<AnchorDone> {
    if (this.disposed) return 'failed';
    await this.leaveSlot();
    if (this.draft || this.zoneKind === 'endnote') return 'place';
    const sel = this.selRange();
    if (sel && (sel.from.para !== sel.to.para || JSON.stringify(sel.from.cell) !== JSON.stringify(sel.to.cell))) return 'many';
    // 커서를 놓은 적이 없으면(문서를 막 열었다) 맨 앞 낱말에 걸지 않는다.
    if (!sel && this.unplaced) return 'pick';
    const here = sel ? { start: sel.from, end: sel.to } : { start: this.here(), end: this.here() };
    // 커서가 링크 안이면 그 링크의 일이다.
    const now = (await this.backend.docFormat(this.docId, here.start, here.end)).link;
    if (address === null && !sel && now === undefined) return 'noLink';
    const range = sel || now !== undefined ? here : await wordAt(this.backend, this.docId, here.start, this.hereAfter());
    if (this.disposed) return 'failed';
    if (!range) return 'pick';
    const before = this.revision;
    const done = await this.sendAnchor({ kind: 'SetLink', ...range, ...(address === null ? {} : { address }) });
    if (done === 'args') return address?.startsWith('#') ? 'noMark' : 'address';
    if (done) return done;
    // 고른 글에 뗄 링크가 없으면 문서가 그대로다.
    if (address === null) return this.revision === before ? 'noLink' : 'unlinked';
    return now === undefined ? 'linked' : 'moved';
  }

  private async changeMark(act: 'mark' | 'unmark', name: string): Promise<AnchorDone> {
    if (this.disposed) return 'failed';
    await this.leaveSlot();
    if (act === 'mark') {
      if (this.draft || this.zoneKind === 'endnote') return 'place';
      if (this.unplaced) return 'spot';
      return (await this.sendAnchor({ kind: 'AddBookmark', at: this.selRange()?.from ?? this.here(), name }, 'taken')) ?? 'marked';
    }
    // 목록을 읽은 뒤에 앞의 글을 고쳤을 수 있다: 제 차례에 다시 읽어 지금 자리를 안다.
    const now = (await this.backend.docBookmarks(this.docId)).bookmarks.find((b) => b.name === name);
    if (this.disposed) return 'failed';
    if (!now) return 'noMark';
    if (now.fixed || !now.at) return 'fixed';
    return (await this.sendAnchor({ kind: 'DropBookmark', at: now.at, name })) ?? 'unmarked';
  }

  /** 링크나 책갈피의 명령 하나를 보낸다. 고른 것과 커서는 그대로다. 했으면 null, 받지 않으면 그 까닭(`args`는 `BAD_ARGS`)이다. */
  private async sendAnchor<A extends string = 'args'>(cmd: EditCmd, args = 'args' as A): Promise<A | 'half' | 'place' | 'locked' | null> {
    const cmds = [cmd];
    const sel = this.selRange();
    this.hold = { cmds, sel: sel ? this.selection : null, text: sel ? this.selectionText : null };
    try {
      await this.send(cmds);
      return null;
    } catch (e) {
      // 문서도 고른 것도 그대로다. 까닭은 부른 쪽이 알린다.
      if (!(e instanceof BackendError)) throw e;
      if (e.code === 'BAD_ARGS') return args;
      if (e.code === 'NOT_EDITABLE') return 'half';
      if (e.code === 'ZONE_UNSUPPORTED') return 'place';
      if (e.code === 'PART_LOCKED') return 'locked';
      throw e;
    } finally {
      this.hold = null;
    }
  }

  /** 새 의도를 받지 않는다: 내려갔다. 끝까지 가는 제 차례의 일(`inTurn`의 `through`)이 `act`에서 넣는 것은 받는다. */
  private get shut(): boolean {
    return this.disposed && !this.queue.fronting;
  }

  /** 사용자가 아직 커서를 놓지 않았다: 문서를 열며 맨 앞에 둔 그대로다. */
  get unplaced(): boolean {
    return this.caret === this.first;
  }

  /** 제 차례의 커서와, 고른 글이나 아직 없는 머리말에 있는지. `start`는 고른 글의 시작이다. 내려간 뒤에는 화면 밖에서 이어 온 것이다. */
  get turnSpot(): { caret: Caret | null; held: boolean; start?: TextPos; zone: CaretZone | null } {
    const [caret, draft] = this.disposed ? [this.ghostCaret, this.ghostDraft] : [this.caret, this.draft];
    const sel = this.selRange();
    return { caret, held: sel !== null, start: sel?.from, zone: draft?.which ?? caret?.zone ?? null };
  }

  /** 줄에 넣고 돌린다. */
  dispatch(i: Intent): void {
    if (this.shut) return;
    if (this.deaf) {
      this.deaf = i.kind === 'compose' && i.text !== '';
      if (i.kind === 'compose' || i.kind === 'type') return;
    }
    if (i.kind === 'compose') {
      // 선택 위에서 조합을 시작하면 먼저 선택을 지운다. 앞선 일이 아직 고르는 중이면 제 차례의 선택을 본다.
      if (this.composing === '' && this.composeAnchor === null && (this.hasSelection || this.queue.some(picks))) this.queue.push({ kind: 'eraseSelection' });
      // 칸에 이미 그려진 임시 글이 있으면 답이 올 때까지 새 글이 그 글을 덮는다(커서 자리는 그 글의 뒤다).
      if (this.preview === '' && this.slotFilled) this.base = this.composeAnchorRect;
      else if (this.preview === '' && this.composing === '') this.base = this.caretRect;
      this.composing = i.text;
    } else {
      // 확정·글쇠·누르기는 조합을 끝낸다. 칸에 이미 그려진 임시 글은 확정 글이 같은 자리에 덮어 보인다.
      this.endComposing();
      if (i.kind === 'type' && this.preview === '' && !this.slotFilled) this.base = this.caretRect;
    }
    this.queue.push(i);
    this.refreshPreview();
    if (i.kind === 'type') this.markIntent();
    this.pump();
  }

  /** 커서를 놓거나 옮긴다: 앞서 조합이 끝난 것은 지난 일이라 화면이 커서를 따라간다. 커서를 바꾸는 바로 그때 부른다. */
  private moved(): void {
    this.queue.settled = false;
    this.wentTo = true;
  }

  /** 조합 중 글을 끝맺는다(편집 의도 공통). 칸에 이미 그려진 임시 글은 뒤따르는 편집이 같은 자리에 덮어 보인다. */
  private endComposing(): void {
    // 제 차례의 일이 넣는 의도는 그 일 뒤에 시작한 조합보다 앞선다: 그 조합은 끝나지 않았다.
    if (this.queue.fronting) return;
    if (this.slotFilled && this.preview === '') this.base = this.composeAnchorRect;
    this.composing = '';
  }

  /**
   * 명령 묶음을 줄 순서대로 한 요청(`docEdit` 한 번)으로 보낸다. 줄에 먼저 들어온 입력 뒤에서 차례를 기다리고,
   * 선택은 지우지 않는다(위치는 부르는 쪽이 정한다). 커서는 고친 곳으로 옮기고, `keep`이면 지킨다(`Keep`). `keep`이 자리면 보낼 명령이
   * 없어도 옮긴다. 성공하면 결과를 돌려주고, 거절이면 다른 고침 거절과 같이 `onRejected`로 알린 뒤 null. 내려간 세션·빈 묶음도 null.
   */
  applyBatch(cmds: EditCmd[], keep: Keep = false): Promise<EditResult | null> {
    if (cmds.length === 0 && typeof keep === 'object') return this.caretAt(keep, undefined, true).then(() => null);
    // 바깥 묶음(모두 바꾸기·그림 넣기 따위)은 커서를 다른 까닭으로 옮기므로 제 차례에 다음 글 모양을 푼다(keepsPending).
    if (this.disposed || cmds.length === 0) return Promise.resolve(null);
    return new Promise((resolve) => {
      this.endComposing();
      this.queue.push({ kind: 'batch', cmds, keep, done: (r) => resolve(r) });
      this.refreshPreview();
      this.pump();
    });
  }

  /** `tryBatch`가 돌려준 거절을 여느 거절처럼 알린다. */
  tell(e: BackendError): void {
    if (!this.disposed) this.onRejected(e);
  }

  /** 거절을 `onRejected`로 알리지 않고 부르는 쪽에 돌려줄 묶음(`tryBatch`). */
  private silent = new WeakSet<Intent>();

  /**
   * `applyBatch`와 같되 거절을 알리지 않고 돌려준다(표 명령: 오류 코드에 따라 화면 글귀로 바꾼다). 거절 뒤 정리(recover)는
   * 같다. 성공이면 `result`, 거절이면 `error`, 내려간 세션·빈 묶음은 둘 다 null. 따로 할 말이 없는 거절은 `tell`로 넘긴다. `keep`은 `applyBatch`와 같다.
   */
  tryBatch(cmds: EditCmd[], keep: Keep = false): Promise<{ result: EditResult | null; error: BackendError | null }> {
    if (this.shut || cmds.length === 0) return Promise.resolve({ result: null, error: null });
    return new Promise((resolve) => {
      this.endComposing();
      const i: Intent = { kind: 'batch', cmds, keep, done: (result, error) => resolve({ result, error }) };
      this.silent.add(i);
      this.queue.push(i);
      this.refreshPreview();
      this.pump();
    });
  }

  /**
   * 모양의 지금 값을 물을 범위: 선택이 있으면 문서 차례로 정렬한 선택, 없으면 커서(둘이 같다). 커서도 없으면 null.
   */
  formatRange(): { start: TextPos; end: TextPos } | null {
    const r = this.disposed ? null : this.selRange();
    if (r) return { start: r.from, end: r.to };
    const c = this.disposed ? null : this.caret;
    return c ? { start: c.pos, end: c.pos } : null;
  }

  /**
   * 모양 명령 하나(`FormatChars`·`FormatParas`·`ApplyStyle`)를 보낸다. 넘긴 `start`·`end`는 쓰지 않고 줄 차례의 범위로
   * 다시 맞춘다(`formatWith`). 모양 명령이 아니면 보내지 않고 null. 거절이면 `onRejected`로 알리고 null.
   */
  async format(cmd: EditCmd): Promise<EditResult | null> {
    if (cmd.kind !== 'FormatChars' && cmd.kind !== 'FormatParas' && cmd.kind !== 'ApplyStyle') return null;
    return (await this.formatWith(async () => ({ cmd })))?.result ?? null;
  }

  /**
   * 모양 명령(단축키·막대·글자 도구)을 누른 차례대로 실행한다. 의도 줄에 넣어, 먼저 온 의도가 모두 끝난 차례에
   * `build`가 그때의 범위와 다음 글 모양으로 명령을 만든다(지금 값 묻기도 그 안에서 한다). 그동안 뒤에 온 글쇠·누르기·
   * 다음 모양 명령은 줄에서 기다린다. 그래서 "굵게 → 곧바로 친 글"은 글자마다 굵고, 잇달아 누른 모양 명령은 각각 앞
   * 명령이 끝난 뒤의 선택에 들어가며, 굵게 뒤에 누른 자리는 굵게가 끝난 뒤에 옮겨 간다(낡은 선택에 입히지 않는다).
   *
   * 범위: 선택은 M2 규칙대로 한 그릇 안으로 자르고(`docSelect`) 문서 차례로 정렬하며, 없으면 커서 자리다. 만든 것이
   * - `pending`(선택 없는 글자 명령): 다음 글 모양에 쌓는다. 그 차례에 선택이 있으면 받지 않는다.
   * - `cmd`(모양 명령): 범위를 맞춰 보낸다(`own`이면 적은 범위 그대로, 커서는 옮기지 않는다). 모양은 글을 옮기지 않으므로 결과를 받아도 선택을 거두지 않는다: 다음 모양을
   *   이어 입힐 수 있고, 글자 도구가 닫혔다 다시 뜨지 않는다(커서 네모도 그대로 두어 도구가 움직이지 않는다). 크기·글꼴이
   *   바뀌어 선택 네모가 달라질 수 있어 선택 네모만 다시 묻는다.
   * - `error`: 보내지 않고 그대로 돌려준다(부르는 쪽이 알린다).
   * 내려간 세션·커서도 선택도 없음·`build`가 null이면 null. 고침이 거절되면 `onRejected`로 알리고 null.
   * `build`가 던진 오류는 그대로 던진다.
   */
  formatWith<S extends FormatStep>(
    build: (range: { start: TextPos; end: TextPos }, pending: CharProps | null) => Promise<S | null>,
  ): Promise<FormatOutcome<S> | null> {
    if (this.disposed) return Promise.resolve(null);
    return new Promise((resolve, reject) => {
      const done = (r: FormatOutcome | null, e?: unknown) => (e !== undefined ? reject(e) : resolve(r as FormatOutcome<S> | null));
      this.queue.push({ kind: 'format', build: build as FormatBuild, done });
      this.pump();
    });
  }

  /** 줄 차례가 온 모양 명령(`formatWith`). 이 요청이 날고 있는 동안 다른 의도는 실행되지 않는다. */
  private async formatTurn(i: Extract<Intent, { kind: 'format' }>): Promise<void> {
    // 내려간 뒤의 모양 명령은 버린다(화면에서 낸 것이라 그 화면이 없다).
    if (this.disposed) return i.done(null);
    if (this.draft) {
      this.onNote?.(ZONE_TEXT.notYet(this.draft.which));
      return i.done(null);
    }
    if (this.zoneKind === 'endnote') {
      this.onNote?.(ENDNOTE_TEXT.shape);
      return i.done(null);
    }
    const held = this.selection;
    let range: { from: TextPos; to: TextPos };
    let keep: Selection | null = null;
    if (held && !samePos(held.anchor, held.focus)) {
      let s: Selection;
      try {
        s = await this.backend.docSelect(this.docId, held.anchor, held.focus);
      } catch (e) {
        if (!this.disposed && e instanceof BackendError) this.onRejected(e);
        return i.done(null);
      }
      if (this.disposed) return i.done(null);
      range = comparePos(s.anchor, s.focus) <= 0 ? { from: s.anchor, to: s.focus } : { from: s.focus, to: s.anchor };
      if (!samePos(s.anchor, s.focus)) keep = samePos(s.anchor, held.anchor) && samePos(s.focus, held.focus) ? held : s;
    } else {
      if (!this.caret && this.composeAnchor === null) return i.done(null);
      const at = this.here();
      range = { from: at, to: at };
    }
    let step: FormatStep | null;
    try {
      step = await i.build({ start: range.from, end: range.to }, this.pending);
    } catch (e) {
      return i.done(null, e);
    }
    if (!step || this.disposed) return i.done(null);
    if ('error' in step) return i.done({ step, ok: false, result: null });
    if ('pending' in step) {
      // 선택 없이 낸 글자 명령: 문서에 보내지 않고 다음 글 모양으로 쌓는다(T15). 그 차례에 선택이 있으면 받지 않는다.
      if (keep || this.hasSelection) return i.done({ step, ok: false, result: null });
      this.pending = stackPending(this.pending, step.pending);
      return i.done({ step, ok: true, result: null });
    }
    const cmd = step.cmd;
    if (cmd.kind !== 'FormatChars' && cmd.kind !== 'FormatParas' && cmd.kind !== 'ApplyStyle' && cmd.kind !== 'PasteFormat' && cmd.kind !== 'SetBlockKind') return i.done({ step, ok: false, result: null });
    if (cmd.kind === 'ApplyStyle' && this.zoneKind) {
      this.onNote?.(refusedIn(this.zoneKind, 'style'));
      return i.done(null);
    }
    const cmds: EditCmd[] = step.own ? [cmd] : [cmd, ...(step.more ?? [])].map((c) => ({ ...c, start: range.from, end: range.to }) as EditCmd);
    const text = keep === held ? this.selectionText : null;
    this.hold = keep || step.own ? { cmds, sel: keep, text } : null;
    let r: EditResult;
    try {
      // 거절이면 던진다: pump가 거절 처리(recover + onRejected)를 마친 뒤 done(null)로 답한다.
      r = await this.send(cmds);
    } finally {
      if (this.hold?.cmds === cmds) this.hold = null;
    }
    const kept = this.selection;
    if (keep && !this.disposed && kept === keep) {
      try {
        const fresh = await this.backend.docSelect(this.docId, keep.anchor, keep.focus);
        if (!this.disposed && this.selection === kept) this.selection = fresh;
        if (text === null && this.selection === fresh) {
          const t = await this.backend.docText(this.docId, range.from, range.to);
          if (!this.disposed && this.selection === fresh) this.selectionText = new TextEncoder().encode(t).length > SELECTION_TEXT_MAX ? null : t;
        }
      } catch {
        // 네모를 다시 얻지 못하면 앞 네모를 그대로 둔다(모양은 이미 들어갔다).
      }
    }
    i.done({ step, ok: true, result: r });
  }

  /** `bitgeul:intent:<n>`, 다음 그리기 뒤 `bitgeul:overlay:<n>`(덧그림에 미리 보이는 글이 그려진 때). */
  private markIntent(): void {
    // 개발 빌드에서만 남긴다: 제품 빌드에서 오래 쓰면 표지가 끝없이 쌓인다(번호가 0에 머물러 아래 표지들도 남지 않는다).
    if (!import.meta.env.DEV) return;
    const n = ++this.markSeq;
    performance.mark(`bitgeul:intent:${n}`);
    requestAnimationFrame(() => performance.mark(`bitgeul:overlay:${n}`));
  }

  /**
   * 커서를 글 자리 `pos`에 놓고 선택을 거둔다(그림 고르기를 Esc로 풀 때: 그림의 글 자리로, 표 칸 Tab 따위). 줄 차례에
   * 돈다: 먼저 온 의도가 끝난 뒤에 옮기고, 뒤에 온 의도는 옮긴 자리에서 돈다. `pos`가 함수면 그 차례의 커서로 자리를
   * 정한다(null이면 그대로). 묻기가 실패하면 그대로 둔다. `still`이면 커서가 화면 밖이어도 화면을 넘기지 않는다. `after`는
   * `Caret.after`다.
   */
  caretAt(pos: TextPos | ((here: TextPos | null) => TextPos | null), zone?: CaretZone, still = false, after?: number): Promise<void> {
    if (this.disposed) return Promise.resolve();
    // 줄 차례에 옮긴다: 앞서 온 의도(친 글)가 끝난 뒤에 옮기고, 옮기는 동안 뒤에 친 글은 옮긴 자리에 들어간다
    // (표 칸 Tab 바로 뒤에 친 글이 앞 칸에 들어가던 것을 막는다).
    return new Promise((done) => {
      this.queue.push({ kind: 'goto', pos, zone, still, after, done });
      this.pump();
    });
  }

  /** `start`부터 `end`까지 고르고 커서를 끝에 둔다. `caretAt`처럼 줄 차례에 돈다. `after`는 `start`의 것이다(`Caret.after`). */
  pick(start: TextPos, end: TextPos, after?: number): Promise<void> {
    if (this.disposed) return Promise.resolve();
    return new Promise((done) => {
      this.queue.push({ kind: 'goto', pos: start, upTo: end, after, done });
      this.pump();
    });
  }

  /**
   * 제 차례의 일(표 글쇠 따위). 줄 차례가 오면 그때의 커서로 `ready`를 기다린 뒤(그동안 뒤에 온 글쇠·글은 줄에서 기다린다)
   * `act`를 부른다. `act`가 넣은 의도(`caretAt`·`tryBatch` 따위)는 뒤에 온 의도보다 먼저, 넣은 차례대로 돈다(`act` 안에서
   * 그것들을 기다리면 안 된다: 이 일이 끝나야 돈다). `ready`가 실패하거나 세션이 내려가면 `act`는 부르지 않는다. `through`면
   * 내려가도 끝까지 간다: `drained`도 그것까지 기다리므로 `ready`는 핵심부의 답만 기다려야 한다. `moves`면 커서를 옮기는 일이라,
   * 뒤에 친 글은 끝난 뒤 옮긴 자리에서 보인다. `keeps`면 다음 글 모양을 풀지 않는다: 옮길지 탭 글자를 넣을지 물어봐야 아는 글쇠다. 옮기면
   * `act`가 넣는 의도가 푼다.
   * 이 일이 끝나면(버려져도) 풀린다.
   */
  inTurn(ready: (here: TextPos | null) => Promise<unknown>, act: (here: TextPos | null) => void, { through = false, moves = false, keeps = false } = {}): Promise<void> {
    if (this.shut) return Promise.resolve();
    return new Promise((done) => {
      this.queue.push({ kind: 'turn', ready, act, through, moves, keeps, done });
      this.pump();
    });
  }

  /**
   * 누른 점에 무엇이 있는지 제 차례에 묻고 `act`에 넘긴다. `act`는 커서를 놓거나(`place`) 다른 일을 한다. 뒤에 친 글은 누르기 뒤에 친
   * 글처럼 그 일을 기다리고, 뒤의 누르기는 그 뒤에 선다. `act`를 불렀든 버려졌든 끝나면 풀린다.
   */
  pressTurn(page: number, x: number, y: number, act: (hit: Caret | null) => void): Promise<void> {
    if (this.shut) return Promise.resolve();
    let hit: Caret | null = null;
    return new Promise((done) => {
      this.queue.push({ kind: 'turn', ready: async () => (hit = await this.peek(page, x, y)), act: () => act(hit), lands: true, done });
      this.pump();
    });
  }

  /**
   * 커서를 옮기지 않고 그 점의 자리만 묻는다. `inTurn`의 `ready` 안에서 부른다. 점을 물으면 핵심부가 들어와 있는 머리말의 쪽을 잊어
   * 다음 고침 뒤에 첫 쪽의 머리말로 튀므로, 들어와 있었으면 그 쪽을 다시 알린다.
   */
  async peek(page: number, x: number, y: number): Promise<Caret | null> {
    const [which, from] = [this.zone?.which, this.zonePage];
    const hit = await this.backend.docHit(this.docId, page, x, y).catch(() => null);
    if (which && from !== null) await this.backend.docZone(this.docId, from, which).catch(() => null);
    return hit;
  }

  /** 머리말·꼬리말에 놓인 표의 칸 `here`의 다음(1)·앞(-1) 칸의 처음. 그런 칸이 없으면 null. 핵심부에 있는지만 묻는다. */
  async marginCellBeside(here: TextPos, dir: 1 | -1): Promise<TextPos | null> {
    const own = here.cell[1];
    if (!own || own.cell + dir < 0) return null;
    const to: TextPos = { ...here, offset: 0, cell: [here.cell[0], { ...own, cell: own.cell + dir, para: 0 }] };
    return this.backend.docCaret(this.docId, to).then(() => to, () => null);
  }

  /** 줄이 비고 날고 있는 요청이 없을 때 풀린다. */
  idle(): Promise<void> {
    if (!this.running && this.queue.size === 0) return Promise.resolve();
    return new Promise((r) => this.idleWaiters.push(r));
  }

  /**
   * 문서 보기를 내릴 때. 이후 새 의도는 받지 않지만, 줄에 남은 고침과 조합 중이던 글(확정으로, settle()과 같은 결과)은
   * 끝까지 보낸다. 화면 상태와 콜백은 더 바꾸지 않는다. 다 보내는 것은 `drained(docId)`로 기다린다.
   */
  dispose(): void {
    if (this.disposed) return;
    // 조합 중 글: 줄 끝의 조합 갱신을 확정 글로 바꾼다(IntentQueue.push가 끝의 compose를 버린다). 칸이 이미 없어졌어도
    // 핵심부 문서에는 글이 남는다. 늦게 온 compositionend는 아래 disposed 때문에 받지 않으므로 두 번 들어가지 않는다.
    // 다음 글 모양은 제 차례에 싣는다(resolve).
    if (this.composing !== '') this.queue.push({ kind: 'type', text: this.composing });
    // 만든 머리말이 비었으면 남은 글까지 넣은 뒤에 치운다.
    if (this.made || this.draft) this.queue.push({ kind: 'tidy', done: () => {} });
    this.ghostCaret = this.caret;
    this.ghostSel = this.selection;
    this.ghostDraft = this.draft;
    this.disposed = true;
    this.markGone();
    track(this.docId, this.idle());
    this.pump();
  }

  /** 쪽 그림이 그려지면 불린다. 그 수정 번호까지 들어간 글은 미리 보이기에서 뺀다. */
  setPaperRevision(page: number, rev: number): void {
    if (this.disposed) return;
    if ((this.paperRev.get(page) ?? -1) >= rev) return;
    this.paperRev.set(page, rev);
    // `bitgeul:paper:<n>`: 그 글이 든 수정 번호의 커서 쪽 그림이 붙은 때.
    while (this.markRevs.length > 0 && this.markRevs[0].rev <= rev && (this.markRevs[0].page ?? page) === page) {
      const { upto } = this.markRevs.shift()!;
      while (this.markPainted < upto) performance.mark(`bitgeul:paper:${++this.markPainted}`);
    }
    this.refreshPreview();
  }

  private painted(rect: CaretRect | null, rev: number): boolean {
    const page = rect?.page ?? this.caret?.rect?.page ?? 0;
    return (this.paperRev.get(page) ?? -1) >= rev;
  }

  private refreshPreview(): void {
    if (this.disposed) return;
    if (this.behind.length > 0) this.behind = this.behind.map((r) => this.unpainted(r)).filter((r) => r.pieces.length > 0);
    while (this.pieces.length > 0 && this.painted(this.pieces[0].after, this.pieces[0].rev)) {
      this.base = this.pieces.shift()!.after;
    }
    let composeText = this.queue.adrift ? '' : this.composing;
    const shown = this.slotShown;
    if (composeText !== '' && shown && shown.text === composeText && this.painted(shown.after, shown.rev)) composeText = '';
    const text = this.pieces.map((p) => p.text).join('') + this.queue.pendingText() + composeText;
    if (text === '') this.base = null;
    // 커서가 놓이기를 기다리던 글이다: 이제 놓인 자리에서 보인다.
    else if (this.pieces.length === 0) this.base ??= this.slotFilled ? this.composeAnchorRect : this.caretRect;
    this.preview = text;
  }

  /** 떠난 자리의 글에서, 그 글이 보이는 쪽이 새로 그려진 것을 뺀다(글 뒤 커서의 쪽은 지우기로 없어졌을 수 있다). */
  private unpainted(run: LeftRun): LeftRun {
    let { at, pieces } = run;
    while (pieces.length > 0 && this.painted(at, pieces[0].rev)) {
      at = pieces[0].after ?? at;
      pieces = pieces.slice(1);
    }
    return { at, pieces };
  }

  /**
   * 끝난 의도가 커서를 미리 보이는 글의 끝이 아닌 곳에 두었으면, 이어 친 글은 그 커서에서 새로 시작한다. 앞의 글은 제자리에 두고
   * 그려지기를 기다린다. 한데 이어 두면 새 글과 커서가 옛 자리에 붙들리고, 떠난 쪽이 화면 밖이면 그려지지 않아 끝내 풀리지 않는다.
   */
  private rebase(): void {
    const at = this.caretRect;
    if (this.slotFilled || !at || !this.base) return;
    if (sameSpot(this.pieces.length > 0 ? this.pieces[this.pieces.length - 1].after : this.base, at)) return;
    if (this.pieces.length > 0) this.behind = [...this.behind, { at: this.base, pieces: this.pieces }];
    this.pieces = [];
    this.base = at;
  }

  private pump(): void {
    if (this.running || this.gate) return;
    const i = this.queue.take();
    if (!i) {
      this.flushIdle();
      return;
    }
    this.running = true;
    void this.resolve(i)
      .then(() => this.syncZone())
      .catch(async (e: unknown) => {
        let err = e instanceof BackendError ? e : new BackendError({ code: 'ENGINE_GONE', message: '문서 처리기가 멈췄습니다. 문서를 닫았다가 다시 열어 주세요.' });
        try {
          err = await this.fail(i, err);
        } finally {
          if (i.kind === 'batch') i.done(null, err);
          else if (i.kind === 'format') i.done(null);
          else if (i.kind === 'pageBreak') i.done?.(false);
          else if (i.kind === 'zoneTool' || i.kind === 'note') i.done(false);
          else if (i.kind === 'memo' || i.kind === 'memoChange' || i.kind === 'anchor') i.done('failed');
        }
      })
      .finally(() => {
        this.queue.done();
        this.running = false;
        if (i.kind !== 'compose') this.rebase(); // 조합 중인 글은 시작한 자리에서 보인다
        this.refreshPreview();
        // 미리 보이는 글이 없으면 덧그림이 `caret`을 바로 읽어 이미 따라갔다.
        if (this.wentTo && this.preview !== '') this.moves++;
        this.wentTo = false;
        this.pump();
      });
  }

  /** 요청이 실패했을 때의 뒷정리(거절이면 recover + onRejected). 부르는 쪽에 돌려줄 오류를 준다: 누름틀 안에서 나누다 막혔으면 그 까닭을 말한다. */
  private async fail(i: Intent, err: BackendError): Promise<BackendError> {
    if (this.disposed) {
      // 내려간 뒤: 알리지 않는다. 문서가 닫혔거나 엔진이 죽었으면 남은 줄을 버리고 끝낸다. 거절이면 조합 칸만 비우고 잇는다.
      if (FATAL.has(err.code)) this.queue.clear();
      else await this.leaveSlot().catch(() => this.clearSlot());
      return err;
    }
    // 치명 오류와, 문서를 고치지 않는 길(커서 옮기기·누르기)의 실패는 지금처럼 error에 남긴다.
    if (FATAL.has(err.code) || NAVIGATION.has(i.kind)) {
      // 들어가 있던 머리말이 없어졌다(되돌리기 따위): 조용히 본문으로 나온다.
      if (!FATAL.has(err.code) && this.caret?.zone && (await this.toBody().then(() => true, () => false))) return err;
      this.error = err;
      return err;
    }
    // 뒤늦은 넣기의 거절: 커서·선택·조합은 건드리지 않았으므로 맞출 것이 없다.
    if (i.kind === 'batch' && i.stay) {
      if (err.code !== PICTURE_ONLY) this.onRejected(err);
      return err;
    }
    const why = err.code === 'PART_LOCKED' && !this.selRange() ? this.splitting(i) : null;
    // 용지는 글을 건드리지 않는다: 거절돼도 커서·선택은 맞는 자리에 그대로 있다.
    const inSlot = (!onlyPage(i) || this.slotFilled) && (await this.recover(err.code === 'BAD_POSITION'));
    if (why && inSlot) err = new BackendError({ code: err.code, message: SLOT_TEXT.noSplit[why] });
    if (!this.disposed && !this.silent.has(i)) this.onRejected(err);
    return err;
  }

  /** 커서 자리에서 문단을 나누는 의도이면 그 종류. */
  private splitting(i: Intent): keyof typeof SLOT_TEXT.noSplit | null {
    if (i.kind === 'pageBreak' || (i.kind === 'enter' && !i.soft)) return i.kind;
    const here = this.caret?.pos;
    return i.kind === 'batch' && here && i.cmds.some((c) => c.kind === 'TableCreate' && samePos(c.at, here)) ? 'table' : null;
  }

  /**
   * 거절 뒤: 문서는 그대로다. 미리 보이던 글·조합 칸을 치우고(핵심부 칸에 임시 글이 있으면 비운다)
   * 커서 사각형을 문서에 다시 묻고 선택을 거둔다(커서는 선택의 focus 자리). 여기서 난 오류는 삼킨다(다음 요청이 다시 알린다).
   * `misplaced`(자리가 틀려 거절됐다)면 각주 번호의 뒤라는 것도 잊는다: 그것이 틀렸으면 다음 글도 같은 까닭으로 거절된다.
   * 커서가 누름틀 안이면 true.
   */
  private async recover(misplaced: boolean): Promise<boolean> {
    // 커서를 다시 맞추므로(선택도 거둔다) 다음 글 모양도 푼다.
    this.pending = null;
    this.pieces = [];
    this.behind = [];
    // 거절된 고침 뒤에 시작해 아직 줄에 있는 조합은 그대로 이어진다.
    if (!this.queue.composes) this.composing = '';
    this.base = null;
    try {
      if (this.slotFilled && this.composeAnchor) {
        const r = await this.backend.docCompose(this.docId, this.composeAnchor, '', this.composeAfter);
        this.clearSlot();
        if (!this.disposed) this.applyResult(r, false);
      }
    } catch {
      // 칸 비우기도 실패: 다음 편집이 칸을 비운다.
    }
    this.clearSlot();
    if (this.disposed) return false;
    let inSlot = false;
    try {
      const pos = this.caret?.pos ?? DOC_START;
      const after = misplaced ? undefined : this.caret?.after;
      const at = await this.backend.docCaret(this.docId, pos, after);
      if (this.disposed) return false;
      inSlot = at?.slot === true;
      this.caret = this.caretFrom(pos, at, undefined, after);
      // 선택은 거둔다: 남겨 두면 다음 글쇠가 같은 지우기를 다시 보내 또 거절된다. 커서는 선택의 focus 자리.
      this.setSelection(null);
    } catch {
      // 지금 커서 자리가 문서에 맞지 않다: 머리말이었으면 들어오기 전 본문 자리로, 아니면 문서 처음으로.
      try {
        await this.toBody(this.caret?.zone ? this.back : null);
      } catch {
        // 그대로 둔다.
      }
    }
    this.preferredX = null;
    return inSlot;
  }

  /**
   * 핵심부가 준 네모로 만든 커서. `zone`을 따로 주지 않으면 네모에 붙은 것(`docCaret`의 답)이고, 네모가 없어 모르면 같은 글
   * 목록이나 같은 머리말의 앞 커서를 따른다. `after`는 `Caret.after`다.
   */
  private caretFrom(pos: TextPos, at: CaretAt | null, zone: CaretZone | undefined = at?.zone, after?: number): Caret {
    const had = this.caret;
    const near = !!had && (sameList(had.pos, pos) || (had.zone !== undefined && had.zone !== 'footnote' && had.zone !== 'endnote' && sameMargin(had.pos, pos)));
    if (!at && !zone && near) zone = had.zone;
    const rect = at && { page: at.page, x: at.x, y: at.y, height: at.height };
    return { pos, rect, ...(zone ? { zone } : {}), ...(after === undefined ? {} : { after }) };
  }

  /**
   * 본문 자리 `pos`의 커서. 그 자리가 없거나 주지 않으면 문서 처음. `after`는 `Caret.after`다.
   */
  private async bodyCaret(pos: TextPos | null, after = pos === this.back ? this.backAfter : undefined): Promise<Caret> {
    if (pos) {
      const at = await this.backend.docCaret(this.docId, pos, after).catch(() => undefined);
      if (at !== undefined && !at?.zone) return this.caretFrom(pos, at, undefined, after);
    }
    const m = await this.backend.docMove(this.docId, DOC_START, 'docStart', null);
    return { pos: m.pos, rect: m.rect };
  }

  /** 본문 자리 `pos`에 커서를 놓는다(머리말·각주·미주·글상자에서 나오기). */
  private async toBody(pos: TextPos | null = this.back): Promise<void> {
    const c = await this.bodyCaret(pos);
    if (this.disposed) return;
    this.preferredX = null;
    if (this.caret?.zone) this.returned = c;
    this.caret = c;
    this.setSelection(null);
  }

  /**
   * 의도 하나가 끝날 때마다: 본문이면 그 자리를 돌아올 곳으로 기억하고, 되돌리기 따위로 머리말에 들어섰으면 그 머리말을 묻는다.
   * 물어도 그 머리말이 아니면 본문으로 나온다.
   */
  private async syncZone(): Promise<void> {
    if (this.disposed) return;
    await this.sweepLeft();
    const { stale } = this;
    this.stale = false;
    const d = this.draft;
    if (d && stale) {
      const z = await this.backend.docZone(this.docId, d.page, d.which).catch(() => null);
      if (this.disposed || this.draft !== d) return;
      this.draft = z && !z.exists && z.canMake ? z : null;
    }
    const c = this.caret;
    if (this.disposed || !c) return;
    const which = c.zone;
    if (which === 'footnote' || which === 'endnote' || which === 'textBox') return this.syncAttached(c, stale);
    this.note = null;
    this.noteShut = null;
    if (which === undefined) {
      this.zoneInfo = null;
      this.back = c.pos;
      this.backAfter = c.after;
      return;
    }
    const mine = (z: ZoneInfo | null) => !!z?.caret && z.which === which && sameMargin(z.caret.pos, c.pos);
    if (!stale && mine(this.zoneInfo)) return;
    const z = await this.backend.docZone(this.docId, this.zonePage ?? c.rect?.page ?? 0, which).catch(() => null);
    if (this.disposed || this.caret !== c) return;
    if (!z || !mine(z)) return this.toBody();
    this.zoneInfo = z;
    if (this.made?.both) this.made.split = !!z.oddEven;
  }

  /** 각주나 미주, 글상자에 막 들어섰으면 나올 자리를 묻는다: 그것이 달린 문단(본문이나 칸)에서 거기까지 고르면 핵심부가 달린 자리에서 자른다. */
  private async syncAttached(c: Caret, stale: boolean): Promise<void> {
    this.zoneInfo = null;
    if (!stale && this.note && sameList(this.note, c.pos)) return;
    // 글상자는 본문이나 표 칸에 달렸고 그 안에 표가 있기도 하다. 길만 보고는 가를 수 없어, 안쪽 그릇부터 물어 글상자의 밖인 첫 것이 달린 문단이다.
    const hosts = c.zone === 'textBox' ? c.pos.cell.map((_, i) => ({ ...c.pos, offset: 0, cell: c.pos.cell.slice(0, i) })).reverse() : [noteHost(c.pos)];
    let host = hosts[0];
    let s: Selection | null = null;
    for (host of hosts) {
      s = await this.backend.docSelect(this.docId, host, c.pos).catch(() => null);
      if (this.disposed || this.caret !== c) return;
      if (s && s.zone !== 'textBox') break;
    }
    this.note = c.pos;
    if (c.zone === 'textBox') this.box = { section: host.section, para: host.para, cell: host.cell, control: c.pos.cell[host.cell.length].control };
    this.back = s?.focus ?? host;
    this.backAfter = c.zone === 'footnote' || c.zone === 'endnote' ? c.pos.cell[c.pos.cell.length - 1].control : undefined;
    this.noteShut = null;
  }

  /** 들어가 있는 각주나 미주를 지울 수 있는지 물어 `noteShut`에 둔다. 단추와 막대의 줄을 보일 때 부른다: 들어갈 때마다 묻지는 않는다. */
  async askNoteShut(): Promise<void> {
    const { note, back } = this;
    const zone = this.caret?.zone;
    if (!note || !back || this.disposed || (zone !== 'footnote' && zone !== 'endnote')) return;
    const why = await this.whyKept(zone, back, note);
    if (this.note === note) this.noteShut = why;
  }

  /** `at`의 문단(본문이나 칸)에 각주와 미주를 넣거나 지울 수 없는 까닭. 할 수 있거나 못 물으면 null(명령이 답한다). */
  private whyNot(at: TextPos): Promise<{ footnote: NoNote | null; endnote: NoEndnote | null }> {
    return this.backend.docFormat(this.docId, at, at).then(
      (f) => ({ footnote: f.noNote ?? null, endnote: f.noEndnote ?? null }),
      () => ({ footnote: null, endnote: null }),
    );
  }

  /** 번호가 `host`의 문단에 달린 각주나 미주를 지울 수 없는 까닭. 미주는 그 안(`inside`)에서 한 번 더 묻는다: 지우면 안의 그림이 잠긴 그림의 번호를 당길 수 있다. */
  private async whyKept(kind: NoteKind, host: TextPos, inside: TextPos): Promise<NoEndnote | null> {
    const why = (await this.whyNot(host))[kind];
    return why ?? (kind === 'endnote' ? (await this.whyNot(inside)).endnote : null);
  }

  /** 그 쪽의 머리말(꼬리말)에 들어간다. 없으면 만들기 전 모습으로 선다. 들어가지 못하면 있던 자리 그대로다. */
  private async enter(page: number, which: MarginKind, at?: { x: number; y: number }): Promise<ZoneEntry> {
    const z = await this.backend.docZone(this.docId, page, which, at);
    if (this.disposed) return 'failed';
    if (!z.caret && (z.exists || !z.canMake)) return z.exists ? 'inTable' : 'none';
    // 있는 머리말에서 없는 곳으로 옮기면 커서는 본문에 둔다.
    const body = !z.caret && this.caret?.zone ? await this.bodyCaret(this.back) : null;
    if (this.disposed) return 'failed';
    this.preferredX = null;
    this.setSelection(null);
    if (z.caret) {
      this.draft = null;
      this.zoneInfo = z;
      this.moved();
      this.caret = z.caret;
      return 'in';
    }
    if (body) this.caret = this.returned = body;
    this.draft = z;
    return 'draft';
  }

  /** 여백의 그 점이 글상자면 그 안에 커서를 놓는다. */
  private async intoBox(page: number, at: { x: number; y: number }): Promise<boolean> {
    const hit = await this.backend.docHit(this.docId, page, at.x, at.y).catch(() => null);
    if (this.disposed || hit?.zone !== 'textBox') return false;
    this.draft = null;
    this.preferredX = null;
    this.moved();
    this.caret = this.placed = hit;
    this.setSelection(null);
    return true;
  }

  /** 만들기 전 모습에서 본문으로 나온다. 커서는 들어오기 전 그대로다. */
  private leaveDraft(): void {
    this.draft = null;
    this.returned = this.caret;
  }

  /** 만들기·정리·쪽 번호 넣기를 보내고, 답이 늦으면 띠에 알린다. 그동안 친 글은 줄에서 기다린다. */
  private async arrange(cmds: EditCmd[]): Promise<EditResult> {
    const timer = setTimeout(() => (this.zoneSlow = true), ZONE_SLOW_MS);
    try {
      return await this.backend.docEdit(this.docId, cmds);
    } finally {
      clearTimeout(timer);
      this.zoneSlow = false;
    }
  }

  /**
   * 아직 없는 머리말(꼬리말)을 만들고 커서를 그 처음에 놓는다. 핵심부가 거절하면 까닭을 알리고 본문의 원래 자리로 나온다: 그 자리에
   * 치던 글은 모두 버린다(본문에 새지 않게). 만들었으면 true.
   */
  private async make(d: ZoneInfo): Promise<boolean> {
    let r: EditResult;
    try {
      r = await this.arrange([{ kind: 'MakeZone', page: d.page, which: d.which }]);
    } catch (e) {
      if (!(e instanceof BackendError) || FATAL.has(e.code)) throw e;
      this.queue.dropInput();
      this.ghostDraft = null;
      if (this.disposed) return false;
      this.deaf = this.composing !== '';
      this.composing = '';
      this.leaveDraft();
      this.queue.done();
      this.refreshPreview();
      if (e.code === 'PART_LOCKED' || e.code === 'ZONE_UNSUPPORTED') this.onNote?.(ZONE_TEXT.none(d.which));
      else this.onRejected(e);
      return false;
    }
    this.slide(r);
    const m: Made = (this.made = { which: d.which, at: r.caret.pos, edits: 0, both: false, split: false });
    this.vanished = null;
    this.ghostDraft = null;
    // 띠가 깜빡이지 않게 상태를 먼저 받아 두고 한 번에 놓는다.
    const z = this.disposed ? null : await this.backend.docZone(this.docId, d.page, d.which).catch(() => null);
    this.applyResult(z?.caret ? { ...r, caret: z.caret } : r, true);
    if (this.disposed) return true;
    if (z?.caret) this.zoneInfo = z;
    m.both = z?.apply === 'both';
    this.base = this.caretRect;
    return true;
  }

  /** 글도 필드도 없이 빈 문단뿐인가. */
  private async hollow(at: TextPos): Promise<boolean> {
    for (let here = at; ; ) {
      const { pos } = await this.backend.docMove(this.docId, here, 'right', null);
      if (pos.offset > 0) return false;
      if (samePos(pos, here)) return true;
      here = pos;
    }
  }

  /** 만든 것이 비었으면 치운다. 비지 않았거나 못 치웠으면 null(저장도 나가기도 막지 않는다). */
  private async sweep(m: Made): Promise<EditResult | null> {
    try {
      const spots = madeSpots(m);
      for (const at of spots) if (!(await this.hollow(at))) return null;
      let r: EditResult | null = null;
      if (m.edits === 0) this.slide((r = await this.backend.docUndo(this.docId)));
      else for (const at of spots.reverse()) this.slide((r = await this.backend.docEdit(this.docId, [{ kind: 'DropZone', at }])));
      if (r) this.lose(m, m.edits === 0 ? 'redo' : 'undo');
      return r;
    } catch {
      return null;
    }
  }

  /** 만든 것이 문서에서 사라졌다. `back`: 무엇을 하면 돌아오는가. */
  private lose(m: Made, back: 'undo' | 'redo', pair = false): void {
    this.made = null;
    this.vanished = { made: m, back, pair };
  }

  /** 커서가 만든 것 밖으로 나갔으면, 비었을 때 치운다. 커서는 옮겨 간 자리에 그대로 둔다. */
  private async sweepLeft(): Promise<void> {
    const m = this.made;
    const left = this.caret;
    if (!m || (left && left.zone === m.which && madeSpots({ ...m, split: m.both }).some((at) => sameList({ ...at, cell: [{ ...at.cell[0], para: 0 }] }, left.pos)))) return;
    this.made = null;
    const r = await this.sweep(m);
    if (!r || this.disposed) return;
    this.stale = true;
    // 치우며 순번이 당겨졌을 수 있다(`slide`).
    const c = this.caret;
    let now = c;
    if (c) {
      now = await this.backend.docCaret(this.docId, c.pos).then((at) => this.caretFrom(c.pos, at, c.zone, c.after), () => c);
      if (this.disposed) return;
    }
    if (this.caret === c) {
      if (this.returned === c) this.returned = now;
      this.caret = now;
    }
    this.revision = r.revision;
    this.onRevision(r.revision, r.pageCount, true);
  }

  /** 저장·내려가기 앞: 만든 것이 비었으면 치우고, 화면이 살아 있으면 그 자리에 만들기 전 모습으로 머문다. */
  private async tidyUp(): Promise<void> {
    const m = this.made;
    const page = this.zonePage;
    if (!m) return;
    await this.leaveSlot();
    const r = await this.sweep(m);
    if (!r || this.disposed) return;
    const caret = await this.bodyCaret(this.back);
    const z = page === null ? null : await this.backend.docZone(this.docId, page, m.which).catch(() => null);
    this.applyResult({ ...r, keepCaret: undefined, caret }, true);
    this.returned = this.caret;
    if (!this.disposed && z && !z.exists && z.canMake) this.draft = z;
  }

  /** 띠의 단추 하나(`zoneTool`). 거절되면 커서·선택·띠를 그대로 두고 까닭만 알린다. */
  private async runTool(tool: ZoneToolId): Promise<boolean> {
    // 내려간 뒤의 단추는 버린다(모양 명령과 같다).
    if (this.disposed) return false;
    await this.leaveSlot();
    const z = this.zone;
    const c = this.caret;
    const on = z && zoneTools(z).find((t) => t.id === tool && t.why === null);
    if (this.disposed || !z || !on || !c) return false;
    try {
      if (tool === 'page' || tool === 'pages') {
        const sel = this.selRange();
        const at = sel?.from ?? this.here();
        await this.edit([...(sel ? [{ kind: 'DeleteRange' as const, from: sel.from, to: sel.to }] : []), { kind: 'InsertZoneField', at, field: tool }]);
        return true;
      }
      // 표 칸에 있어도 정리하는 것은 머리말이다.
      const at: TextPos = c.pos.cell.length > 1 ? { ...c.pos, offset: 0, cell: [c.pos.cell[0]] } : c.pos;
      const cmd: EditCmd =
        tool === 'drop' ? { kind: 'DropZone', at }
        : tool === 'oddEven' ? { kind: 'SplitOddEven', at, on: !on.pressed }
        : { kind: 'HideOnFirst', section: z.section, which: z.which, on: !on.pressed };
      const page = this.zonePage ?? z.page;
      const r = await this.arrange([cmd]);
      this.slide(r);
      await this.arranged(cmd, r, z, page, c);
      return true;
    } catch (e) {
      if (!(e instanceof BackendError) || FATAL.has(e.code)) throw e;
      if (this.disposed) return false;
      if (e.code === 'ZONE_UNSUPPORTED' && tool === 'oddEven' && !on.pressed) this.onNote?.(ZONE_TEXT.noSplit(z.which));
      else if (e.code === 'PART_LOCKED' || e.code === 'ZONE_UNSUPPORTED') this.onNote?.(ZONE_TEXT.cannot[tool](z.which));
      else this.onRejected(e);
      return false;
    }
  }

  /** 정리한 뒤: 지웠으면 들어오기 전 본문 자리로, 아니면 보던 쪽의 것 안 같은 글자에 선다. 화면은 넘기지 않는다(`returned`). */
  private async arranged(cmd: EditCmd, r: EditResult, z: ZoneInfo, page: number, c: Caret): Promise<void> {
    const m = this.made;
    // 둘을 더한다: 첫 입력이 아니므로 되돌릴 때 만들기까지 이어 되돌리지 않는다(`turnBack`).
    if (m) m.edits += 2;
    if (cmd.kind === 'DropZone') {
      if (m && !m.split) this.lose(m, 'undo');
      else if (m) m.split = false;
      const caret = await this.bodyCaret(this.back);
      this.applyResult({ ...r, keepCaret: undefined, caret }, true);
      this.returned = this.caret;
      return;
    }
    if (cmd.kind === 'SplitOddEven' && m) m.split = cmd.on;
    const s = this.hasSelection ? this.selection : null;
    const text = this.selectionText;
    const fresh = await this.backend.docZone(this.docId, page, z.which).catch(() => null);
    const control = fresh?.caret?.pos.cell[0].control;
    let caret: Caret | null = null;
    let sel: Selection | null = null;
    if (control !== undefined) {
      const move = (p: TextPos): TextPos => ({ ...p, para: fresh!.caret!.pos.para, cell: [{ ...p.cell[0], control }, ...p.cell.slice(1)] });
      const pos = move(c.pos);
      caret = await this.backend.docCaret(this.docId, pos).then((at) => this.caretFrom(pos, at, z.which), () => null);
      sel = s && (await this.backend.docSelect(this.docId, move(s.anchor), move(s.focus)).catch(() => null));
    }
    if (caret) this.zoneInfo = fresh;
    this.applyResult({ ...r, keepCaret: undefined, caret: caret ?? r.caret }, true);
    if (this.disposed) return;
    this.returned = this.caret;
    if (!sel) return;
    this.selection = sel;
    this.selectionText = text;
  }

  /**
   * 되돌리기·다시 하기 하나. 이번에 만든 것이 함께 사라졌으면 커서를 들어오기 전 본문 자리에 놓는다. 만든 뒤의 첫 입력이 글이
   * 아니면(Enter·필드·여러 줄 붙여넣기) 핵심부가 따로 적으므로 여기서 이어 되돌린다: 사용자에게는 언제나 한 번이다.
   */
  private async turnBack(kind: 'undo' | 'redo'): Promise<EditResult | null> {
    this.head = null;
    // 돌아올 머리말의 자리는 돌아온 뒤의 자리다: 밀리기 전 것을 쓴다.
    const v = this.vanished;
    const at = this.spot();
    const step = async () => {
      const r = await (kind === 'undo' ? this.backend.docUndo(this.docId, at) : this.backend.docRedo(this.docId, at));
      if (r) this.slide(r);
      return r;
    };
    let r = await step();
    this.stale = true;
    if (!r) return null;
    for (const f of this.followers) f.pos = null;
    if (!r.keepCaret && !this.disposed) this.onTurned?.();
    const m = this.made;
    if (m) {
      const pair = kind === 'undo' && m.edits === 1 && !r.keepCaret && r.caret.zone === m.which;
      if (pair) r = (await step()) ?? r;
      if (r.keepCaret || r.caret.zone) m.edits++;
      else {
        this.lose(m, kind === 'undo' ? 'redo' : 'undo', pair);
        r = { ...r, caret: await this.bodyCaret(this.back) };
      }
      return r;
    }
    if (v?.back === kind && !r.keepCaret && r.caret.zone === v.made.which) {
      if (v.pair) r = (await step()) ?? r;
      this.vanished = null;
      this.made = kind === 'undo' ? { ...v.made, edits: v.made.edits + 1 } : v.made;
    }
    return r;
  }

  /**
   * 머리말 안에서 누르기·끌기: `docHit`은 여백을 모르므로 `docZone`에 좌표를 줘 자리를 얻는다. 넓히기는 들어온 쪽의 머리말
   * 상자 안으로 자른다(본문이나 다른 쪽까지 끌어도 그 안에 머문다). 누른 쪽에 머리말이 없으면 그대로 둔다.
   */
  private async placeInZone(z: ZoneInfo, i: Extract<Intent, { kind: 'place' | 'extendTo' }>, extend: boolean): Promise<void> {
    const r = z.rect;
    const page = extend ? (this.zonePage ?? z.page) : i.page;
    const beyond = i.kind === 'place' && i.zone === z.which ? 0 : i.page - page;
    const at = extend
      ? { x: clamp(i.x, r.x, r.x + r.width), y: beyond > 0 ? r.y + r.height : beyond < 0 ? r.y : clamp(i.y, r.y, r.y + r.height) }
      : { x: i.x, y: i.y };
    const to = await this.backend.docZone(this.docId, page, z.which, at);
    if (this.disposed) return;
    if (!to.caret) return !extend && !to.exists && to.canMake ? void (await this.enter(page, z.which)) : undefined;
    this.preferredX = null;
    if (extend) return this.selectTo(this.selection?.anchor ?? this.caret?.pos ?? to.caret.pos, to.caret);
    this.zoneInfo = to;
    this.moved();
    this.caret = to.caret;
    this.setSelection(null);
  }

  /**
   * 각주나 미주, 글상자에서 끌기: 그 안에 머문다. 옆으로 벗어나면 그 줄의 끝(왼쪽이면 처음)까지, 위아래로 벗어나면 그쪽 끝까지 고른다. 본문에서
   * 시작해 그 위로 끌었으면 고른 것을 그대로 둔다(`hit`은 끈 자리의 글). 미주와 각주는 단마다 이어지므로 다른 미주(각주)를 가리키면 높이가
   * 아니라 글 차례로 앞뒤를 정한다.
   */
  private async extendAttached(i: Extract<Intent, { kind: 'place' | 'extendTo' }>, hit: Caret | null): Promise<void> {
    const c = this.caret;
    if (!attached(c)) return;
    let to = hit && sameList(hit.pos, c.pos) ? hit : null;
    if (!to) {
      let side = noteSide(hit, c);
      if (side === 0) {
        // 커서는 고를 때마다 옮겨 다니므로 끌기 시작한 자리와 견준다.
        const from = this.selection?.anchor;
        const r = from ? await this.backend.docCaret(this.docId, from) : c.rect;
        if (this.disposed || !r) return;
        to = await this.besideLine(c.pos, i, r.x);
        if (this.disposed) return;
        const y = (i.page - r.page) * 1e6 + i.y;
        if (!to && y >= r.y && y <= r.y + r.height) return;
        side = y - r.y;
      }
      if (!to) {
        const m = await this.backend.docMove(this.docId, c.pos, side < 0 ? 'docStart' : 'docEnd', null);
        if (this.disposed) return;
        to = this.caretFrom(m.pos, m.rect, m.zone);
      }
    }
    this.preferredX = null;
    return this.selectTo(this.selection?.anchor ?? c.pos, to);
  }

  /**
   * `at`의 높이에 `pos`가 든 글의 줄이 있으면 그 줄의 끝(`at`이 글 안의 자리 `x`보다 왼쪽이면 처음), 없으면 null. 줄이 접히는 곳의 커서는
   * 앞줄 끝에 서므로, 누른 답이 그런 줄의 처음이면 그 자리에서 옮기지 않는다(앞줄의 처음이나 끝으로 간다).
   */
  private async besideLine(pos: TextPos, at: { page: number; x: number; y: number }, x: number): Promise<Caret | null> {
    const on = await this.backend.docHit(this.docId, at.page, x, at.y);
    if (this.disposed || !on || !sameList(on.pos, pos)) return null;
    const stands = await this.backend.docCaret(this.docId, on.pos);
    if (this.disposed) return null;
    const folded = !!stands && !!on.rect && (stands.page !== on.rect.page || Math.abs(stands.y - on.rect.y) > 1);
    const right = at.x >= x;
    if (folded && !right) return on;
    const inside = folded ? (await this.backend.docMove(this.docId, on.pos, 'right', null)).pos : on.pos;
    if (this.disposed) return null;
    const m = await this.backend.docMove(this.docId, inside, right ? 'lineEnd' : 'lineStart', null);
    return this.caretFrom(m.pos, m.rect, m.zone);
  }

  private flushIdle(): void {
    const w = this.idleWaiters;
    this.idleWaiters = [];
    for (const r of w) r();
  }

  /** 순서대로 정렬한 선택 범위. 비었으면 null. */
  private selRange(): { from: TextPos; to: TextPos } | null {
    const s = this.disposed ? this.ghostSel : this.selection;
    if (!s || samePos(s.anchor, s.focus)) return null;
    return comparePos(s.anchor, s.focus) <= 0 ? { from: s.anchor, to: s.focus } : { from: s.focus, to: s.anchor };
  }

  /** 명령의 기준 위치: 조합 칸이 차 있으면 조합 기준점(임시 글이 없는 문서 기준), 아니면 커서. */
  private here(): TextPos {
    return this.composeAnchor ?? (this.disposed ? this.ghostCaret : this.caret)?.pos ?? DOC_START;
  }

  /** `here()`가 각주 번호의 뒤면 그 번호(`Caret.after`). */
  private hereAfter(): number | undefined {
    return this.composeAnchor ? this.composeAfter : (this.disposed ? this.ghostCaret : this.caret)?.after;
  }

  /** 고른 글의 앞 끝이나 뒤 끝이 각주 번호의 뒤면 그 번호. */
  private sideOf(p: TextPos): number | undefined {
    const c = this.disposed ? this.ghostCaret : this.caret;
    if (c && samePos(c.pos, p)) return c.after;
    const a = this.anchorSide;
    return a && samePos(a.pos, p) ? a.after : undefined;
  }

  /** 내부: 최신 커서·선택으로 명령을 만들어 보낸다. */
  async resolve(i: Intent): Promise<void> {
    if (i.kind === 'type' && i.later) {
      const text = await i.later;
      // 끝내 글이 없었다: 친 것이 아니므로 고른 글은 그대로 두고 조합 칸만 비운다.
      if (text === '') return this.leaveSlot();
      i = { kind: 'type', text };
    }
    // 지울 선택이 없으면 아무 일도 아니다(다음 글 모양도 그대로 둔다).
    if (i.kind === 'eraseSelection' && !this.selRange()) return;
    // 다음 글 모양(T15)은 의도가 제 차례에 실행될 때 정한다(누른 차례): 친 글은 지금 쌓인 값을 싣고 가고(보낼 때 그 글만
    // 덮는 모양을 붙인다), 그 밖의 까닭으로 커서가 옮겨 가는 의도면 푼다. 모양 명령(`format`)은 제 차례에 쌓는다. 그래서
    // "굵게 → 가 → 누르기 → 나"에서 "가"는 굵고 "나"는 모양이 없으며, 굵게의 지금 값 묻기가 끝나기 전에 친 글도 굵다.
    // Enter 뒤에도 남는다: 새 문단은 앞 글의 모양을 이으므로, 굵은 제목 뒤의 "굵게 끔"이 풀리면 본문이 다시 굵어진다.
    const late = i.kind === 'batch' && i.stay ? i : null;
    // 줄에서 기다리는 붙이기(`through`)와 누른 곳을 묻는 일(`lands`), Tab(`keeps`)은 그 안에서 넣는 의도가 제 차례에 싣고 푼다.
    const holding = i.kind === 'turn' && (i.through || i.lands || i.keeps);
    if (!keepsPending(i.kind) && !late && !holding) {
      // 붙이는 글도 친 글처럼 그 모양을 싣고 간다. 그 뒤에는 푼다.
      if (i.kind === 'paste') i = { ...i, pending: this.pending };
      if (!this.disposed) this.pending = null;
    } else if (i.kind === 'type' && this.pending && !i.pending) i = { ...i, pending: this.pending };
    if (i.kind === 'format') return this.formatTurn(i);
    if (i.kind === 'tidy') return this.tidyUp().finally(i.done);
    const draft = this.disposed ? this.ghostDraft : this.draft;
    if (draft && !late) {
      if (i.kind === 'paste') {
        const late = i.later ? await due(i.later) : null;
        const text = textOf(late) ?? i.text;
        i = { ...i, text, later: undefined, ...(i.rich && { rich: { known: ownCopy(late, text, i.rich.known) } }) };
      }
      const step = draftStep(i);
      if (step === 'say' && !this.disposed) this.onNote?.(i.kind !== 'note' ? ZONE_TEXT.pageBreak : i.note === 'endnote' ? ENDNOTE_TEXT.inside[draft.which] : NOTE_TEXT.inMargin);
      if (step === 'skip' || step === 'say' || (step === 'make' && !(await this.make(draft)))) {
        if (i.kind === 'pageBreak') i.done?.(false);
        else if (i.kind === 'zoneTool' || i.kind === 'note') i.done(false);
        return;
      }
    }
    if (i.kind === 'zoneTool') {
      i.done(await this.runTool(i.tool));
      return;
    }
    if (i.kind === 'note') {
      i.done(await (i.act === 'make' ? this.insertNote(i.note) : this.eraseNote(i.note)));
      return;
    }
    if (i.kind === 'memo') {
      // 순번이 밀리므로(답의 `shifts`) 머리말·각주의 셈을 다시 묻게 한다.
      this.stale = true;
      i.done(await this.insertMemo(i));
      return;
    }
    if (i.kind === 'memoChange') {
      this.stale = true;
      i.done(await this.replaceMemo(i));
      return;
    }
    if (i.kind === 'anchor') {
      this.stale = true;
      i.done(await (i.ask.act === 'link' ? this.changeLink(i.ask.address) : this.changeMark(i.ask.act, i.ask.name)));
      return;
    }
    if (i.kind === 'batch') {
      // 실패는 pump가 거절 처리(recover + onRejected)를 마친 뒤 done(null, 오류)로 답한다.
      this.stale = true;
      if (i.stay) {
        // 내려간 뒤에는 넣지 않는다(화면에서 고른 자리다).
        if (this.disposed) return void i.done(null, null);
        await this.leaveSlot();
      }
      const cmds = i.build?.() ?? i.cmds;
      // 제 차례가 되어 보니 할 것이 없다(까닭은 `build`가 알린다).
      if (cmds.length === 0) return void i.done(null, null);
      const everywhere = i.keep === 'everywhere';
      const stay = i.stay ?? (i.keep && !everywhere ? () => true : null);
      this.late = stay && { cmds, stay, follows: !i.stay, ...(typeof i.keep === 'object' ? { at: i.keep } : {}) };
      try {
        i.done(await this.send(cmds, everywhere), null);
      } finally {
        this.late = null;
      }
      return;
    }
    if (i.kind === 'probe') {
      const r = this.disposed ? null : this.selRange();
      if (!r) return i.done(null);
      if (this.selectionText !== null) return i.done(this.selectionText);
      return this.backend.docText(this.docId, r.from, r.to).then(i.done, () => i.done(null));
    }
    if (i.kind === 'remember') {
      const r = this.disposed ? null : this.selRange();
      if (!r) return i.done(null);
      return this.backend.docCopyRich(this.docId, this.revision, r.from, r.to).then(i.done, () => i.done(null));
    }
    if (i.kind === 'turn') {
      try {
        await this.leaveSlot();
        if (this.disposed && !i.through) return;
        let ok = true;
        const ready = i.ready(this.turnSpot.caret?.pos ?? null);
        await (i.through ? ready : Promise.race([ready, this.gone])).catch(() => (ok = false));
        if (!ok || (this.disposed && !i.through)) return;
        this.queue.front(() => i.act(this.turnSpot.caret?.pos ?? null));
      } finally {
        i.done();
      }
      return;
    }
    if (i.kind === 'goto') {
      try {
        await this.leaveSlot();
        if (this.disposed) return;
        const to = typeof i.pos === 'function' ? i.pos(this.caret?.pos ?? null) : i.pos;
        if (!to) return;
        const at = await this.backend.docCaret(this.docId, to, i.after);
        if (this.disposed) return;
        this.preferredX = null;
        this.draft = null;
        this.moved();
        this.caret = this.caretFrom(to, at, at ? at.zone : i.zone, i.after);
        if (i.still) this.returned = this.caret;
        this.setSelection(null);
        if (!i.upTo) return;
        const end = await this.backend.docCaret(this.docId, i.upTo);
        if (!this.disposed) await this.selectTo(to, this.caretFrom(i.upTo, end));
      } finally {
        i.done();
      }
      return;
    }
    if (i.kind === 'leaveZone') {
      try {
        await this.leaveSlot();
        if (this.disposed) return;
        if (this.draft) this.leaveDraft();
        else if (this.caret?.zone) await this.toBody();
      } finally {
        i.done();
      }
      return;
    }
    if (i.kind === 'enterZone') {
      let out: ZoneEntry = 'failed';
      try {
        const asked = await i.after;
        await this.leaveSlot();
        if (this.disposed) return;
        const boxed = i.at && (this.caret?.zone === 'textBox' || asked?.zone === 'textBox') && (await this.intoBox(i.page, i.at));
        if (this.disposed) return;
        out = boxed ? 'box' : await this.enter(i.page, i.which, i.at);
      } finally {
        i.done(out);
      }
      return;
    }
    // 내려간 뒤의 커서 옮기기·누르기는 버린다(조합 칸에 남은 임시 글만 비운다).
    if (this.disposed && NAVIGATION.has(i.kind)) return this.leaveSlot();
    const sel = this.selRange();
    const erase: EditCmd[] = sel ? [{ kind: 'DeleteRange', from: sel.from, to: sel.to }] : [];
    const at = sel ? sel.from : this.here();
    const after = sel ? this.sideOf(sel.from) : this.hereAfter();
    // 고른 글만 지울 때는 그 자리에 이어 칠 것이라고 빈 넣기로 알린다. 뒤따르는 글(조합 따위)이 지운 글이 있던 쪽(누름틀의 안이나 밖)에 들고,
    // 되돌리면 커서가 고르기 시작한 쪽(번호의 앞이나 뒤)으로 돌아온다.
    const clear: EditCmd[] = sel ? behindNote([...erase, { kind: 'InsertText', at: sel.from, text: '' }], after) : [];
    switch (i.kind) {
      case 'type':
        return this.typeText(erase, at, i.text, i.pending ?? null, i.text, after);
      case 'enter':
        if (i.soft) {
          if (this.breaks) return this.edit(behindNote([...erase, { kind: 'InsertText', at, text: '\n' }], after));
          await this.leaveSlot();
          if (!this.disposed) this.onNote?.(LINE_BREAK_TEXT.none);
          return;
        }
        return this.edit(behindNote([...erase, { kind: 'SplitParagraph', at }], after));
      case 'pageBreak': {
        if (at.cell.length > 0) {
          await this.leaveSlot();
          if (!this.disposed) this.onNote?.(this.caret?.zone ? refusedIn(this.caret.zone, 'pageBreak') : PAGE_BREAK_TEXT.inCell);
          return i.done?.(false);
        }
        const r = await this.send([...clear, { kind: 'PageBreak', at, on: true }]);
        // 커서 문단을 고칠 수 없어 앞 문단 끝에서 나눴다(핵심부가 `skipped`로 알린다): 빈 문단이 생긴 것을 알린다.
        if (r.skipped > 0 && !this.disposed) this.onNote?.(PAGE_BREAK_TEXT.movedUp);
        return i.done?.(true);
      }
      case 'paste': {
        // later는 앞선 복사의 글이나 읽는 중인 클립보드의 글이다. 부르는 쪽이 한도를 둔다.
        const late = i.later ? await due(i.later) : null;
        const text = textOf(late) ?? i.text;
        if (text === '') return;
        const copied = i.rich ? ownCopy(late, text, i.rich.known) : null;
        // 이 앱에서 복사한 글이면 클립보드를 거치며 바뀐 글자(묶음 빈칸)도 복사한 대로 넣는다.
        const cmds = behindNote([...erase, ...textToCmds(at, copied?.text ?? text, i.pending)], after);
        return i.rich ? this.pasteRich(erase, at, after, copied, cmds) : this.edit(cmds);
      }
      case 'cut':
      case 'eraseSelection':
        return this.edit(clear);
      case 'backspace': {
        if (sel) return this.edit(clear);
        // 번호는 보통 Backspace로만 지운다. 낱말로는 그 앞에서 멈추고, 줄 처음까지 지울 때는 앞의 글만 지운다.
        if (after !== undefined && !i.by) return this.cutNote(at, after);
        if (after !== undefined && (i.by === 'wordLeft' || at.offset === 0)) return;
        if (at.offset === 0) {
          // 쪽 나누기로 새 쪽에서 시작하는 문단이면 합치기 전에 쪽 나눔부터 지운다(다음 Backspace가 합친다). 목록과 마크다운의 제목도 먼저 본문이 된다.
          const first = await this.firstState(at);
          if (first?.pageBreak) return this.edit([{ kind: 'PageBreak', at, on: false }]);
          const kind = first?.block?.kind ?? 'body';
          if (kind !== 'body' && (kind !== 'heading' || this.blocks)) return this.edit([{ kind: 'SetBlockKind', start: at, end: at, block: { kind: 'body' } }]);
          return this.edit([{ kind: 'JoinWithPrevious', at }]);
        }
        let m = await this.backend.docMove(this.docId, at, i.by ?? 'left', null);
        // 접힌 줄의 맨 앞에서는 더 지울 줄이 없다: 맥의 글 칸처럼 앞 글자 하나를 지운다.
        if (i.by === 'lineStart' && after === undefined && samePos(m.pos, at)) m = await this.backend.docMove(this.docId, at, 'left', null);
        if (samePos(m.pos, at)) return;
        const before = this.headAt(at);
        await this.edit([{ kind: 'DeleteRange', from: m.pos, to: at }]);
        return this.keepHead(at, before && before.slice(0, m.pos.offset), '');
      }
      case 'delete': {
        if (sel) return this.edit(clear);
        const m = await this.backend.docMove(this.docId, at, i.by ?? 'right', null, after);
        // 움직임이 번호뿐이다. 낱말로는 번호를 지우지 않는다.
        if (samePos(m.pos, at)) return i.by || m.after === undefined || m.after === after ? undefined : this.cutNote(at, m.after);
        return this.edit([{ kind: 'DeleteRange', from: at, to: m.pos }]);
      }
      case 'undo':
      case 'redo': {
        const t0 = this.now();
        const r = await this.turnBack(i.kind);
        this.lastRtt = this.now() - t0;
        this.clearSlot();
        if (r) this.applyResult(r, true);
        else if (i.kind === 'undo' && !this.disposed) this.onUndoEmpty?.();
        if (r?.keepCaret) await this.staying;
        return;
      }
      case 'compose':
        return this.compose(i.text);
      case 'move': {
        await this.leaveSlot();
        const here = this.caret?.pos ?? DOC_START;
        // 선택한 채 누른 화살표(넓히기 아님): 왼쪽·오른쪽은 선택의 앞·뒤 끝으로 접기만 하고(한 칸 더 가지 않는다),
        // 위·아래와 낱말은 그 끝에서 옮긴다. 줄·문서 처음/끝은 커서에서 옮긴다.
        const held = i.extend ? null : this.selRange();
        if (held && (i.motion === 'left' || i.motion === 'right')) {
          const pos = i.motion === 'left' ? held.from : held.to;
          const side = this.sideOf(pos);
          const now = samePos(pos, here) ? this.caret : this.caretFrom(pos, await this.backend.docCaret(this.docId, pos, side), undefined, side);
          if (this.disposed) return;
          this.preferredX = null;
          this.moved();
          this.caret = now;
          this.setSelection(null);
          return;
        }
        const [back, ahead] = [['up', 'wordLeft'].includes(i.motion), ['down', 'wordRight'].includes(i.motion)];
        const edge = held && back ? held.from : held && ahead ? held.to : null;
        const from = edge ?? here;
        const vertical = i.motion === 'up' || i.motion === 'down';
        // 커서가 아닌 끝에서 떠나면 기억한 가로 자리는 맞지 않는다.
        const keepX = vertical && samePos(from, here);
        const m = await this.backend.docMove(this.docId, from, i.motion, keepX ? this.preferredX : null, this.sideOf(from));
        if (this.disposed) return;
        this.preferredX = vertical ? m.preferredX : null;
        const to = this.caretFrom(m.pos, m.rect, m.zone, m.after);
        if (i.extend) return this.selectTo(this.selection?.anchor ?? from, to);
        if (!this.caret) this.first = to;
        this.moved();
        this.caret = to;
        this.setSelection(null);
        return;
      }
      case 'selectAll': {
        await this.leaveSlot();
        const start = await this.backend.docMove(this.docId, this.here(), 'docStart', null);
        const end = await this.backend.docMove(this.docId, start.pos, 'docEnd', null);
        if (this.disposed) return;
        this.preferredX = null;
        return this.selectTo(start.pos, this.caretFrom(end.pos, end.rect, end.zone, end.after));
      }
      case 'place':
      case 'extendTo': {
        await this.leaveSlot();
        const extend = i.kind === 'extendTo' || i.extend;
        const z = this.zone;
        const same = i.kind === 'place' && i.zone === z?.which;
        if (this.draft && same) return i.page === this.draft.page ? undefined : void (await this.enter(i.page, this.draft.which, i));
        if (z && (extend || same)) return this.placeInZone(z, i, extend);
        const hit = await this.backend.docHit(this.docId, i.page, i.x, i.y);
        if (this.disposed) return;
        if (extend && (hit?.zone || hit?.shut || attached(this.caret))) return this.extendAttached(i, hit);
        if (i.kind === 'place' && i.body && (hit?.zone || hit?.shut)) return;
        if (hit?.shut) {
          // 고칠 수 없는 미주다. 서 있던 문단을 다시 누른 것이면 되풀이하지 않는다.
          const had = this.caret?.pos;
          const again = !!hit.zone && !!had && sameList(had, hit.pos) && had.cell.at(-1)?.para === hit.pos.cell.at(-1)?.para;
          if (!again) this.onNote?.(ENDNOTE_TEXT.shut[hit.shut]);
        }
        // 머리말에 있다가 글이 없는 곳이나 들어갈 수 없는 미주를 눌렀다: 들어오기 전 본문 자리로 나온다.
        if (!hit || (hit.shut && !hit.zone)) return this.draft ? this.leaveDraft() : z ? this.toBody() : undefined;
        this.draft = null;
        this.preferredX = null;
        if (extend) return this.selectTo(this.selection?.anchor ?? this.caret?.pos ?? hit.pos, hit);
        this.moved();
        this.caret = this.placed = hit;
        this.setSelection(null);
        return;
      }
    }
  }

  /** 커서 자리에 각주나 미주를 넣는다. 고른 글은 지우지 않고 그 끝에 넣는다. */
  private async insertNote(kind: NoteKind): Promise<boolean> {
    // 내려간 뒤의 명령은 버린다(모양 명령과 같다).
    if (this.disposed) return false;
    await this.leaveSlot();
    const z = this.zoneKind;
    const sel = this.selRange();
    const at = sel?.to ?? this.here();
    const after = sel ? this.sideOf(at) : this.hereAfter();
    const why = z ? null : await this.whyNot(at);
    if (this.disposed) return false;
    const said = kind === 'endnote'
      ? z ? ENDNOTE_TEXT.inside[z] : why?.endnote && ENDNOTE_TEXT.cannotMake[why.endnote]
      : z === 'footnote' ? NOTE_TEXT.inNote : z === 'endnote' ? ENDNOTE_TEXT.note : z === 'textBox' ? BOX_TEXT.note : z ? NOTE_TEXT.inMargin : why?.footnote && NOTE_TEXT.cannotMake[why.footnote];
    if (said) {
      this.onNote?.(said);
      return false;
    }
    await this.edit([{ kind: kind === 'endnote' ? 'MakeEndnote' : 'MakeNote', at, ...(after === undefined ? {} : { after }) }]);
    return true;
  }

  /** 들어가 있는 각주나 미주를 지운다. */
  private async eraseNote(kind: NoteKind): Promise<boolean> {
    if (this.disposed) return false;
    await this.leaveSlot();
    const c = this.caret;
    if (c?.zone !== kind) {
      this.onNote?.((kind === 'endnote' ? ENDNOTE_TEXT : NOTE_TEXT).outside);
      return false;
    }
    return this.dropAt(kind, { at: c.pos }, noteHost(c.pos));
  }

  /** 번호 뒤에서 번호를 지웠다: 각주나 미주가 함께 사라진다. 어느 것의 번호인지는 핵심부가 안다. */
  private async cutNote(at: TextPos, control: number): Promise<void> {
    const kind = await this.backend.docCaret(this.docId, at, control).then((c) => (c?.endnote ? 'endnote' : 'footnote'), () => 'footnote' as const);
    await this.dropAt(kind, { at, control }, at);
  }

  /** 각주나 미주 하나를 지우고 알린다. 지울 수 없으면 지우기 전에 까닭을 알리고 false. `host`는 번호가 달린 문단의 자리. */
  private async dropAt(kind: NoteKind, what: { at: TextPos; control?: number }, host: TextPos): Promise<boolean> {
    const { at, control } = what;
    const inside = control === undefined ? at : { ...at, offset: 0, cell: [...at.cell, { control, cell: 0, para: 0 }] };
    const why = await this.whyKept(kind, host, inside);
    if (why) {
      if (!this.disposed) this.onNote?.(kind === 'endnote' ? ENDNOTE_TEXT.cannotDrop[why] : NOTE_TEXT.cannotDrop[why as NoNote]);
      return false;
    }
    await this.edit([{ kind: kind === 'endnote' ? 'DropEndnote' : 'DropNote', ...what }]);
    if (!this.disposed) this.onNote?.((kind === 'endnote' ? ENDNOTE_TEXT : NOTE_TEXT).dropped);
    return true;
  }

  /** `at`의 본문 문단의 지금 값(쪽 나누기, 마크다운과 ODT면 종류). 첫 문단은 종류만 볼 것이 있다. 못 물으면 null(지금처럼 합친다). */
  private async firstState(at: TextPos): Promise<FormatState | null> {
    if (at.cell.length > 0 || (at.para === 0 && !this.lists)) return null;
    return this.backend.docFormat(this.docId, at, at).catch(() => null);
  }

  /** 문단 맨 앞부터 `at`까지가 이어서 친 글이면 그 글(맨 앞이면 빈 글), 모르면 null. */
  private headAt(at: TextPos): string | null {
    if (!this.blocks || at.cell.length > 0) return null;
    if (at.offset === 0) return '';
    const h = this.head;
    return h && h.section === at.section && h.para === at.para && h.text.length === at.offset ? h.text : null;
  }

  /** 고친 뒤: 앞 글(`headAt`)을 알았으면 거기에 친 글을 이어 기억한다. */
  private keepHead(at: TextPos, before: string | null, typed: string): void {
    const text = before === null ? null : before + typed;
    this.head = text === null || text.length > HEAD_MAX ? null : { section: at.section, para: at.para, text };
  }

  /** 친 글을 넣는다. 마크다운에서 그 글이 줄머리 기호나 글자 표시를 완성하면 바꾼다. `shown`은 미리 보일 글, `after`는 앞에 둘 각주 번호(`behindNote`). */
  private async typeText(erase: EditCmd[], at: TextPos, text: string, pending: CharProps | null, shown = text, after?: number): Promise<void> {
    const before = this.headAt(at);
    const block = before === null ? null : blockMark(before, text);
    if (block) return this.typeMark(erase, at, text, block);
    const check = this.blocks && before !== null && at.cell.length === 0 ? checkMark(before, text) : null;
    if (check) return this.typeCheck(erase, at, text, check);
    // 기호를 친 때만 문단의 앞 글을 묻는다. 다른 때에는 기다리지 않고 바로 보낸다.
    const mark = this.blocks && at.cell.length === 0 && hasMarkSign(text) ? await this.markAt(before, at, text) : null;
    if (mark) return this.typeInline(erase, at, text, mark, pending);
    // 다음 글 모양이 실려 있으면 넣은 글만 덮는 글자 모양을 같은 요청에 붙인다(되돌리기 한 번).
    await this.edit(behindNote(typeCmds(erase, at, text, pending), after), shown, erase.length === 0);
    this.keepHead(at, before, text);
    // 마크다운에서는 뒤에 칠 글이 이 글의 모양을 그대로 이으므로 한 번이면 된다(이어 친 글이 되돌리기 하나로 묶인다).
    if (this.blocks && pending && !this.disposed) this.pending = null;
  }

  /** `text`를 치면 완성되는 글자 표시. `before`(문단의 앞 글)를 모르면 묻는다. */
  private async markAt(before: string | null, at: TextPos, text: string): Promise<InlineMark | null> {
    const head = before ?? (await this.backend.docText(this.docId, { ...at, offset: 0 }, at).catch(() => null));
    return head === null ? null : inlineMark(head, text);
  }

  /**
   * 닫는 기호로 굵게·기울임·코드가 완성됐다: 줄머리 기호(`typeMark`)와 같이 친 글을 먼저 넣고, 모양을 입히며 기호를 지우는
   * 것을 다음 요청으로 보낸다(되돌리기 한 번이면 친 글자가 돌아온다). 이어서 칠 글은 그 모양이 아니다. 코드 안에서 친 기호는
   * 글자이므로 두고, 거절되면 친 글로 남는다. 조합 글에는 기호가 없으므로 조합 중에는 여기 오지 않는다.
   */
  private async typeInline(erase: EditCmd[], at: TextPos, text: string, mark: InlineMark, pending: CharProps | null): Promise<void> {
    const typed = text.slice(0, mark.typed);
    const rest = text.slice(mark.typed);
    const { key, size, open, end } = mark;
    const pos = (offset: number): TextPos => ({ ...at, offset });
    await this.edit(typeCmds(erase, at, typed, pending), typed, false);
    let next: CharProps | null = null;
    let turned = false;
    try {
      const [head, tail] = await Promise.all([
        this.backend.docFormat(this.docId, pos(open), pos(open + size)),
        this.backend.docFormat(this.docId, pos(end - size), pos(end)),
      ]);
      if (!head.code && !tail.code) {
        const props: CharProps = { [key]: true };
        await this.edit([
          // 아무 일도 하지 않는 첫 명령: 되돌린 뒤 커서는 첫 명령의 자리(친 글자 뒤)로 온다.
          { kind: 'FormatChars', start: pos(end), end: pos(end), props },
          { kind: 'FormatChars', start: pos(open + size), end: pos(end - size), props },
          { kind: 'DeleteRange', from: pos(open), to: pos(open + size) },
          { kind: 'DeleteRange', from: pos(end - 2 * size), to: pos(end - size) },
        ]);
        turned = true;
        // 핵심부는 코드 끝에서 친 글은 코드로 잇지 않는다. 바깥이 이미 그 모양이면(제목 안의 굵게) 끌 것이 없다.
        if (key !== 'code' && head.chars[key] === false) next = { [key]: false };
      }
    } catch (e) {
      if (!(e instanceof BackendError) || FATAL.has(e.code)) throw e;
    }
    if (!this.disposed) this.pending = next;
    if (rest !== '') await this.typeText([], this.here(), rest, next, turned ? rest : text);
  }

  /**
   * 빈칸으로 줄머리 기호가 완성됐다: 친 글을 빈칸까지 넣은 뒤, 본문(또는 제목에 친 `#`)이면 종류를 정하고 기호를 지운다. 두 요청이라
   * 되돌리기 한 번이면 친 글자가 그대로 돌아온다. 바꿀 수 없는 문단이거나 거절되면 친 글로 남는다. 한 번에 온 나머지 글은 그 뒤에 넣는다.
   */
  private async typeMark(erase: EditCmd[], at: TextPos, text: string, mark: BlockMark): Promise<void> {
    const typed = text.slice(0, mark.typed);
    const rest = text.slice(mark.typed);
    // 이 의도가 끝날 때까지 친 글 전체가 줄의 글로 미리 보이므로 여기서는 따로 보이지 않는다.
    await this.edit(typeCmds(erase, at, typed, null), typed, false);
    const start: TextPos = { ...at, offset: 0 };
    let turned = false;
    try {
      const now = (await this.backend.docFormat(this.docId, start, start)).block?.kind;
      if (now === 'body' || (now === 'heading' && mark.block.kind === 'heading')) {
        // 되돌린 뒤 커서는 묶음 첫 명령의 자리로 온다: 친 글자 뒤에 오도록 커서 자리에서 종류부터 정한다.
        const end: TextPos = { ...at, offset: mark.length };
        await this.edit([
          { kind: 'SetBlockKind', start: end, end, block: mark.block },
          { kind: 'DeleteRange', from: start, to: end },
        ]);
        turned = true;
      }
    } catch (e) {
      if (!(e instanceof BackendError) || FATAL.has(e.code)) throw e;
    }
    if (rest !== '') await this.typeText([], this.here(), rest, null, turned ? rest : text);
  }

  /** 목록 항목 맨 앞에서 `[ ] `가 완성됐다: 줄머리 기호(`typeMark`)와 같이 친 글을 넣은 뒤 확인 상자로 바꾼다(되돌리기 한 번이면 친 글자가 돌아온다). */
  private async typeCheck(erase: EditCmd[], at: TextPos, text: string, mark: { box: string; typed: number; length: number }): Promise<void> {
    const typed = text.slice(0, mark.typed);
    const rest = text.slice(mark.typed);
    await this.edit(typeCmds(erase, at, typed, null), typed, false);
    const start: TextPos = { ...at, offset: 0 };
    const end: TextPos = { ...at, offset: mark.length };
    let turned = false;
    try {
      const now = (await this.backend.docFormat(this.docId, start, start)).block?.kind;
      if (now === 'bullet' || now === 'number') {
        await this.edit([
          { kind: 'InsertText', at: end, text: `${mark.box} ` },
          { kind: 'DeleteRange', from: start, to: end },
          // 커서를 상자 뒤에 둔다.
          { kind: 'InsertText', at: { ...at, offset: 2 }, text: '' },
        ]);
        turned = true;
      }
    } catch (e) {
      if (!(e instanceof BackendError) || FATAL.has(e.code)) throw e;
    }
    if (rest !== '') await this.typeText([], this.here(), rest, null, turned ? rest : text);
  }

  /** 서식까지 붙인다. `copied`(이 앱이 복사한 그 글)를 핵심부가 기억하고 있을 때만이고, 아니면 글만 붙이고(`bare`) 까닭을 말한다. */
  private async pasteRich(erase: EditCmd[], at: TextPos, after: number | undefined, copied: Copied | null, bare: EditCmd[]): Promise<void> {
    const say = (msg: string) => void (msg !== '' && !this.disposed && this.onNote?.(msg));
    const plain = async (why: string) => {
      await this.edit(bare);
      say(why);
    };
    if (!copied) return plain(RICH_TEXT.foreign);
    if (!this.formats) return plain(RICH_TEXT.cannot);
    // 기억하는 일은 복사한 문서의 줄에서 돈다: 그 문서가 바빠도 여기서 끝없이 기다리지 않는다.
    const kept = await inTime(copied.rich ?? Promise.resolve(null)).catch(() => null);
    // 복사한 뒤 핵심부가 기억하기 전에 고른 것이 바뀌었으면 다른 글이다.
    if (kept?.text !== copied.text) return plain(RICH_TEXT.plain);
    let r: EditResult;
    try {
      r = await this.send([...erase, { kind: 'PasteRich', at, ...(after !== undefined && { after }), clip: kept.clip }]);
    } catch (e) {
      const code = e instanceof BackendError ? e.code : '';
      // 그 뒤에 다른 글을 복사했다(핵심부는 하나만 기억한다).
      if (code === 'BAD_ARGS') return plain(RICH_TEXT.plain);
      if (code === 'ZONE_UNSUPPORTED' || code === 'MD_EDIT_UNSUPPORTED' || code === 'ODT_EDIT_UNSUPPORTED') return plain(RICH_TEXT.cannot);
      throw e;
    }
    say(richNotice(kept.dropped, r.leftOut));
  }

  /** `piece`: 넣은 글을 종이가 그려질 때까지 미리 보인다(선택을 지우지 않은 넣기만. 붙은 모양 명령은 글을 옮기지 않는다). */
  private async edit(cmds: EditCmd[], typed?: string, piece = cmds.length === 1): Promise<void> {
    if (cmds.length === 0) return;
    const upto = this.markSeq;
    const r = await this.send(cmds);
    if (this.disposed) return;
    if (typed === undefined) this.wentTo = true; // Delete는 커서가 그 자리다
    if (typed !== undefined && upto > this.markPainted) this.markRevs.push({ upto, rev: r.revision, page: r.caret.rect?.page ?? null });
    // 넣은 글은 그 수정 번호의 종이가 그려질 때까지 미리 보인다.
    if (typed !== undefined && piece) this.pieces.push({ rev: r.revision, text: typed, after: r.caret.rect });
  }

  /** 지금 커서의 글 자리. 아직 없으면 문서 처음. */
  private spot(): CaretSpot {
    const c = this.disposed ? this.ghostCaret : this.caret;
    return { pos: c?.pos ?? DOC_START, ...(c?.after === undefined ? {} : { after: c.after }) };
  }

  /** 편집 요청 하나를 보내고 결과(수정 번호·커서)를 반영한다. `hold`면 커서를 있던 글 자리에 둔다. */
  private async send(cmds: EditCmd[], hold = false): Promise<EditResult> {
    this.head = null;
    const t0 = this.now();
    const r = await (cmds.some((c) => c.kind === 'InsertZoneField') ? this.arrange(cmds) : this.backend.docEdit(this.docId, cmds, hold ? this.spot() : undefined));
    this.lastRtt = this.now() - t0;
    this.clearSlot();
    // 누름틀 안이라 나누지 않은 줄이 있으면 보낸 것과 다르게 했다. 자리는 정말 한 명령으로 센다.
    const ran = r.ran ?? cmds;
    for (const f of this.followers) f.pos = f.pos && followAll(f.pos, ran, r);
    const late = this.late?.cmds === cmds ? this.late : null;
    const from = this.disposed ? this.ghostCaret : this.caret;
    // 순번을 맞추기 전의 자리로 셈한다. 어디로 갔는지 모르면 답의 커서를 쓴다.
    const at = late?.follows ? (late.at ?? from?.pos) : undefined;
    const spot = at ? followAll(at, ran, r) : null;
    const kept = spot && (from && samePos(spot, from.pos) ? from : this.caretFrom(spot, null, late?.at ? undefined : from?.zone));
    const shifts = shiftsOf(ran, r);
    for (const s of shifts) this.renumber(s);
    // 순번을 민 고침이 표에 한 일은 그것뿐이다.
    if (!this.disposed && shifts.length === 0) this.onSent?.(ran, r);
    if (this.made) this.made.edits++;
    // 새 고침은 다시 하기를 비운다.
    if (this.vanished?.back === 'redo') this.vanished = null;
    // 쪽 번호는 본문 글을 옮기지 않는다: 보던 곳(커서·선택·스크롤)을 그대로 두고 수정 번호만 반영한다.
    if (cmds.every((c) => c.kind === 'SetPageNumber')) {
      this.tellForgot(r);
      if (this.disposed) return r;
      this.revision = r.revision;
      this.onRevision(r.revision, r.pageCount, true);
      return r;
    }
    const before = this.caret;
    const to = late?.follows ? kept : before;
    if (late && !this.disposed && to && (await this.keepCaret(r, to, late.stay))) return r;
    if (late && !this.disposed) this.moved(); // 커서를 두지 않았다: 넣은 것으로 간다
    // 탭을 떠났으면 이어 칠 자리만 그대로 둔다. 모두 바꾸기가 비운 되돌리기 기록은 제 알림에 함께 적는다.
    const answer = { ...r, ...(this.disposed && kept && { caret: kept }), ...(hold && { forgot: undefined }) };
    this.applyResult(answer, true, cmds[0].kind.startsWith('Table'));
    if (r.keepCaret) await this.staying;
    const h = this.hold;
    if (h && h.cmds === cmds && !this.disposed && !h.sel) this.caret = before;
    else if (h?.sel && h.cmds === cmds && !this.disposed) {
      // 모양 명령: 선택과 커서(선택 끝)를 그대로 둔다. 커서 네모는 같은 자리면 앞 네모(글자 도구의 닻이 움직이지 않게).
      const focus = h.sel.focus;
      const rect = before && samePos(before.pos, focus) ? before.rect : samePos(r.caret.pos, focus) ? r.caret.rect : (before?.rect ?? null);
      this.caret = this.caretFrom(focus, rect, before?.zone, before && samePos(before.pos, focus) ? before.after : undefined);
      this.selection = h.sel;
      this.selectionText = h.text;
    }
    return r;
  }

  /** 머리말 만들기·정리와 되돌리기의 답이 민 순번을 쥐고 있는 모든 자리에 맞춘다. */
  private slide(r: EditResult | null): void {
    for (const s of r?.shifts ?? []) {
      for (const f of this.followers) f.pos = f.pos && shiftPos(f.pos, s);
      this.renumber(s);
    }
  }

  /** 쥐고 있는 자리의 컨트롤 순번을 그림이나 쪽 컨트롤에 맞춘다(`follow.ts`). 늦게 들어온 그림은 커서를 옮기지 않기도 한다. */
  private renumber(shift: ControlShift): void {
    const move = (p: TextPos): TextPos => shiftPos(p, shift) ?? p;
    const turn = (c: Caret): Caret => {
      const [pos, after] = [move(c.pos), shiftAfter(c.pos, c.after, shift)];
      if (pos === c.pos && after === c.after) return c;
      const { after: _, ...rest } = c;
      return { ...rest, pos, ...(after === undefined ? {} : { after }) };
    };
    const both = (s: Selection): Selection => ({ ...s, anchor: move(s.anchor), focus: move(s.focus) });
    this.ghostCaret &&= turn(this.ghostCaret);
    this.ghostSel &&= both(this.ghostSel);
    const c = this.disposed ? null : this.caret;
    if (c && turn(c) !== c) this.caret = this.returned = turn(c);
    if (this.selection) this.selection = both(this.selection);
    const a = this.anchorSide;
    const after = a ? shiftAfter(a.pos, a.after, shift) : undefined;
    this.anchorSide = a && after !== undefined ? { pos: move(a.pos), after } : null;
    if (this.back) {
      this.backAfter = shiftAfter(this.back, this.backAfter, shift);
      this.back = move(this.back);
    }
    if (this.made) this.made = { ...this.made, at: move(this.made.at) };
    if (this.vanished) this.vanished = { ...this.vanished, made: { ...this.vanished.made, at: move(this.vanished.made.at) } };
    this.onShift?.(shift);
  }

  /** 뒤늦은 넣기나 고른 칸에 한 일의 답: 커서(둘 자리 `c`)·선택(과 아직 없는 머리말)을 그대로 두고 네모만 다시 맞춘다. 그대로 두지 않으면 false. */
  private async keepCaret(r: EditResult, c: Caret, stay: () => boolean): Promise<boolean> {
    // 커서가 옮겨졌으면 고른 글도 지워진 것이다.
    const held = this.hasSelection && samePos(c.pos, this.caret!.pos) ? this.selection : null;
    const text = this.selectionText;
    const draft = this.draft;
    const [rect, sel] = await Promise.all([
      this.backend.docCaret(this.docId, c.pos, c.after).catch(() => null),
      held ? this.backend.docSelect(this.docId, held.anchor, held.focus).catch(() => held) : null,
    ]);
    if (this.disposed || !(stay() || this.composing !== '')) return false;
    const kept = this.caretFrom(c.pos, rect, c.zone, c.after);
    this.applyResult({ ...r, caret: kept }, true);
    // 누른 적 없는 커서 옮김이다: 화면이 커서를 따라 넘기지 않는다.
    this.returned = kept;
    this.draft = draft;
    this.selection = sel;
    this.selectionText = sel ? text : null;
    return true;
  }

  private async compose(text: string): Promise<void> {
    if (this.composeAnchor === null) {
      if (text === '') return;
      const c = this.disposed ? this.ghostCaret : this.caret;
      this.composeAnchor = c?.pos ?? DOC_START;
      this.composeAfter = c?.after;
      this.composeAnchorRect = c?.rect ?? null;
    }
    const live = this.lastRtt <= COMPOSE_LIVE_MAX_MS;
    if (!live && !(text === '' && this.slotFilled)) {
      // 느린 문서: 미리 보이기만. 이미 찬 칸은 다음 편집이 비운다.
      if (text === '' && !this.slotFilled) this.composeAnchor = null;
      return;
    }
    const anchor = this.composeAnchor;
    const t0 = this.now();
    const r = await this.backend.docCompose(this.docId, anchor, text, this.composeAfter);
    this.lastRtt = this.now() - t0;
    this.slotFilled = text !== '';
    this.slotShown = text !== '' ? { rev: r.revision, text, after: r.caret.rect } : null;
    if (text === '') this.composeAnchor = null;
    this.applyResult(r, false);
  }

  /** 조합 없이 커서를 옮기기 전: 칸에 남은 임시 글을 비우고 기준점을 잊는다. */
  private async leaveSlot(): Promise<void> {
    if (this.slotFilled && this.composeAnchor) {
      const r = await this.backend.docCompose(this.docId, this.composeAnchor, '', this.composeAfter);
      this.clearSlot();
      this.applyResult(r, false);
    }
    this.clearSlot();
  }

  private clearSlot(): void {
    this.composeAnchor = null;
    this.composeAfter = undefined;
    this.composeAnchorRect = null;
    this.slotFilled = false;
    this.slotShown = null;
  }

  private tellForgot(r: EditResult): void {
    if (!r.forgot || this.forgotSaid) return;
    this.forgotSaid = true;
    this.onNote?.(UNDO_TEXT.forgot(r.forgot));
  }

  /** `still`은 보던 자리를 지키는 답일 때 화면을 조금도 넘기지 않는다(표의 금을 막 끌어 놓았다). */
  private applyResult(r: EditResult, edited: boolean, still = false): void {
    this.tellForgot(r);
    if (r.joined && !this.disposed) this.onNote?.(SLOT_TEXT.joined);
    if (r.keepCaret) {
      // 쪽 번호·표 모양의 되돌리기·다시 하기와 용지, 표 모양: 커서·선택의 글 자리는 그대로다. 그 자리가 놓인 곳은 달라질 수 있다.
      if (!this.disposed) {
        this.revision = r.revision;
        this.staying = this.refit();
        if (still) this.onRevision(r.revision, r.pageCount, edited);
        else this.onRevision(r.revision, r.pageCount, edited, this.staying);
      }
      return;
    }
    if (this.disposed) {
      // 화면은 이미 내려갔다: 다음 명령의 위치만 이어 간다.
      this.ghostCaret = r.caret;
      this.ghostSel = null;
      return;
    }
    this.revision = r.revision;
    this.caret = r.caret;
    // 화면 밖에 있던 커서를 따라 보던 곳을 옮기지 않는다.
    if (r.heldCaret) this.returned = this.caret;
    // 넘친 줄은 그려지지 않아 커서 네모가 없다.
    if (r.caret.zone !== 'textBox' || r.caret.rect) this.cutSaid = false;
    else if (edited && !this.cutSaid) {
      this.cutSaid = true;
      this.onNote?.(BOX_TEXT.cut);
    }
    this.draft = null;
    this.preferredX = null;
    this.setSelection(null);
    this.onRevision(r.revision, r.pageCount, edited);
  }

  /** 같은 글 자리의 커서·선택 네모를 다시 묻는다(글이 다시 접혔을 수 있다). 못 물으면 그대로 둔다. */
  private async refit(): Promise<void> {
    const c = this.caret;
    const s = this.hasSelection ? this.selection : null;
    if (!c) return;
    try {
      const now = this.caretFrom(c.pos, await this.backend.docCaret(this.docId, c.pos, c.after), undefined, c.after);
      const sel = s ? await this.backend.docSelect(this.docId, s.anchor, s.focus) : null;
      if (this.disposed || this.caret !== c) return;
      if (!sameRect(now.rect, c.rect) || now.zone !== c.zone) {
        this.caret = this.returned = now;
        this.preferredX = null;
      }
      if (sel && this.selection === s) this.selection = sel;
    } catch {
      // 다음 요청이 다시 맞춘다. 머리말이 없어졌으면 조용히 본문으로 나온다.
      if (c.zone && !this.disposed && this.caret === c) await this.toBody().catch(() => {});
    }
  }

  /** `anchor`부터 커서 `to`까지 고른다. */
  private async selectTo(anchor: TextPos, to: Caret): Promise<void> {
    const c = this.caret;
    if (!this.selection) this.anchorSide = c?.after !== undefined && samePos(c.pos, anchor) ? { pos: anchor, after: c.after } : null;
    const s = await this.backend.docSelect(this.docId, anchor, to.pos);
    if (this.disposed) return;
    // focus가 컨테이너 안으로 잘렸으면 커서 자리를 다시 묻는다.
    const now = samePos(s.focus, to.pos) ? to : this.caretFrom(s.focus, await this.backend.docCaret(this.docId, s.focus), s.zone);
    if (this.disposed) return;
    this.moved();
    this.caret = now;
    this.setSelection(s);
    if (!this.hasSelection) return;
    const r = this.selRange()!;
    const t = await this.backend.docText(this.docId, r.from, r.to);
    if (this.disposed || this.selection !== s) return;
    this.selectionText = new TextEncoder().encode(t).length > SELECTION_TEXT_MAX ? null : t;
  }

  private setSelection(s: Selection | null): void {
    this.selection = s;
    this.selectionText = null;
  }
}

// 의도 줄: 문서마다 요청은 하나만 난다. 그동안 온 의도는 여기서 기다리며 합쳐진다.
// 의도는 보낼 때(take 뒤) 최신 커서·선택으로 명령이 된다.
import type { BackendError } from '../backend';
import type { Caret, CaretZone, CharProps, EditCmd, EditResult, MarginKind, Memo, Motion, RichCopy, TextPos } from '../protocol';
import { pendingCmd, samePending } from '../format/pending';
import type { Copied, Later } from './clipboard';
import type { MemoAdd, MemoChange, MemoTarget } from '../memo/memoSession.svelte';
import type { NoteKind, ZoneToolId } from './zoneText';

/**
 * 묶음 뒤의 커서: 거짓이면 고친 곳으로 간다. 참이면 커서와 보던 자리가 그대로다(고른 칸에 하는 일: 선 자리의 글이 지워졌으면 지운 곳에 선다).
 * 자리면 거기 두고 보던 자리만 지킨다. `everywhere`는 문서 여기저기를 고치는 묶음(모두 바꾸기)이다: 핵심부가 커서를 있던 글 자리에 두고,
 * 되돌릴 때도 그렇다.
 */
export type Keep = boolean | TextPos | 'everywhere';

export type Intent =
  /** `pending`: 선택 없이 켠 글자 모양(다음 글 모양, T15). 있으면 넣은 글만 덮는 `FormatChars`를 함께 보낸다. */
  /** `later`: 아직 끝나지 않은 조합의 글. 제 차례에 그 끝을 기다린다(`text`는 그동안 보일 글). */
  | { kind: 'type'; text: string; pending?: CharProps; later?: Promise<string> } | { kind: 'compose'; text: string; erased?: true }
  /** `by`: 한 글자가 아니라 거기까지 지운다(낱말, 줄 처음). 고른 글이 있으면 `by`와 관계없이 그것을 지운다. */
  /** `soft`: 문단은 그대로 두고 그 안에서 줄만 나눈다(Shift+Enter). */
  | { kind: 'enter'; soft?: true } | { kind: 'backspace'; by?: 'wordLeft' | 'lineStart' } | { kind: 'delete'; by?: 'wordRight' }
  /** 커서 자리에서 새 쪽을 시작한다. `done`: 나눴으면(이미 나뉜 자리도) true, 거절·버림·칸 안이면 false. */
  | { kind: 'pageBreak'; done?: (ok: boolean) => void }
  /** `later`가 있으면 보낼 때 그 글(null이면 text)을 붙인다(아직 클립보드에 쓰는 중인 앞선 복사의 글). */
  /** `rich`가 있으면 서식까지 붙인다(이 앱이 복사한 글일 때). `known`은 누른 때의 마지막 복사(`lastCopy`)다. */
  /** `pending`은 붙이는 글에 입힐 다음 글 모양(`type`과 같다). 줄이 제 차례에 싣고, 서식까지 붙일 때는 쓰지 않는다. */
  | { kind: 'paste'; text: string; later?: Later; rich?: { known: Copied | null }; pending?: CharProps | null } | { kind: 'cut' } | { kind: 'eraseSelection' }
  | { kind: 'undo' } | { kind: 'redo' }
  | { kind: 'move'; motion: Motion; extend: boolean }
  /** 지금 커서가 든 글의 처음부터 끝까지 고른다(머리말·꼬리말이면 그 안에서만). */
  | { kind: 'selectAll' }
  /** `zone`: 누른 곳이 그 여백이다. 같은 여백에 들어가 있을 때만 그 안에 커서를 놓고, 아니면 전과 같이 본문의 누르기다. */
  /** `body`: 사람이 누른 것이 아니다(`/쪽 N`). 그 자리가 본문이 아니면(각주·미주·글상자) 커서도 말도 없이 그대로 둔다. */
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean; zone?: MarginKind; body?: true }
  /** 그 쪽의 머리말(꼬리말)에 들어간다. `at`(쪽 px)이 없으면 처음 자리. `after`가 끝나기를 기다렸다 묻는다. 끝나면(버려져도) `done`. */
  | { kind: 'enterZone'; page: number; which: MarginKind; at?: { x: number; y: number }; after?: Promise<Caret | null>; done: (r: ZoneEntry) => void }
  /** 머리말·꼬리말에서 들어오기 전 본문 자리로 나온다. */
  | { kind: 'leaveZone'; done: () => void }
  /** 이번에 만든 머리말·꼬리말이 비었으면 치운다(저장하기 전, 내려가기 전). 끝나면(버려져도) `done`. */
  | { kind: 'tidy'; done: () => void }
  /** 띠의 단추. 했으면 true, 꺼져 있거나 거절되거나 버려지면 false. */
  | { kind: 'zoneTool'; tool: ZoneToolId; done: (ok: boolean) => void }
  /** 커서 자리에 각주 넣기, 들어가 있는 각주 지우기. 했으면 true, 할 수 없거나 거절되거나 버려지면 false. */
  | { kind: 'note'; act: 'make' | 'drop'; note: NoteKind; done: (ok: boolean) => void }
  /** 메모 달기(`/메모`). 고른 것과 커서는 그대로 둔다. 못 했으면 까닭을 답한다. */
  | { kind: 'memo'; text: string; author: string; target: MemoTarget; done: (r: MemoAdd) => void }
  /** 단 메모를 고치거나(`text`) 지운다(`text`가 null). 나머지는 메모 달기와 같다. */
  | { kind: 'memoChange'; memo: Memo; text: string | null; done: (r: MemoChange) => void }
  /** 링크와 책갈피(`/링크`, `/책갈피`). 나머지는 메모 달기와 같다. */
  | { kind: 'anchor'; ask: AnchorAsk; done: (r: AnchorDone) => void }
  /**
   * 글 자리로 커서 옮기기(`caretAt`. 표 Tab 따위). 줄 차례에 돌아 뒤에 친 글이 옮긴 자리에 들어간다. `pos`가 함수면 그 차례의
   * 커서로 자리를 정한다(null이면 옮기지 않는다). `zone`은 그 자리의 종류를 미리 알 때만: 커서 네모가 없으면 핵심부가 종류도 답하지
   * 않는다. `upTo`가 있으면 거기까지 고르고 커서를 그 끝에 둔다(`pick`). `after`는 `pos`가 번호의 뒤일 때 그 번호다(`Caret.after`). 끝나면
   * (버려져도) `done`.
   */
  | { kind: 'goto'; pos: TextPos | ((here: TextPos | null) => TextPos | null); zone?: CaretZone; still?: boolean; upTo?: TextPos; after?: number; done: () => void }
  /**
   * 제 차례의 일(`inTurn`. 표 글쇠 따위): 줄 차례가 오면 그때의 커서로 `ready`를 기다리고(줄은 그동안 멈춘다), 이어 `act`를
   * 부른다. `act` 안에서 넣은 의도는 줄 맨 앞(뒤에 온 의도보다 먼저)에 선다. `through`면 세션이 내려가도 한다. `lands`면 누른 곳을 묻는
   * 것이라 커서를 놓는 의도로 친다. `moves`면 커서를 옮기는 일이다(표 Tab). `keeps`면 다음 글 모양을 풀지 않는다: 옮기지 않고 탭 글자를
   * 넣기도 한다. 옮기면 `act`가 넣는 의도가 푼다. 끝나면(버려져도) `done`.
   */
  | { kind: 'turn'; ready: (here: TextPos | null) => Promise<unknown>; act: (here: TextPos | null) => void; through?: boolean; lands?: boolean; moves?: boolean; keeps?: boolean; done: () => void }
  | { kind: 'extendTo'; page: number; x: number; y: number }
  /** 문서를 고치지 않는 물음: 앞선 의도가 모두 끝난 때의 선택 글(복사용)을 `done`으로 돌려준다. */
  | { kind: 'probe'; done: (text: string | null) => void }
  /** 그때의 선택을 글자·문단 모양까지 핵심부에 기억시킨다(`docCopyRich`). 기억하지 못했으면 null. 문서도 화면도 바꾸지 않는다. */
  | { kind: 'remember'; done: (r: RichCopy | null) => void }
  /** 명령 묶음(모두 바꾸기): 줄 순서대로 한 요청으로 보낸다. 선택은 지우지 않는다. 거절이면 `done(null, 오류)`, 줄이 버려지면 `done(null, null)`. */
  /**
   * `build`가 있으면 명령은 제 차례에 만든다. `stay`가 있으면 뒤늦게 끼어드는 넣기(사진)다: 조합을 끊지 않고, 제 차례에
   * `stay()`가 참이면 커서·선택을 그대로 둔다. `keep`은 커서를 어떻게 지키는가다(`Keep`).
   */
  | { kind: 'batch'; cmds: EditCmd[]; build?: () => EditCmd[]; stay?: () => boolean; keep?: Keep; done: (r: EditResult | null, e: BackendError | null) => void }
  /**
   * 모양 명령(단축키·막대·글자 도구): 줄에서 제 차례가 오면 그때의 범위와 다음 글 모양으로 `build`가 명령을 만들고
   * (지금 값 묻기도 그 안에서), 세션이 보내거나 다음 글 모양으로 쌓는다. 그동안 뒤에 온 글쇠·누르기는 줄에서 기다린다.
   * 답은 `done`: 만든 것과 결과. 줄이 버려지거나 고침이 거절되면 `done(null)`, `build`가 던지면 `done(null, 오류)`.
   */
  | { kind: 'format'; build: FormatBuild; done: (r: FormatOutcome | null, e?: unknown) => void };

/** 들어가기의 끝: 들어갔다, 아직 없어 치면 만든다, 만들 수 없다, 표 칸 안에 놓여 들어갈 수 없다, 묻지 못했다, 여백에 놓인 글상자였다. */
export type ZoneEntry = 'in' | 'draft' | 'none' | 'inTable' | 'failed' | 'box';

/**
 * 모양 명령을 만든 것: 보낼 명령, 다음 글 모양(선택이 없을 때의 글자 명령), 또는 알릴 오류 글. `own`이면 줄 차례의 범위로 맞추지 않고
 * 명령에 적은 범위에 입힌다(커서가 든 칠).
 */
export type FormatStep = { cmd: EditCmd; more?: EditCmd[]; own?: true } | { pending: CharProps } | { error: string };
/** 줄 차례의 범위(선택은 한 그릇 안으로 자르고 문서 차례로 정렬한 것, 없으면 커서)와 그때의 다음 글 모양으로 만든다. */
export type FormatBuild = (range: { start: TextPos; end: TextPos }, pending: CharProps | null) => Promise<FormatStep | null>;
/** 모양 명령의 끝: `ok`는 보냈거나(그 결과 `result`) 다음 글 모양으로 받았다는 뜻. 오류 글·받지 않은 것은 false. */
export interface FormatOutcome<S extends FormatStep = FormatStep> {
  step: S;
  ok: boolean;
  result: EditResult | null;
}

/** 링크를 걸거나(`address`가 null이면 뗀다) 책갈피를 달고 지운다. 링크는 고른 글, 없으면 커서가 든 링크, 그것도 없으면 커서가 닿은 낱말에 건다. */
export type AnchorAsk = { act: 'link'; address: string | null } | { act: 'mark' | 'unmark'; name: string };
/**
 * 그 답. `linked`·`moved`·`unlinked`는 걸었다·주소를 바꿨다·뗐다, `marked`·`unmarked`는 달았다·지웠다. 나머지는 하지 못한 까닭이고, `failed`는 편집
 * 세션이 까닭을 알린다.
 */
export type AnchorDone =
  | 'linked' | 'moved' | 'unlinked' | 'marked' | 'unmarked'
  | 'pick' | 'many' | 'half' | 'noLink' | 'address' | 'noMark' | 'spot' | 'taken' | 'fixed' | 'place' | 'locked' | 'grid' | 'failed';

/** 줄에서 버리는 의도에 답한다. 기다리던 물음·묶음·모양 명령은 null이다. */
function answer(i: Intent): void {
  if (i.kind === 'probe' || i.kind === 'remember') i.done(null);
  else if (i.kind === 'batch') i.done(null, null);
  else if (i.kind === 'format') i.done(null);
  else if (i.kind === 'pageBreak') i.done?.(false);
  else if (i.kind === 'zoneTool' || i.kind === 'note') i.done(false);
  else if (i.kind === 'memo' || i.kind === 'memoChange' || i.kind === 'anchor') i.done('failed');
  else if (i.kind === 'goto' || i.kind === 'turn' || i.kind === 'leaveZone' || i.kind === 'tidy') i.done();
  else if (i.kind === 'enterZone') i.done('failed');
}

/** 커서가 놓일 곳을 새로 정하는 의도. 이 뒤의 입력은 그곳에 하는 것이다. */
const PLACES: ReadonlySet<Intent['kind']> = new Set(['place', 'goto', 'enterZone', 'leaveZone']);
export const places = (i: Intent): boolean => PLACES.has(i.kind) || lands(i);
/** 끝나야 커서 자리를 아는 의도: 놓는 것과 옮기는 것. 이 뒤에 친 글이 어디에 보일지는 그때 안다. */
const moves = (i: Intent): boolean => places(i) || i.kind === 'move' || (i.kind === 'turn' && i.moves === true);
/** 누른 곳에 무엇이 있는지 묻는 제 차례의 일(`pressTurn`)인가. */
export const lands = (i: Intent): boolean => i.kind === 'turn' && i.lands === true;
/** 글을 고를 수 있는 의도(`turn`은 무엇을 할지 모른다). */
export const picks = (i: Intent): boolean => ['extendTo', 'selectAll', 'turn'].includes(i.kind) || (i.kind === 'goto' && i.upTo !== undefined) || ((i.kind === 'move' || i.kind === 'place') && i.extend);
/** 지금 자리에 하는 입력이 아닌 의도. */
const NOT_INPUT: ReadonlySet<Intent['kind']> = new Set(['probe', 'remember', 'batch', 'tidy', 'turn']);
/** 커서 자리에 하는 일이 아닌 의도(누르기, 물음, 커서를 두는 사진 넣기). `turn`은 그 안에서 넣는 의도를 본다. */
const aside = (i: Intent): boolean => ['place', 'extendTo', 'turn', 'probe', 'remember', 'tidy'].includes(i.kind) || (i.kind === 'batch' && !!i.stay);

export class IntentQueue {
  private items: Intent[] = [];
  private flying: Intent | null = null;
  /** 앞에 세우는 중이면 다음 의도가 설 자리(`front`), 아니면 -1. */
  private frontAt = -1;
  /**
   * 커서 자리에 마지막으로 한 일이 조합하던 글을 그대로 끝맺은 것이다(확정이나 취소). 새로 친 것이 아니다: 누르기나 창 떠나기에
   * 입력기가 스스로 한 것일 수 있어, 사람이 넘겨 둔 화면이 따라가지 않는다(`DocView`). 그 뒤 커서를 놓거나 옮기면 세션이 끈다.
   * 리눅스의 빈 끝은 자모를 지운 것인지 확정의 앞인지 그때 알 수 없어(docs/dev/M2-조사.md 7.6) 둘 다 이것으로 친다.
   */
  settled = false;
  /** 마지막으로 조합하던 글. 그 뒤에 다른 일을 했으면 ''. */
  private composed = '';

  private note(i: Intent): void {
    if (aside(i)) return;
    if (i.kind === 'compose') {
      if (i.text !== '') this.composed = i.text;
      this.settled = i.text === '' && this.composed !== '' && !i.erased;
      return;
    }
    this.settled = i.kind === 'type' && (!!i.later || (this.composed !== '' && i.text === this.composed));
    this.composed = '';
  }

  push(i: Intent): void {
    this.note(i);
    if (this.frontAt >= 0) {
      this.items.splice(this.frontAt++, 0, i);
      return;
    }
    const last = this.items.at(-1);
    // compose는 마지막 것만, compose 뒤의 type은 그 compose를 버린다(편집이 조합 칸을 비운다), 끌기는 마지막 자리만.
    if (last && last.kind === 'compose' && (i.kind === 'compose' || i.kind === 'type')) this.items.pop();
    else if (last && last.kind === 'extendTo' && i.kind === 'extendTo') this.items.pop();
    this.items.push(i);
  }

  /** 날고 있는 것이 있으면 null. 꺼낼 때 앞쪽 연속 type을 하나로 합친다(다음 글 모양이 같은 것끼리만). */
  take(): Intent | null {
    if (this.flying || this.items.length === 0) return null;
    let i = this.items.shift()!;
    if (i.kind === 'type' && !i.later) {
      let text = i.text;
      const pending = i.pending;
      for (let n = this.items[0]; n?.kind === 'type' && !n.later && samePending(n.pending, pending); n = this.items[0]) {
        text += n.text;
        this.items.shift();
      }
      i = pending ? { kind: 'type', text, pending } : { kind: 'type', text };
    }
    this.flying = i;
    return i;
  }

  /** 줄에 남은 의도를 모두 버린다(날고 있는 것은 그대로). */
  clear(): void {
    const dropped = this.items;
    this.items = [];
    dropped.forEach(answer);
  }

  /** 지금 자리에 하려던 입력만 버린다: 커서를 새로 놓는 의도 앞까지. */
  dropInput(): void {
    const n = this.items.findIndex(places);
    const head = this.items.splice(0, n < 0 ? this.items.length : n);
    this.items.unshift(...head.filter((i) => NOT_INPUT.has(i.kind)));
    head.filter((i) => !NOT_INPUT.has(i.kind)).forEach(answer);
  }

  /** `f` 안에서 넣은 의도를 줄 맨 앞에 넣은 차례대로 세운다(제 차례의 일이 낸 의도가 뒤에 온 입력보다 먼저 돈다). */
  front(f: () => void): void {
    this.frontAt = 0;
    try {
      f();
    } finally {
      this.frontAt = -1;
    }
  }

  /** 지금 넣는 의도가 줄 맨 앞에 서는가(제 차례의 일 안이다). */
  get fronting(): boolean {
    return this.frontAt >= 0;
  }

  /** 아직 돌지 않은 조합이 줄에 있는가. */
  get composes(): boolean {
    return this.items.some((i) => i.kind === 'compose' && i.text !== '');
  }

  /** 줄에 섰거나 날고 있는 의도 가운데 그런 것이 있는가. */
  some(f: (i: Intent) => boolean): boolean {
    return (this.flying !== null && f(this.flying)) || this.items.some(f);
  }

  /** 날던 요청이 끝났다. */
  done(): void {
    this.flying = null;
  }

  get busy(): boolean {
    return this.flying !== null;
  }

  /** 줄에 있는 type과 날고 있는 type의 글(미리 보이기용). 커서가 놓이기를 기다리는 글은 뺀다: 아직 보일 자리가 없다. */
  pendingText(): string {
    let s = '';
    for (const i of this.flying ? [this.flying, ...this.items] : this.items) {
      if (moves(i)) break;
      if (i.kind === 'type') s += i.text;
    }
    return s;
  }

  /** 커서가 놓이기를 기다린다: 지금 조합 중인 글이 보일 자리를 아직 모른다. */
  get adrift(): boolean {
    return this.some(moves);
  }

  get size(): number {
    return this.items.length;
  }
}

/**
 * 친 글(`type`·조합 확정)의 명령: 선택 지우기, 넣기, 그리고 다음 글 모양이 있으면 넣은 글만 덮는 글자 모양.
 * 한 요청(묶음 하나, 되돌리기 한 번)으로 보낸다. 모양이 "끔"뿐이어도 보낸다(앞 글자에서 물려받은 모양을 끈다).
 */
export function typeCmds(erase: EditCmd[], at: TextPos, text: string, pending: CharProps | null | undefined): EditCmd[] {
  const cmds: EditCmd[] = [...erase, { kind: 'InsertText', at, text }];
  if (pending && text !== '') cmds.push(pendingCmd(at, text, pending));
  return cmds;
}

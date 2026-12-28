// 바뀐 곳 보기: 저장 카드를 열었을 때만 받은 원본(0번)과 견준다. 견줌은 문단 글(표 칸과 글상자의 글 포함)만 본다
// (핵심부 `history/diff.rs`·`engine/para_text.rs`). 모양·그림·머리말 따위는 보지 못하므로 글은 그만큼만 말한다.
import { BackendError, type AppBackend } from '../backend';
import type { DiffMark, DocId, HistoryDiff, SaveState } from '../protocol';
import { docCaps } from '../format/docCaps';

export const CHANGES_TEXT = {
  busy: '받은 원본과 견주는 중…',
  stale: '견준 뒤에 문서를 고쳤습니다. 저장 상태를 다시 누르면 새로 견줍니다.',
  newDoc: '새로 만든 문서라 견줄 받은 원본이 없습니다.',
  format: '이 형식은 받은 원본과 견주기를 아직 할 수 없습니다.',
  viewOnly: '보기만 되는 문서라 이 앱에서는 고치지 않습니다.',
  notYet: '아직 저장하지 않아 견줄 보관본이 없습니다. 저장하면 견줄 수 있습니다.',
  savedSince: '저장이 끝났습니다. 저장 상태를 다시 누르면 견줍니다.',
  outside: '이 파일이 밖에서 바뀌었습니다. 불러오면 견줄 수 있습니다',
  changedOutside: '파일은 밖에서 바뀌었습니다',
  untouched: '연 뒤로 고치지 않았습니다. 견줄 보관본은 아직 없습니다.',
  noOriginal: '받은 원본 보관본이 없어 견줄 수 없습니다.',
  tooMany: '바뀐 곳이 너무 많아 하나씩 짚지 못합니다.',
  fewer: '이어진 문단은 한 표시로 묶고, 자리를 재지 못한 곳은 표시하지 않습니다.',
  capped: '표시는 앞의 500곳까지만 합니다.',
  unseen: '표나 글상자는 안의 글을 몇 군데 고쳐도 한 곳으로 셉니다. 모양만 바꾼 곳, 그림·머리말·꼬리말·각주·메모·용지는 여기서 세지 않습니다.',
  notInFile: '파일에는 아직 담기지 않았습니다.',
  move: '↑↓ 또는 Enter로 옮기기 · Esc 닫기',
} as const;

/** 견줄 때의 문서 모습(탭 상태에서 뽑는다). */
export interface ChangesDoc {
  docId: DocId;
  format?: string | null;
  newDoc: boolean;
  editable: boolean;
  originalKept: boolean;
  revision: number;
  save: SaveState;
  /** 파일이 밖에서 바뀐 것을 안다: "원본 그대로"라고 하지 않는다. */
  outside?: boolean;
}

export class ChangesSession {
  /** 카드가 열려 견주는 문서. 닫혀 있으면 null. */
  docId = $state<DocId | null>(null);
  busy = $state(false);
  /** 견줄 수 없는 까닭. */
  why = $state<string | null>(null);
  diff = $state<HistoryDiff | null>(null);
  /** 연 뒤로 고치지 않았고 보관본도 없다(지난번에 고친 파일일 수 있어 "원본 그대로"라고 하지 않는다). 견준 때의 수정 번호. */
  untouched = $state<number | null>(null);
  /** 파일(또는 문서)이 받은 원본 그대로다. 견준 때의 수정 번호를 든다. */
  identical = $state<number | null>(null);
  index = $state(0);

  readonly current = $derived<DiffMark | null>(this.diff?.marks[this.index] ?? null);
  private gen = 0;

  constructor(private backend: AppBackend) {}

  close = (): void => {
    this.gen++;
    this.docId = null;
    this.busy = false;
    this.why = null;
    this.diff = null;
    this.identical = null;
    this.untouched = null;
    this.index = 0;
  };

  /** `settle`은 남은 고침을 먼저 보낸다. 그 뒤의 문서 모습은 `doc`이 다시 준다. */
  open = async (doc: ChangesDoc | (() => ChangesDoc | null), settle?: () => Promise<void>): Promise<void> => {
    this.close();
    const gen = this.gen;
    const read = typeof doc === 'function' ? doc : () => doc;
    const first = read();
    if (!first) return;
    this.docId = first.docId;
    if (!first.editable) return void (this.why = CHANGES_TEXT.viewOnly);
    if (first.newDoc) return void (this.why = CHANGES_TEXT.newDoc);
    if (!docCaps(first.format).history) return void (this.why = CHANGES_TEXT.format);
    this.busy = true;
    try {
      await settle?.();
      const d = read();
      if (gen !== this.gen || !d) return;
      if (!d.originalKept && d.revision === 0 && d.save.state === 'saved') return void (this.untouched = d.revision);
      // 탭 상태의 `originalKept`는 저장 직후 잠깐 늦을 수 있어, 보관본이 있는지는 목록으로 본다.
      const { entries } = await this.backend.historyList(d.docId);
      if (gen !== this.gen) return;
      const original = entries.find((e) => e.original);
      if (!original) return void (this.why = d.originalKept ? CHANGES_TEXT.noOriginal : CHANGES_TEXT.notYet);
      // `current`는 지금 파일의 해시가 같다는 뜻이다: 저장까지 끝났으면 견줄 것이 없다.
      if (original.current && d.save.state === 'saved') return void (this.identical = d.revision);
      const diff = await this.backend.historyDiff(d.docId, original.version);
      if (gen !== this.gen) return;
      this.diff = diff;
    } catch (e) {
      if (gen !== this.gen) return;
      this.why = e instanceof BackendError ? e.message : String(e);
    } finally {
      if (gen === this.gen) this.busy = false;
    }
  };

  /** 종이에 보일 답. 견준 뒤에 고쳤으면 null. */
  shown(revision: number): HistoryDiff | null {
    return this.diff && this.diff.revision >= revision ? this.diff : null;
  }

  step = (by: 1 | -1): void => {
    const n = this.diff?.marks.length ?? 0;
    if (n > 0) this.index = (this.index + by + n) % n;
  };
}

/** 핵심부의 띠 상한(`history/diff.rs` `DIFF_MAX_MARKS`). */
const MARKS_MAX = 500;

export interface ChangesLines {
  title: string;
  note: string | null;
  /** 옮겨 다닐 곳 수. 0이면 옮기기 글을 보이지 않는다. */
  count: number;
}

const only = (title: string): ChangesLines => ({ title, note: null, count: 0 });

/** 카드에 적을 글. "원본 그대로"는 저장이 성공한(`saved`) 상태에서만 말한다. */
export function changesLines(s: ChangesSession, doc: Pick<ChangesDoc, 'revision' | 'save' | 'outside'>): ChangesLines {
  if (s.busy) return only(CHANGES_TEXT.busy);
  if (s.why !== null) return only(s.why === CHANGES_TEXT.notYet && doc.save.state === 'saved' ? CHANGES_TEXT.savedSince : s.why);
  if (s.untouched !== null) return only(doc.revision > s.untouched || doc.save.state !== 'saved' ? CHANGES_TEXT.stale : CHANGES_TEXT.untouched);
  if (s.identical !== null) {
    return only(doc.revision > s.identical || doc.save.state !== 'saved' ? CHANGES_TEXT.stale : doc.outside ? CHANGES_TEXT.outside : '원본 그대로');
  }
  const d = s.diff;
  if (!d) return only('');
  if (!s.shown(doc.revision)) return only(CHANGES_TEXT.stale);
  // 띠는 이어진 문단을 묶고 500개에서 끊으며 자리를 못 재면 빠진다: 수는 핵심부가 센 문단 수다.
  const n = d.added + d.changed + d.removed;
  const short = d.tooMany || d.marks.length >= n ? '' : `${d.marks.length >= MARKS_MAX ? CHANGES_TEXT.capped : CHANGES_TEXT.fewer} `;
  const saved = doc.save.state === 'saved';
  const later = doc.save.state === 'pending' || doc.save.state === 'saving';
  const tail = later ? '아직 저장 전입니다' : '저장되지 않았습니다';
  const notInFile = saved || later ? '' : `${CHANGES_TEXT.notInFile} `;
  const title = d.tooMany
    ? CHANGES_TEXT.tooMany
    : n === 0
      ? saved ? (doc.outside ? CHANGES_TEXT.changedOutside : '글은 원본 그대로') : `바뀐 글 없음 · ${tail}`
      : `글이 바뀐 곳 ${n} · ${saved ? (doc.outside ? CHANGES_TEXT.changedOutside : '나머지 글은 원본 그대로') : tail}`;
  return { title, note: notInFile + short + CHANGES_TEXT.unseen, count: d.marks.length };
}

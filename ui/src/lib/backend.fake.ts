// 시험과 화면 개발용 가짜 백엔드. 메모리 안에서만 움직이고 시간은 시계 함수로 잰다.
import { convertTo } from './convert/convertText';
import { BackendError, type AiAt, type AiCancelTarget, type AiDoc, type AiSuggestion, type AppBackend, type ModelStatus, type RecInfo, type RecItem, type RecLine, type RecOpened, type RecStage, type RecStatus, type RecTail, type RecSummary, type SecretProvider, type SecretStatus, type SecretTest, type WipeDone, type WipePlan } from './backend';
import type { PdfExported, PrintOptions, PrintSent, PrinterDuplex, Printers } from './export/types';
import { cellCmdAt, cellSlice, editCell } from './table/cellFake';
import { behindNote, nextPara } from './edit/textCmds';
import { encodeWav } from './rec/wavPcm';
import {
  type UpdateStatus,
  BODY_MIN_HU,
  FIND_MAX_MATCHES,
  FIXED_FONTS,
  USED_COLORS_MAX,
  FIND_QUERY_MAX_CHARS,
  FIND_RECTS_MAX,
  HU_PER_PX,
  INDENT_MAX_HU,
  LEVEL_MAX,
  LINE_PCT_MAX,
  MARGIN_MAX_HU,
  NO_SHADE,
  PAGE_MAX_HU,
  PICTURE_MAX_BYTES,
  PICTURE_CROP_FULL,
  PICTURE_MIN_PX,
  PICTURES_PAGES_MAX,
  TABLES_PAGES_MAX,
  TABLE_MAX_COLS,
  TABLE_MAX_ROWS,
  SPLIT_MAX,
  CELL_PAD_MAX_HU,
  ROW_HEIGHT_MAX_HU,
  ROW_HEIGHT_MIN_HU,
  BORDER_WIDTHS_MM,
  TITLE_ROWS_MAX,
  RATIO_MAX,
  RATIO_MIN,
  SIZE_MAX_HU,
  SIZE_MIN_HU,
  SPACING_MAX,
  SPACING_MIN,
  type DocFormat,
  type NewDocFormat,
  type DataOpened,
  type DefaultsStatus,
} from './protocol';
import type {
  AiPart,
  AiPrepared,
  AiReady,
  LeftOut,
  RichCopy,
  CellsCopy,
  TablePlacement,
  LineEdit,
  RecAudio,
  RecEdited,
  DiffKind,
  DiffMark,
  HistoryCount,
  HistoryDiff,
  HistoryEntry,
  HistoryList,
  HistoryRestored,
  HistorySource,
  HistorySvg,
  AlterOp,
  AppInfo,
  Power,
  Backend,
  BlockKind,
  Caret,
  CaretAt,
  CaretZone,
  CaretRect,
  CaretSpot,
  CharProps,
  CharVals,
  CmdError,
  DocCatalog,
  DocId,
  ErrorCode,
  DocStatus,
  NoEndnote,
  NoNote,
  NotEditableReason,
  ParaProps,
  ParaVals,
  DocSummary,
  SavedAs,
  SavedCopy,
  ConvertNote,
  ConvertReport,
  SessionRestore,
  OutsideReport,
  TabRef,
  RecentList,
  EditCmd,
  EditResult,
  EndnoteShut,
  FileReport,
  FindMatch,
  FindOptions,
  FindRange,
  FindRects,
  FindResult,
  CheckFinding,
  CheckResult,
  DocDue,
  DocBrief,
  FormBlank,
  FormFilled,
  FormSheet,
  DocDues, DocSource,
  BookmarkItem,
  DocBookmarks,
  DocMemos,
  LinkAt,
  Memo,
  NoMemo,
  FormatState,
  PageSetup,
  MarginKind,
  Motion,
  Moved,
  OpenStage,
  PageBox,
  PageNumberState,
  DocTables,
  PagePictures,
  PageSvg,
  PagesInfo,
  PicFormat,
  PicInfo,
  PicItem,
  PickedPictures,
  PicRef,
  Placement,
  SaveState,
  Selection,
  SelRect,
  SlotAt,
  CellAt,
  CellAlign,
  CellRange,
  CellSel,
  BoxLook,
  PicCrop,
  PicShape,
  CaptionInfo,
  CaptionSet,
  CaptionSide,
  CellStep,
  ControlShift,
  TableCellBox,
  TableItem,
  TableRef,
  TextPos,
  ZoneCmd,
  ZoneInfo,
} from './protocol';

export interface FakeDoc {
  name: string;
  pages: PageBox[];
  openMs?: number;
  error?: CmdError;
  /** 쪽을 그리다 엔진이 패닉한 문서(핵심부가 문서를 failed로 바꾼 뒤의 모습). `panic(docId)`가 켠다. */
  panicked?: boolean;
  svg?: (page: number) => string;
}

/** 마크다운의 줄 안 코드는 값 표(`CharVals`)에 없어 켜졌을 때만 곁에 둔다. */
type FakeChar = CharVals & { code?: true };

/** 문단 하나의 모양. 값 객체는 바꾸지 않고 새로 만들어 갈아 끼운다(되돌리기 기록이 배열만 얕게 복사해 쓴다). */
interface FakeParaShape {
  /** 글자(스칼라)마다 하나. 길이는 문단 글자 수와 같다. */
  chars: FakeChar[];
  /** 빈 문단·문단 끝에 새로 칠 글자가 물려받는 모양. */
  tail: FakeChar;
  para: ParaVals;
  style: number;
  /** 쪽 나누기로 새 쪽에서 시작하는 문단. */
  pageBreak: boolean;
  /** 마크다운 문단의 종류. 없으면 본문. */
  block?: BlockKind;
  /** 문서의 쪽 번호(첫 문단에만 둔다: 가짜 문서는 구역이 하나다). 없으면 undefined. */
  number?: Pick<PageNumberState, 'pos' | 'style' | 'dash'>;
}

/** 답의 커서를 각주 번호 뒤에 세운다. */
const beside = (r: EditResult, after?: number): EditResult => (after === undefined ? r : { ...r, caret: { ...r.caret, after } });

/** 문서마다 달라질 수 있는 목록 설정(시험 손잡이 `configureFormat`). */
interface FormatCfg {
  bullet: number | null;
  numbering: number | null;
  fontAddable: boolean;
}

/** 용지와 여백 값(구역은 하나뿐이다). 쪽 크기에는 비치고 글 자리에는 비치지 않는다. */
type FakePage = Pick<PageSetup, 'width' | 'height' | 'landscape' | 'margins'>;
const A4: FakePage = {
  width: 59528, height: 84188, landscape: false,
  margins: { left: 8504, right: 8504, top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 },
};
/** `configurePage`로 정하는 것: 구역이 여럿인 문서, 맞쪽 제본의 짝수 쪽, 넓은 표, 잠긴 구역의 흉내. */
type PageCfg = Partial<Pick<PageSetup, 'section' | 'sections' | 'mirrored' | 'wide' | 'locked'>>;

/** 가짜 문서의 머리말(꼬리말) 하나(`setMargin`). 글 말고는 핵심부 답의 값을 그대로 정한다. */
export interface FakeMargin {
  paras: string[];
  /** 문단마다의 모양. 없으면 모두 처음 값이다. */
  shapes?: FakeParaShape[];
  /** 없으면 양쪽. */
  apply?: 'both' | 'odd' | 'even';
  inherited?: boolean;
  locked?: boolean;
  /** 앞에 같은 것이 또 있어 못 고친다. */
  later?: boolean;
  /** 감춘 쪽들(0부터). */
  hiddenOn?: number[];
  /** 표 칸 안에 놓여 들어갈 수 없다. */
  inTable?: boolean;
  /** 글은 고칠 수 있어도 지우기·홀짝·첫 쪽 감추기는 못 한다(`ZoneInfo.canArrange`). */
  fixed?: boolean;
  /** 표나 그림이 들었다: 홀짝으로 나눌 수 없다. */
  objects?: boolean;
  /** 각주(`setNotes`)와 글상자(`setBox`)만: 그것이 달린 자리. */
  mark?: FakeMark;
  /** 글상자만: 쪽 안의 왼쪽 위(px)와 보이는 줄 수. 넘친 줄에는 커서 네모가 없다. */
  frame?: { x: number; y: number; lines: number; cols?: number };
  /** 글상자만: 놓은 법(없으면 글 위에). */
  placement?: Placement;
  /** 글상자만: 선과 배경(없으면 가는 검은 실선과 흰 바탕). */
  look?: BoxLook;
  /** 각주 대신 미주다(글만 고친다). `shut`은 누르면 답하는 까닭이고, 칸('place')과 문서 배치('layout')면 들어가지 못한다. */
  end?: boolean;
  shut?: EndnoteShut;
}

/** 각주 번호가 달린 자리: 본문이나 본문 표의 칸(`cell` 한 걸음). 칸의 글은 가짜 문서가 고치지 않아 칸의 번호는 움직이지 않는다. */
export interface FakeMark {
  para: number;
  offset: number;
  cell?: CellStep[];
}
const markPos = ({ para, offset, cell }: FakeMark): TextPos => ({ section: 0, para, offset, cell: cell ?? [] });
const boxRef = (at: FakeMark): PicRef => ({ section: 0, para: at.para, cell: at.cell ?? [], control: BOX_CONTROL });
const samePath = (a: CellStep[], b: CellStep[]): boolean => JSON.stringify(a) === JSON.stringify(b);

/** 가짜 문서의 글상자 하나(`setBox`). */
export type FakeBox = Required<Pick<FakeMargin, 'paras' | 'mark' | 'frame'>> & Pick<FakeMargin, 'locked' | 'placement' | 'look'>;

/** 가짜 문서의 각주 하나(`setNotes`). 첫 문단의 글은 핵심부처럼 번호 자리표와 빈칸 두 글자로 시작한다. */
export type FakeNote = Required<Pick<FakeMargin, 'paras' | 'mark'>> & Pick<FakeMargin, 'locked' | 'end' | 'shut'>;

/** 새로 만들기와 첫 쪽 감추기의 답(`setZoneRules`). 없으면 만들 수 있고, 구역 정의가 감추지 않는다. */
export interface FakeZoneRules {
  canMake?: boolean;
  /** 구역 정의가 첫 쪽에서 감춘다. */
  firstFixed?: boolean;
  /** 각주의 번호를 다르게 매긴 문서: 각주를 넣거나 지울 수 없다. */
  oddNumbers?: boolean;
  /** 미주를 넣거나 지울 수 없는 문서: 배치('layout')나 번호 매기기('numbers') 탓. */
  endnotes?: 'layout' | 'numbers';
  /** 미주를 지우면 안의 그림이 잠긴 그림의 번호를 당긴다: 넣을 수는 있고 지울 수는 없다. */
  endnoteKept?: boolean;
}

/** 홀짝을 나누면 짝수 쪽용은 `…Even`에 놓인다. */
type MarginSlot = MarginKind | 'headerEven' | 'footerEven';
const MARGIN_SLOTS = ['header', 'headerEven', 'footer', 'footerEven'] as const;
/** 각주는 번호가 달린 문단(본문이나 칸)의 컨트롤이다. */
type NoteSlot = `note${number}`;
/** 머리말·꼬리말에 놓인 표의 칸(`setMarginCells`). 순번은 칸 번호다. */
type CellSlot = `${MarginKind}Cell${number}`;
type Slot = MarginSlot | NoteSlot | CellSlot | 'box';
/** 그 표는 머리말 첫 문단의 이 컨트롤이고, 칸들은 글의 오른쪽에 나란히 놓인다(px). */
const MARGIN_TABLE = { control: 0, x: 300, width: 100 } as const;
const cellOf = (s: Slot): number | null => (/Cell\d+$/.test(s) ? Number(s.split('Cell')[1]) : null);
const NOTE_CONTROL = 100;
/** 글상자는 그것이 달린 문단(본문이나 칸)의 컨트롤이다. */
const BOX_CONTROL = 80;
/** 새 글상자의 선과 배경. */
/** 캡션을 바꾼 뒤의 것(핵심부와 같은 규칙). */
function captioned(now: CaptionInfo | undefined, set: CaptionSet | null, side: CaptionSide): CaptionInfo | undefined {
  if (set === null) return undefined;
  if (now?.fixed) throw fail('BAD_ARGS');
  return { text: (set.text ?? now?.text ?? '').trim(), side: set.side ?? now?.side ?? side, fixed: false };
}

const UNSHAPED: PicShape = { crop: { left: 0, top: 0, right: 0, bottom: 0 }, angle: 0, flip: { horz: false, vert: false } };
const BOX_LOOK: BoxLook = { line: { style: 'solid', width: 1, color: '#000000' }, fill: '#ffffff', fancy: false };
/** 글상자의 너비(글자 수). */
const BOX_COLS = 20;
/** 각주 첫 문단에서 커서가 설 수 있는 가장 앞 글자(번호 자리표와 빈칸 뒤). */
export const FAKE_NOTE_START = 2;
const isNote = (s: Slot | null): s is NoteSlot => !!s?.startsWith('note');
const zoneOf = (s: Slot): CaretZone => (isNote(s) ? 'footnote' : s === 'box' ? 'textBox' : slotKind(s));
const isMarginZone = (z: CaretZone): z is MarginKind => z === 'header' || z === 'footer';
const notesIn = (margins: EditModel['margins']): FakeNote[] => (Object.keys(margins ?? {}) as Slot[]).filter(isNote).sort((a, b) => Number(a.slice(4)) - Number(b.slice(4))).map((k) => margins![k] as FakeNote);
/** 각주들을 바꿔 끼운다. 순번은 놓인 차례다(핵심부가 다시 매기는 번호와 같다). */
const withNotes = (margins: EditModel['margins'], notes: FakeNote[]): NonNullable<EditModel['margins']> => ({
  ...Object.fromEntries(Object.entries(margins ?? {}).filter(([k]) => !isNote(k as Slot))),
  ...Object.fromEntries(notes.map((n, i) => [`note${i}`, n])),
});
/** 본문을 고친 뒤 번호가 달린 자리. 번호 자리에 넣은 글은 번호 앞에 들어간다(`InsertTextAfter`는 그 각주까지는 뒤에).
 *  걸쳐 지운 문단들 사이에 든 번호는 `null`(함께 사라진다). `paras`는 고치기 전의 문단들이다. */
function movedMark(mark: FakeMark, i: number, c: EditCmd, paras: string[]): FakeMark | null {
  const { para, offset } = mark;
  if (mark.cell) return mark;
  if (c.kind === 'InsertText' || c.kind === 'InsertTextAfter') {
    const stays = c.at.para !== para || offset < c.at.offset || (c.kind === 'InsertTextAfter' && offset === c.at.offset && NOTE_CONTROL + i <= c.control);
    return stays ? mark : { para, offset: offset + cpLen(c.text) };
  }
  if (c.kind === 'SplitParagraph') return para < c.at.para || (para === c.at.para && offset < c.at.offset) ? mark : para > c.at.para ? { para: para + 1, offset } : { para: para + 1, offset: offset - c.at.offset };
  if (c.kind === 'JoinWithPrevious' && c.at.para > 0 && para >= c.at.para) return { para: para - 1, offset: para === c.at.para ? cpLen(paras[para - 1]) + offset : offset };
  if (c.kind === 'DeleteRange' && c.from.para === c.to.para) return para !== c.from.para || offset <= c.from.offset ? mark : { para, offset: Math.max(c.from.offset, offset - (c.to.offset - c.from.offset)) };
  if (c.kind === 'DeleteRange' && para >= c.from.para) {
    if (para === c.from.para) return { para, offset: Math.min(offset, c.from.offset) };
    if (para < c.to.para) return null;
    return para === c.to.para ? { para: c.from.para, offset: c.from.offset + Math.max(0, offset - c.to.offset) } : { para: para - (c.to.para - c.from.para), offset };
  }
  return mark;
}
/** 지우거나 이은 뒤 커서가 설 자리(고치기 전의 자리로). 거기 달린 번호가 있으면 커서는 그 뒤다(핵심부의 `before_cut`). */
const cutSpot = (c: EditCmd, paras: string[]): FakeMark | null =>
  c.kind === 'DeleteRange' ? c.from : c.kind === 'JoinWithPrevious' && c.at.para > 0 ? { para: c.at.para - 1, offset: cpLen(paras[c.at.para - 1]) } : null;
/** 묶음을 되돌린 뒤와 다시 한 뒤 커서가 그 뒤에 설 번호(핵심부의 `after_before`와 `before_cuts`). `cut`은 하기 전 첫 명령의 자리에 달린 마지막 번호, `side`는 처음 한 뒤의 것. */
const historySides = (cmds: EditCmd[], cut?: number, side?: number): Snapshot['sides'] => {
  // 빈 넣기는 기록에 남지 않는다.
  const [first, ...rest] = cmds.filter((c) => (c.kind !== 'InsertText' && c.kind !== 'InsertTextAfter') || c.text !== '');
  if (first?.kind === 'InsertTextAfter') return { before: first.control };
  if (first?.kind === 'JoinWithPrevious') return rest.length > 0 ? {} : { after: side };
  if (first?.kind !== 'DeleteRange') return {};
  // 지운 자리에 바로 넣은 것(빈 것도)이 번호의 어느 쪽에서부터 골랐는지 말한다(핵심부의 `chosen_side`).
  const put = cmds[1];
  const told = (put?.kind === 'InsertText' || put?.kind === 'InsertTextAfter' || put?.kind === 'SplitParagraph') && put.at.para === first.from.para && put.at.offset === first.from.offset;
  return { before: !told ? cut : put.kind === 'InsertTextAfter' ? put.control : undefined, after: rest.every((c) => c.kind === 'DeleteRange') ? side : undefined };
};
/** 번호 앞의 자리면 번호 뒤. `p`는 그 문단 목록의 자리다. */
const afterNumber = (s: Slot | null, p: TextPos): TextPos => (isNote(s) && p.para === 0 ? at0(0, Math.max(p.offset, FAKE_NOTE_START)) : p);
const slotKind = (s: MarginSlot | CellSlot): MarginKind => (s.startsWith('header') ? 'header' : 'footer');
const slotsOf = (which: MarginKind) => [which, `${which}Even`] as const;
/** 머리말·꼬리말은 문단 0의 컨트롤이다(표·그림의 순번과 겹치지 않는 수). 짝수 쪽용은 홀수 쪽용 바로 뒤다. */
const MARGIN_CONTROL = { header: 90, headerEven: 91, footer: 92, footerEven: 93 } as const;
/** 가짜 문서의 필드 글자(글자 하나로 센다). 종이에는 값으로 그린다. */
export const FAKE_FIELD = { page: '\uE000', pages: '\uE001' } as const;
/** 여백 끝에서 첫 줄까지(px). */
const MARGIN_PAD = 20;
/** 머리말 안 자리 ↔ 그 문단 목록의 자리. */
const innerPos = (p: TextPos): TextPos => at0(p.cell.at(-1)!.para, p.offset);
const outerPos = (which: Slot, p: TextPos, host: FakeMark = { para: 0, offset: 0 }): TextPos => {
  const cell = cellOf(which);
  const control = isNote(which) ? NOTE_CONTROL + Number(which.slice(4)) : which === 'box' ? BOX_CONTROL : MARGIN_CONTROL[cell === null ? (which as MarginSlot) : slotKind(which as CellSlot)];
  const own = { control, cell: 0, para: cell === null ? p.para : 0 };
  return { section: 0, para: host.para, offset: p.offset, cell: cell === null ? [...(host.cell ?? []), own] : [own, { control: MARGIN_TABLE.control, cell, para: p.para }] };
};

/** 편집 가능한 가짜 문서의 모형. 본문 문단만 있고 표 칸은 없다. */
interface EditModel {
  /** 머리말·꼬리말(`setMargin`)과 각주(`setNotes`), 글상자(`setBox`). */
  margins?: Partial<Record<Slot, FakeMargin>>;
  zoneRules?: FakeZoneRules;
  /** 머리말·꼬리말에 들어온 쪽(핵심부 `zone_page`). 본문이나 칸의 자리를 물으면 잊는다. */
  zonePage?: number | null;
  /** 임시 글이 없는 문서. */
  paragraphs: string[];
  /** 문단마다 글자·문단 모양과 스타일(`paragraphs`와 같은 길이). */
  shapes: FakeParaShape[];
  initialShapes: FakeParaShape[];
  page: FakePage;
  /** 문서 글꼴 표에 있는 이름. */
  fonts: Set<string>;
  cfg: FormatCfg;
  /** 문서 안의 그림(문서 순서). */
  pics: FakePic[];
  /** 본문 표(문단 번호 순서). 칸 안 표는 칸의 `inner`에 든다. */
  tables: FakeTable[];
  initial: string[];
  revision: number;
  compose: { at: TextPos; text: string } | null;
  undo: Snapshot[];
  redo: Snapshot[];
  save: SaveState;
  originalKept: boolean;
  /** 첫 고침에서 보기만으로 바뀐 문서(핵심부의 NOT_PRESERVABLE 전환 흉내). */
  viewOnly?: NotEditableReason;
  /** 다음 doc_edit에서 보기만으로 바뀐다(`switchViewOnlyOnNextEdit`). */
  viewOnlyNext?: boolean;
  /** 첫 문단의 표·그림 앞에 끼워 넣은 쪽 컨트롤(`pageControls`). 처음부터 있던 것은 다른 문단의 것으로 친다. */
  front: string[];
  /** 지난 모습 기록(M3g). 처음 쓸 때 만든다. */
  hist?: Hist;
}

/** 지난 모습 하나. 0번은 받은 원본이다. 모형은 문단 글만 든다. */
interface FakeVersion {
  version: number;
  atMs: number;
  paras: string[];
  sources: HistorySource[];
  readable: boolean;
}

/** 문서 하나의 기록. `versions`는 오래된 것부터, 받은 원본이 있으면 맨 앞이다. */
interface Hist {
  versions: FakeVersion[];
  /** 다음 모습 번호(늘기만 한다). */
  next: number;
  /** 지금 파일에 든 문단 글(마지막으로 열거나 저장한 것). `current` 표시의 기준. */
  disk: string[];
  /** 저장되지 않은 고침의 출처. */
  pending: Set<HistorySource>;
  /** 마지막 저장에서 기록을 남기지 못했다. */
  failed: boolean;
}

const SOURCE_ORDER: HistorySource[] = ['typed', 'replace', 'restore', 'revert', 'ai', 'check'];
const sortSources = (s: Iterable<HistorySource>): HistorySource[] => {
  const set = new Set(s);
  return SOURCE_ORDER.filter((x) => set.has(x));
};
const sameParas = (a: string[], b: string[]): boolean => a.length === b.length && a.every((t, i) => t === b[i]);

/** 견주기 한도: 칸 수(문단 수 곱)와 띠 수. 넘으면 `tooMany`. */
const DIFF_MAX_CELLS = 4_000_000;
const DIFF_MAX_MARKS = 500;
/** 가짜 쪽 좌표: 한 쪽 안에서 문단 i → y = 40 + 24*i, 높이 24. */
const DIFF_ORIGIN_Y = 40;
const DIFF_ROW = 24;

/** 문단 글 견주기(LCS). 같은 자리에서 맞선 빠짐·더함은 짝지어 `changed`로 센다. 한도를 넘으면 null. */
function diffParas(past: string[], now: string[]): { kind: DiffKind; para: number; n: number }[] | null {
  const a = past.length;
  const b = now.length;
  if ((a + 1) * (b + 1) > DIFF_MAX_CELLS) return null;
  const w = b + 1;
  const t = new Uint32Array((a + 1) * w);
  for (let i = a - 1; i >= 0; i--) {
    for (let j = b - 1; j >= 0; j--) {
      t[i * w + j] = past[i] === now[j] ? t[(i + 1) * w + j + 1] + 1 : Math.max(t[(i + 1) * w + j], t[i * w + j + 1]);
    }
  }
  const matches: [number, number][] = [];
  for (let i = 0, j = 0; i < a && j < b; ) {
    if (past[i] === now[j]) matches.push([i++, j++]);
    else if (t[(i + 1) * w + j] >= t[i * w + j + 1]) i++;
    else j++;
  }
  matches.push([a, b]);
  const items: { kind: DiffKind; para: number; n: number }[] = [];
  let pp = 0;
  let pn = 0;
  for (const [mi, mj] of matches) {
    const removed = mi - pp;
    const added = mj - pn;
    const pair = Math.min(removed, added);
    for (let k = 0; k < pair; k++) items.push({ kind: 'changed', para: pn + k, n: 1 });
    for (let k = pair; k < added; k++) items.push({ kind: 'added', para: pn + k, n: 1 });
    if (removed > pair) items.push({ kind: 'removed', para: Math.max(0, Math.min(mj, b - 1)), n: removed - pair });
    pp = mi + 1;
    pn = mj + 1;
  }
  return items;
}

/** 가짜 그림 하나. `para`·`offset`이 글 자리, 같은 문단 안의 컨트롤 순번은 배열 순서(안정 정렬). */
interface FakePic {
  para: number;
  offset: number;
  name: string;
  info: PicInfo;
  /** HWPUNIT. */
  width: number;
  height: number;
  placement: Placement;
  /** 떠 있는 그림의 글 자리 기준 오프셋(HWPUNIT). 글자처럼이면 0. */
  dx: number;
  dy: number;
  /** 잘리고 돌아간 모양. 없으면 그대로인 그림이다. */
  shape?: PicShape;
  caption?: CaptionInfo;
}

/** 한 번의 doc_edit가 적용되는 작업 사본. */
interface Work {
  paras: string[];
  shapes: FakeParaShape[];
  page: FakePage;
  fonts: Set<string>;
  cfg: FormatCfg;
  /** 잠겨서 건너뛴 문단 수(요청 전체). */
  skipped: number;
  /** 모양 명령만 여럿인 요청(고른 칸마다): 모두 잠긴 명령은 건너뛴다. */
  looks: boolean;
  /** 문단이 모두 잠겨 아무것도 하지 않은 모양 명령 수. 요청의 명령이 모두 그러면 PART_LOCKED다. */
  shut: number;
  /** `PasteFormat`이 이 문서에 없어 뺀 것. */
  leftOut: LeftOut[];
  pics: FakePic[];
  picture: PicRef | null;
  tables: FakeTable[];
  /** 이 요청의 표 명령이 남긴 칸 선택(없으면 null). */
  cells: CellSel | null;
}

/** 문서에 있는 쪽 컨트롤: 쪽 번호, 머리말·꼬리말, 첫 쪽 감추기. */
const pageControls = (m: Pick<EditModel, 'shapes' | 'margins'>): string[] => [
  ...(m.shapes[0].number ? ['number'] : []),
  ...MARGIN_SLOTS.filter((s) => m.margins?.[s]),
  ...(MARGIN_SLOTS.some((s) => m.margins?.[s]?.hiddenOn?.includes(0)) ? ['hide'] : []),
];

/** 푼 `PasteRich`: 글 명령들과, 다 넣은 뒤 그 글에 모양을 입히는 일(`own`은 그 문단 목록의 자리로 바꾼다). */
interface Unfolded {
  cmds: EditCmd[];
  lay(w: Work, own: (p: TextPos) => TextPos): void;
}

const withLeft = (r: EditResult, w: Work): EditResult => (w.leftOut.length > 0 ? { ...r, leftOut: w.leftOut } : r);

/** 글에 걸린 링크와 책갈피. */
interface FakeAnchors { links: { start: TextPos; end: TextPos; address: string }[]; marks: BookmarkItem[] }

interface Snapshot {
  /** 메모 달기가 바꾼 목록. */
  memos?: { before: Memo[]; after: Memo[] };
  /** 링크와 책갈피의 명령이 바꾼 목록. */
  anchors?: { before: FakeAnchors; after: FakeAnchors };
  before: string[];
  after: string[];
  picsBefore: FakePic[];
  picsAfter: FakePic[];
  tablesBefore: FakeTable[];
  tablesAfter: FakeTable[];
  shapesBefore: FakeParaShape[];
  shapesAfter: FakeParaShape[];
  pageBefore: FakePage;
  pageAfter: FakePage;
  caretBefore: TextPos;
  caretAfter: TextPos;
  /** 되돌리기·다시 하기의 답이 보던 자리를 지키라고 한다(쪽 번호·용지만 고친 묶음). */
  stay: boolean;
  /** 머리말·꼬리말을 고친 묶음이면 그 앞뒤. */
  margins?: { before: EditModel['margins']; after: EditModel['margins'] };
  /** 앞뒤 커서의 `Caret.after`(각주). */
  sides?: { before?: number; after?: number };
  /** 쪽 컨트롤을 넣거나 뺀 묶음이면 그 앞뒤(`EditModel.front`). */
  front?: { before: string[]; after: string[] };
  /** 만들기 묶음: 끝 자리에서 바로 이어 친 글은 여기에 합친다(핵심부와 같다). */
  making?: boolean;
  /** 커서를 지키는 묶음(`docEdit`의 `caret`)의 명령. */
  held?: EditCmd[];
}

interface Entry {
  docId: DocId;
  doc: FakeDoc;
  startedAt: number;
  model?: EditModel;
  /** 이 앱에서 만든 문서면 있다(M3f). `number`는 `새 문서 N`의 N. */
  newDoc?: { untitled: boolean; number: number; format: NewDocFormat };
}

/** 편집 모형의 수치. 뒤 작업자가 좌표를 계산할 때 쓴다. */
export const FAKE_MODEL = {
  pageWidth: 794,
  pageHeight: 1123,
  parasPerPage: 20,
  charWidth: 10,
  lineHeight: 20,
  originX: 72,
  originY: 72,
} as const;

/** 문서 한글 글꼴(카탈로그 글꼴 후보의 맨 앞). */
const BASE_FONT = '함초롬바탕';
const DEFAULT_CHAR: CharVals = {
  font: BASE_FONT, size: 1000, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100,
  strike: false, shade: NO_SHADE,
};
const DEFAULT_PARA: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
/** 시험 문서의 문단 스타일 셋. 스타일을 입히면 문단 모양과 글자 크기·굵기가 이 값으로 바뀐다(머리 종류·수준은 그대로). */
const STYLES: { id: number; name: string; para: ParaVals; size: number; bold: boolean }[] = [
  { id: 0, name: '본문', para: DEFAULT_PARA, size: 1000, bold: false },
  { id: 1, name: '제목 1', para: { ...DEFAULT_PARA, align: 'left', spaceBefore: 1000, spaceAfter: 500 }, size: 1600, bold: true },
  { id: 2, name: '제목 2', para: { ...DEFAULT_PARA, align: 'left', spaceBefore: 500 }, size: 1300, bold: true },
];
const ALIGNS: ReadonlySet<string> = new Set(['left', 'center', 'right', 'justify', 'distribute', 'split']);
const DEFAULT_CFG: FormatCfg = { bullet: 1, numbering: 1, fontAddable: true };

const newShape = (n: number): FakeParaShape => ({
  chars: Array.from({ length: n }, () => DEFAULT_CHAR), tail: DEFAULT_CHAR, para: DEFAULT_PARA, style: 0, pageBreak: false,
});
/** 쪽마다 첫 문단 번호: 문단 `parasPerPage`개마다, 그리고 쪽 나누기가 켜진 문단에서 새 쪽이 시작한다. */
const pageStarts = (shapes: FakeParaShape[]): number[] => {
  const out = [0];
  shapes.forEach((s, i) => {
    if (i > 0 && (s.pageBreak || i - out[out.length - 1] >= FAKE_MODEL.parasPerPage)) out.push(i);
  });
  return out;
};
/** 글상자가 놓인 쪽. 없으면 -1. */
const boxPage = (m: EditModel): number => {
  const at = m.margins?.box?.mark?.para;
  return at === undefined ? -1 : pageStarts(m.shapes).findLastIndex((s) => s <= at);
};
/** 그 쪽의 그림·표 위에 그려진 글상자의 네모. 글상자는 늘 위에 그려진 것으로 친다. */
const boxesOver = (m: EditModel, page: number): [number, number, number, number][] => {
  const f = m.margins?.box?.frame;
  return f && boxPage(m) === page ? [[f.x, f.y, (f.cols ?? BOX_COLS) * FAKE_MODEL.charWidth, f.lines * FAKE_MODEL.lineHeight]] : [];
};
const cloneShapes = (s: FakeParaShape[]): FakeParaShape[] => s.map((x) => ({ ...x, chars: [...x.chars] }));
const inRange = (v: unknown, lo: number, hi: number): v is number => typeof v === 'number' && Number.isInteger(v) && v >= lo && v <= hi;
/** 값마다 모두 같으면 그 값, 다르면 null. */
function mixOf<T extends object>(list: T[]): { [K in keyof T]: T[K] | null } {
  const out: Record<string, unknown> = {};
  const first = list[0];
  for (const k of Object.keys(first) as (keyof T & string)[]) {
    const a = JSON.stringify(first[k]);
    out[k] = list.every((x) => JSON.stringify(x[k]) === a) ? first[k] : null;
  }
  return out as { [K in keyof T]: T[K] | null };
}

/** 글자·문단 모양과 스타일, 서식 붙이기. */
const isLook = (c: EditCmd): c is Extract<EditCmd, { kind: 'FormatChars' | 'FormatParas' | 'ApplyStyle' | 'PasteFormat' }> =>
  c.kind === 'FormatChars' || c.kind === 'FormatParas' || c.kind === 'ApplyStyle' || c.kind === 'PasteFormat';

const cp = (s: string): string[] => Array.from(s);
const cpLen = (s: string): number => cp(s).length;
const at0 = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

/** 낱말 경계(핵심부 `caret/word.rs`의 규칙). `stops`는 글 사이에 놓인 개체의 자리. 그쪽에 글자가 없으면 null. */
function wordEdge(text: string, offset: number, right: boolean, stops: number[]): number | null {
  const kinds = cp(text).map((c) => (/\s/u.test(c) ? 'blank' : /[\p{L}\p{M}\p{N}]/u.test(c) ? 'letter' : 'sign'));
  const step = right ? 1 : -1;
  const next = (at: number) => kinds[right ? at : at - 1];
  if (!next(offset)) return null;
  let at = offset;
  let last: string;
  do {
    last = next(at);
    at += step;
  } while (next(at) && !stops.includes(at) && (next(at) === last || (right ? next(at) : last) === 'blank'));
  return at;
}
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

const MESSAGES = {
  NOT_FOUND: '파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.',
  READ_FAILED: '파일을 읽을 수 없습니다. 읽기 권한을 확인해 주세요.',
  UNKNOWN_DOC: '이미 닫힌 문서입니다.',
  NOT_READY: '문서를 아직 여는 중입니다.',
  PAGE_OUT_OF_RANGE: '없는 쪽입니다.',
  FORBIDDEN: '내부 오류입니다(코드: FORBIDDEN).',
  ENGINE_PANIC: '이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다.',
  NOT_EDITABLE: '이 문서는 아직 고칠 수 없습니다.',
  MD_EDIT_UNSUPPORTED: '마크다운으로 적을 수 없는 서식입니다.',
  ODT_EDIT_UNSUPPORTED: 'ODT 원본 서식대로 적을 수 없는 고침입니다. 문서는 고치기 전 그대로입니다.',
  BAD_POSITION: '커서 위치가 맞지 않습니다. 문서를 다시 눌러 주세요.',
  EDIT_FAILED: '이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다.',
  NO_ORIGINAL: '받은 원본을 보관함에서 찾을 수 없습니다.',
  BAD_ARGS: '요청이 맞지 않습니다.',
  PART_LOCKED: '이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.',
  FONT_NOT_FOUND: '그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.',
  FONT_NOT_ALLOWED: '이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다.',
  NO_BULLET: '이 문서에는 글머리표 모양이 없습니다.',
  NO_NUMBERING: '이 문서에는 번호 모양이 없습니다.',
  STYLE_NOT_FOUND: '그런 스타일이 없습니다. 목록에서 골라 주세요.',
  PICTURE_FORMAT: '이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.',
  PICTURE_TOO_LARGE: '그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.',
  PICTURE_UNRENDERABLE: '이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.',
  PDF_FAILED: 'PDF를 만들지 못했습니다. 파일은 그대로입니다.',
  PAGE_RANGE: '쪽 범위를 확인해 주세요. 예: 1-3, 5',
  NO_PRINTER: '프린터가 없습니다. PDF로 저장해 보세요.',
  PRINT_FAILED: '인쇄하지 못했습니다. 프린터 상태를 확인해 주세요.',
  PRINTER_SILENT: '프린터 목록을 읽지 못했습니다. 잠시 뒤 다시 열어 주세요.',
  PRINT_UNSURE: '프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.',
  WRITE_FAILED: '파일을 쓰지 못했습니다.',
  CONVERT_FAILED: '다른 형식으로 바꾸지 못해 파일을 만들지 않았습니다. 이 문서는 그대로입니다.',
  CONVERT_STALE: '그사이 문서를 고쳐서 달라지는 것을 다시 살펴봐야 합니다.',
  NO_HEADINGS: "차례에 담을 제목이 없습니다. 제목 문단에 '개요 1' 같은 개요 스타일을 먼저 입혀 주세요.",
  NO_TOC: '새로 고칠 차례가 없습니다. 차례를 넣을 자리에서 /차례를 입력해 주세요.',
  NO_FILE_PANEL: '맥이 파일 창을 띄우지 못했습니다. 잠시 뒤 다시 해 보고, 그래도 안 되면 빛글을 껐다 켜 주세요. 문서는 이 창에 끌어다 놓아도 열립니다.',
  NAME_TAKEN: '그 이름의 파일이 이미 있습니다. 다른 이름을 적거나, 덮어쓰려면 확장자까지 적어 주세요.',
  CELLS_NOT_RECT: '네모 모양으로 고른 칸만 합칠 수 있습니다.',
  LAST_ROW: '표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  LAST_COL: '표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  TABLE_SIZE: '표는 1x1부터 200x20까지 만들 수 있습니다.',
  TABLE_TOO_NARROW: '칸이 너무 좁아져서 할 수 없습니다.',
  SIDE_EFFECT_LOCKED: '고칠 수 없는 다른 곳이 함께 바뀌어 그대로 두었습니다.',
  HISTORY_UNREADABLE: '이 모습은 읽을 수 없습니다.',
  RESTORE_BLOCKED: '저장할 수 없는 상태라 돌아가지 않았습니다. 저장 상태를 먼저 확인해 주세요.',
  NO_TRANSCRIPT: '받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요.',
  ZONE_UNSUPPORTED: '머리말·꼬리말·각주·미주 안에서는 아직 할 수 없는 일입니다. 문서는 그대로입니다.',
} as const;

const unknownCommand = () =>
  new BackendError({ code: 'UNKNOWN_COMMAND', message: '내부 오류입니다(코드: UNKNOWN_COMMAND).' });
const staleAi = () => new BackendError({ code: 'AI_STALE', message: '문서가 바뀌어 제안을 버렸습니다.' });
const fail = (code: keyof typeof MESSAGES) => new BackendError({ code, message: MESSAGES[code] });

const PICTURE_MAX_SIDE_PX = 30000;
/** 넣지 않은 그림을 그림 표에 남기는 수(핵심부 `PICTURE_STORE_SPARE`). */
const PICTURE_STORE_SPARE = 8;
const PICTURE_MIN_HU = PICTURE_MIN_PX * HU_PER_PX;
/** 종이 글 너비(px): 쪽 너비에서 양쪽 여백을 뺀 것. */
const TEXT_WIDTH_PX = FAKE_MODEL.pageWidth - 2 * FAKE_MODEL.originX;

/** SHA-256(16진 64글자). 그림 이름은 바이트 해시다(핵심부와 같은 규칙). */
function sha256Hex(data: Uint8Array): string {
  const K = new Uint32Array(64);
  for (let i = 0, n = 2; i < 64; n++) {
    let prime = true;
    for (let d = 2; d * d <= n; d++) if (n % d === 0) prime = false;
    if (prime) K[i++] = Math.floor((n ** (1 / 3) % 1) * 2 ** 32);
  }
  const H = new Uint32Array(8);
  for (let i = 0, n = 2; i < 8; n++) {
    let prime = true;
    for (let d = 2; d * d <= n; d++) if (n % d === 0) prime = false;
    if (prime) H[i++] = Math.floor((n ** 0.5 % 1) * 2 ** 32);
  }
  const padded = new Uint8Array(Math.ceil((data.length + 9) / 64) * 64);
  padded.set(data);
  padded[data.length] = 0x80;
  const dv = new DataView(padded.buffer);
  dv.setUint32(padded.length - 8, Math.floor((data.length * 8) / 2 ** 32));
  dv.setUint32(padded.length - 4, (data.length * 8) >>> 0);
  const w = new Uint32Array(64);
  const rotr = (x: number, n: number) => (x >>> n) | (x << (32 - n));
  for (let off = 0; off < padded.length; off += 64) {
    for (let i = 0; i < 16; i++) w[i] = dv.getUint32(off + i * 4);
    for (let i = 16; i < 64; i++) {
      const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }
    let [a, b, c, d, e, f, g, h] = H;
    for (let i = 0; i < 64; i++) {
      const t1 = (h + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + K[i] + w[i]) >>> 0;
      const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
      h = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    }
    H[0] += a; H[1] += b; H[2] += c; H[3] += d; H[4] += e; H[5] += f; H[6] += g; H[7] += h;
  }
  return Array.from(H, (x) => x.toString(16).padStart(8, '0')).join('');
}

/** 머리에서 형식과 픽셀 크기를 읽는다. 못 읽으면 null. */
function sniffPicture(b: Uint8Array): { format: PicFormat; w: number; h: number } | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const has = (...sig: number[]) => sig.every((x, i) => b[i] === x);
  if (b.length >= 24 && has(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a)) {
    return { format: 'png', w: v.getUint32(16), h: v.getUint32(20) };
  }
  if (b.length >= 10 && has(0x47, 0x49, 0x46, 0x38) && (b[4] === 0x37 || b[4] === 0x39) && b[5] === 0x61) {
    return { format: 'gif', w: v.getUint16(6, true), h: v.getUint16(8, true) };
  }
  if (b.length >= 26 && has(0x42, 0x4d)) {
    if (v.getUint32(14, true) === 12) return { format: 'bmp', w: v.getUint16(18, true), h: v.getUint16(20, true) };
    return { format: 'bmp', w: Math.abs(v.getInt32(18, true)), h: Math.abs(v.getInt32(22, true)) };
  }
  if (b.length >= 4 && has(0xff, 0xd8)) {
    let i = 2;
    while (i + 4 <= b.length) {
      if (b[i] !== 0xff) return null;
      const m = b[i + 1];
      if (m === 0xff) {
        i++;
        continue;
      }
      if (m === 0xd8 || (m >= 0xd0 && m <= 0xd7) || m === 0x01) {
        i += 2;
        continue;
      }
      const len = v.getUint16(i + 2);
      if ((m === 0xc0 || m === 0xc1 || m === 0xc2) && i + 9 <= b.length) {
        return { format: 'jpeg', w: v.getUint16(i + 7), h: v.getUint16(i + 5) };
      }
      if (len < 2) return null;
      i += 2 + len;
    }
  }
  return null;
}

// ---- M3e 표 모형 ----
/** 칸 안 여백(왼쪽·오른쪽 각각, HU). 핵심부 새 표 기본 여백과 같다. */
const CELL_MARGIN_HU = 510;
const CELL_MIN_TEXT_HU = 1_000;
const NEW_TABLE_SIDE_GAP_HU = 566;
/** 최소 칸 너비(HU): 안 여백 + 글자 하나. */
const CELL_MIN_HU = CELL_MIN_TEXT_HU + 2 * CELL_MARGIN_HU;
/** 줄 높이 기본값과 칸 안 표 둘레 틈(px). */
const ROW_PX = 24;
const CELL_PAD_PX = 4;

/** 가짜 칸 하나. 격자 좌표와 너비(HU), 글, 배경, 네 변(위·아래·왼·오른) 선 여부, 칸 안 표들. */
interface FakeCell {
  row: number;
  col: number;
  rowSpan: number;
  colSpan: number;
  width: number;
  text: string;
  fill: string | null;
  sides: [boolean, boolean, boolean, boolean];
  align: CellAlign;
  /** 안 여백(HU). */
  pad: { left: number; right: number; top: number; bottom: number };
  inner: FakeTable[];
  /** 칸 글 전체에 입힌 글자 모양. */
  look?: Partial<CharVals>;
}
/** 가짜 표. `para`·`offset`은 본문 표의 글 자리다(칸 안 표는 쓰지 않는다). 칸은 줄 우선 차례다. */
interface FakeTable {
  para: number;
  offset: number;
  rows: number;
  cols: number;
  cells: FakeCell[];
  /** 되풀이할 맨 위 줄 수(없으면 0). */
  titleRows?: number;
  /** 줄마다 정한 높이(px). 없는 줄은 글 높이다. 줄을 넣거나 지우면 버린다. */
  heights?: Record<number, number>;
  /** 놓는 법(없으면 자리 차지)과 제자리에서 옮긴 거리(px). */
  placement?: TablePlacement;
  dx?: number;
  dy?: number;
  caption?: CaptionInfo;
}
/** `docCopyCells`가 기억한 칸들. 왼쪽 위가 (0, 0)이다. */
interface FakeCells {
  clip: number;
  rows: number;
  cols: number;
  cells: FakeCell[];
}

const cloneTables = (t: FakeTable[]): FakeTable[] => JSON.parse(JSON.stringify(t)) as FakeTable[];
const sortCells = (t: FakeTable): void => {
  t.cells.sort((a, b) => a.row - b.row || a.col - b.col);
};
const newCell = (row: number, col: number, width: number): FakeCell => ({
  row, col, rowSpan: 1, colSpan: 1, width, text: '', fill: null, sides: [true, true, true, true], align: 'middle', pad: { left: 510, right: 510, top: 141, bottom: 141 }, inner: [],
});
/** 줄 수 × 칸 수 표. 전체 너비를 칸 수로 고르게 나누고 나머지는 마지막 칸이 갖는다. */
function makeTable(para: number, offset: number, rows: number, cols: number, total: number): FakeTable {
  const per = Math.floor(total / cols);
  const cells: FakeCell[] = [];
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) cells.push(newCell(r, c, c === cols - 1 ? total - per * (cols - 1) : per));
  }
  return { para, offset, rows, cols, cells };
}
const covers = (c: FakeCell, r: number, k: number): boolean => c.row <= r && r < c.row + c.rowSpan && c.col <= k && k < c.col + c.colSpan;
const coverOf = (t: FakeTable, r: number, k: number): FakeCell | undefined => t.cells.find((c) => covers(c, r, k));

/** 세로 금마다 HU 자리(길이 cols+1). `skip` 칸은 셈에서 뺀다. 알 수 없는 금은 이웃 사이를 고르게 나눠 채운다. */
function colLines(t: FakeTable, skip?: FakeCell): number[] {
  const lines: (number | undefined)[] = Array.from({ length: t.cols + 1 }, () => undefined);
  lines[0] = 0;
  for (let again = true; again; ) {
    again = false;
    for (const c of t.cells) {
      if (c === skip) continue;
      const a = lines[c.col];
      const b = lines[c.col + c.colSpan];
      if (a !== undefined && b === undefined) {
        lines[c.col + c.colSpan] = a + c.width;
        again = true;
      } else if (b !== undefined && a === undefined) {
        lines[c.col] = b - c.width;
        again = true;
      }
    }
  }
  const out: number[] = [];
  for (let i = 0; i <= t.cols; i++) {
    const v = lines[i];
    if (v !== undefined) {
      out.push(v);
      continue;
    }
    const prev = out[i - 1];
    let j = i + 1;
    while (j <= t.cols && lines[j] === undefined) j++;
    const next = lines[j];
    out.push(next !== undefined ? Math.round(prev + (next - prev) / (j - i + 1)) : prev + (i >= 2 ? out[i - 1] - out[i - 2] : 0) || prev + CELL_MIN_HU);
  }
  return out;
}

/** 범위와 겹치는 칸(합친 칸은 한 자리만 걸려도). */
const cellsIn = (t: FakeTable, r: CellRange): FakeCell[] =>
  t.cells.filter((x) => x.row <= r.bottom && x.row + x.rowSpan - 1 >= r.top && x.col <= r.right && x.col + x.colSpan - 1 >= r.left);

/** 줄마다 높이(px). 칸 안 표가 든 한 줄 칸은 그 표 높이만큼 키운다. */
function rowHeights(t: FakeTable): number[] {
  const h = Array.from({ length: t.rows }, () => ROW_PX);
  for (const c of t.cells) {
    if (c.rowSpan === 1 && c.inner.length > 0) h[c.row] = Math.max(h[c.row], innerHeight(c) + 2 * CELL_PAD_PX);
  }
  return h.map((x, r) => Math.max(x, t.heights?.[r] ?? 0));
}
const innerHeight = (c: FakeCell): number => c.inner.reduce((s, x) => s + rowHeights(x).reduce((a, b) => a + b, 0), 0);

/** 표 하나가 놓인 모습(쪽 px). 바깥 표가 먼저, 칸 안 표가 그 뒤다. */
interface PlacedTable {
  t: FakeTable;
  ref: TableRef;
  depth: number;
  page: number;
  x: number;
  y: number;
  w: number;
  h: number;
  placeW: number;
  boxes: TableCellBox[];
}

/** 표의 모양만 바꾸는 명령: 커서와 보던 자리를 지킨다(핵심부 `edit::keeps_caret`). */
const SHAPES_TABLE: ReadonlySet<string> = new Set<EditCmd['kind']>(['TableMoveLine', 'TableRowHeight', 'TableEqualize', 'TableTitle', 'TableSet', 'TableCaption']);

export class FakeBackend implements AppBackend {
  /** 부른 순서(요청이 시작된 순서) 기록. 이름은 snake_case 명령 이름. */
  calls: { name: string; args: unknown }[] = [];
  /** 편집·질의(doc_edit, doc_undo, doc_redo, doc_compose, doc_hit, doc_caret, doc_select, doc_move, doc_text) 중 지금 끝나지 않은 요청 수. */
  inFlight = 0;
  /** inFlight의 최댓값. 겹침이 없으면 1. 시험이 0으로 되돌려 쓸 수 있다. */
  inFlightMax = 0;

  private latencyMs = 0;
  /** 다음 doc_edit 하나를 이 code로 거절한다(문서는 그대로). */
  private editRejects: ErrorCode[] = [];
  /** 그림 명령이 든 다음 doc_edit 하나를 이 code로 거절한다(`failNextPicture`). */
  private pictureRejects: ErrorCode[] = [];
  private pageCfgs = new Map<DocId, (page: FakePage) => PageCfg>();
  /** 문서마다 올린 그림(이름 → 정보). */
  private pictureStore = new Map<DocId, Map<string, PicInfo>>();
  /** doc_flush가 남길 저장 상태(없으면 고치는 중·저장 중 → 저장됨). */
  private flushOutcomes = new Map<DocId, SaveState>();
  /** 다음 doc_flush 하나를 이 code로 실패시킨다. */
  private flushRejects = new Map<DocId, ErrorCode>();
  /** 다음 doc_new들을 이 code로 실패시킨다(`failNextDocNew`). */
  private docNewRejects: ErrorCode[] = [];
  /** 닫았지만 파일이 남은 이름 없는 문서의 번호(핵심부의 untitled 폴더 파일 번호 모형). */
  private leftoverNumbers = new Set<number>();
  /** doc_new가 만든 문서가 여는 중으로 머무는 시간(ms). 핵심부는 `opening`을 주고 뒤에 ready가 된다(`setDocNewOpenMs`). */
  private docNewOpenMs = 0;

  /** 잠근 문단(시험 손잡이 `lockParagraph`). */
  private locked = new Map<DocId, Set<number>>();
  /** doc_find를 부른 수. */
  private findCounts = new Map<DocId, number>();

  /** 다음 지난 모습 남기기들을 실패시킬 수(`failNextHistory`). */
  private historyFails = 0;
  /** 쪽 그림(history_page_svg)이 늦어지는 시간(ms, `slowThumbs`). */
  private thumbMs = 0;
  /** 정해 두면 새 모습의 시각이 항상 이 값이다(`setHistoryClock`). */
  private historyClockMs: number | null = null;

  private clock: () => number;
  private entries: Entry[] = [];
  private nextId = 1;
  private listeners = new Set<(docs: DocSummary[]) => void>();

  constructor(opts: { clock?: () => number } = {}) {
    this.clock = opts.clock ?? (() => Date.now());
  }

  /** 열기 시작한 것처럼 등록한다(openMs 동안 opening). */
  add(doc: FakeDoc): DocSummary {
    const entry: Entry = { docId: `d${this.nextId++}`, doc, startedAt: this.clock() };
    this.entries.push(entry);
    return this.summary(entry, false);
  }

  /** 이미 열린 문서의 엔진이 패닉한 것처럼 만든다: 이후 page_svg는 ENGINE_PANIC, doc_status는 failed. */
  panic(docId: DocId): void {
    this.find(docId).doc.panicked = true;
  }

  emitDocsAdded(docs: DocSummary[]): void {
    for (const cb of [...this.listeners]) cb(docs);
  }

  /** 편집 가능한 문서를 만든다. 한 쪽에 20문단, 처음 수정 번호 0, 저장됨, 원본 보관 없음. */
  addEditable(name: string, paragraphs: string[]): DocSummary {
    const initial = paragraphs.length > 0 ? [...paragraphs] : [''];
    const entry: Entry = {
      docId: `d${this.nextId++}`,
      doc: { name, pages: [] },
      startedAt: this.clock(),
      model: {
        paragraphs: [...initial],
        shapes: initial.map((t) => newShape(cpLen(t))),
        initialShapes: initial.map((t) => newShape(cpLen(t))),
        page: A4,
        fonts: new Set([BASE_FONT]),
        cfg: { ...DEFAULT_CFG },
        pics: [],
        tables: [],
        initial,
        revision: 0,
        compose: null,
        undo: [],
        redo: [],
        front: [],
        save: { state: 'saved' },
        originalKept: false,
      },
    };
    this.entries.push(entry);
    return this.summary(entry, false);
  }

  /**
   * 모양 시험용 문서: 첫 문단은 제목 1 스타일, 둘째 문단에 쓴 색 둘(#c00000·#0000ff), 넷째 문단은 잠김.
   * 스타일 셋·글머리표·번호는 모든 편집 문서가 갖고 있다.
   */
  addFormatSample(name: string): DocSummary {
    const doc = this.addEditable(name, [
      '제목 문단', '본문 첫째 문단입니다. 색과 굵기를 시험합니다.', '둘째 본문 문단입니다.', '잠긴 문단입니다.', '마지막 문단입니다.',
    ]);
    const m = this.model(doc.docId);
    const head = STYLES[1];
    m.shapes[0] = {
      chars: m.shapes[0].chars.map((c) => ({ ...c, size: head.size, bold: true })),
      tail: { ...DEFAULT_CHAR, size: head.size, bold: true }, para: head.para, style: head.id, pageBreak: false,
    };
    const second = m.shapes[1].chars;
    for (let i = 0; i < second.length; i++) {
      if (i < 2) second[i] = { ...second[i], color: '#c00000' };
      else if (i >= 5 && i < 7) second[i] = { ...second[i], color: '#0000ff' };
    }
    m.initialShapes = cloneShapes(m.shapes);
    this.lockParagraph(doc.docId, 3);
    return doc;
  }

  /** 글머리표·번호 모양 id(null이면 문서에 없음)와 새 글꼴 허용 여부를 바꾼다. */
  configureFormat(docId: DocId, patch: Partial<FormatCfg>): void {
    Object.assign(this.model(docId).cfg, patch);
  }

  /** 용지 물음의 답을 바꾼다. 함수면 지금 용지 값으로 정한다(여백을 넓히면 넓은 표가 생기는 문서). */
  configurePage(docId: DocId, cfg: PageCfg | ((page: FakePage) => PageCfg)): void {
    this.pageCfgs.set(docId, typeof cfg === 'function' ? cfg : () => cfg);
  }

  /** 머리말(꼬리말)을 둔다. null이면 없앤다. */
  setMargin(docId: DocId, which: MarginKind, margin: FakeMargin | null): void {
    const m = this.model(docId);
    m.margins = { ...m.margins, [which]: margin ?? undefined };
  }

  /** 이미 둔 머리말(꼬리말)의 첫 문단에 표를 놓는다(칸마다 문단들). 표는 글의 오른쪽에 있고 문단은 늘지 않는다. */
  setMarginCells(docId: DocId, which: MarginKind, cells: string[][]): void {
    const m = this.model(docId);
    const { apply, locked, hiddenOn } = m.margins![which]!;
    m.margins = { ...m.margins, ...Object.fromEntries(cells.map((paras, i) => [`${which}Cell${i}`, { paras, apply, locked, hiddenOn }])) };
  }

  /** 각주들을 차례로 둔다. 종이의 아래 여백 바로 위에 줄마다 놓인다. 번호 자리는 본문의 글 넣기·지우기·문단 나누기와 합치기만 따라간다. */
  setNotes(docId: DocId, notes: FakeNote[]): void {
    const m = this.model(docId);
    m.margins = withNotes(m.margins, notes);
  }

  /** 글상자를 둔다. 줄마다 글자 하나 높이이고 너비는 글자 스무 자다. */
  setBox(docId: DocId, box: FakeBox): void {
    const m = this.model(docId);
    m.margins = { ...m.margins, box };
  }

  /** 지금 각주들: 번호가 달린 본문 자리와 글(번호 자리표는 뺀다). */
  notesOf(docId: DocId): { para: number; offset: number; text: string }[] {
    return notesIn(this.model(docId).margins).map((n) => ({ ...n.mark, text: n.paras.join('\n').slice(FAKE_NOTE_START) }));
  }

  /** 새로 만들기와 첫 쪽 감추기의 답을 정한다. */
  setZoneRules(docId: DocId, rules: FakeZoneRules): void {
    this.model(docId).zoneRules = rules;
  }

  /** 지금 머리말(꼬리말)의 문단들(조합 중이면 임시 글이 들어 있다). 없으면 빈 배열. 짝수 쪽용은 `headerEven`·`footerEven`, 각주는 `note0`부터, 글상자는 `box`. */
  marginTextOf(docId: DocId, which: Slot): string[] {
    return this.marginParas(this.model(docId), which);
  }

  /** 핵심부가 기억하는 들어온 쪽. 본문이면 null. */
  zonePageOf(docId: DocId): number | null {
    return this.model(docId).zonePage ?? null;
  }

  /** 그 문단이 잠겼는가(`lockParagraph`). */
  isLocked(docId: DocId, para: number): boolean {
    return this.locked.get(docId)?.has(para) ?? false;
  }

  /** 문단 배열(임시 글 없음). 조합 중이면 임시 글이 들어간 지금 문서는 `textOf`. */
  committedTextOf(docId: DocId): string[] {
    return [...this.model(docId).paragraphs];
  }

  /** 지금 문서의 문단들(조합 중이면 임시 글이 들어 있다). */
  textOf(docId: DocId): string[] {
    return this.effective(this.model(docId));
  }

  /** 조합 칸. 없으면 null. */
  composingOf(docId: DocId): { at: TextPos; text: string } | null {
    const c = this.model(docId).compose;
    return c ? { at: { ...c.at }, text: c.text } : null;
  }

  /** 이후 모든 응답을 ms만큼 늦춘다(0이면 끈다). */
  setLatency(ms: number): void {
    this.latencyMs = ms;
  }

  setSaveState(docId: DocId, s: SaveState): void {
    this.model(docId).save = s;
  }

  /** 다음 doc_edit 하나를 `code`로 거절한다(문서·조합 칸은 그대로). */
  rejectNextEdit(code: ErrorCode): void {
    this.editRejects.push(code);
  }

  /** 다음 doc_new 하나를 `code`로 실패시킨다(핵심부의 `EDIT_FAILED`와 같은 코드가 기본). 문서는 만들어지지 않는다. */
  failNextDocNew(code: ErrorCode = 'EDIT_FAILED'): void {
    this.docNewRejects.push(code);
  }

  /** 이후 doc_new가 만든 문서가 ms 동안 여는 중(`opening`)이게 한다(핵심부의 doc_new 모습). 0이면 곧바로 ready. */
  setDocNewOpenMs(ms: number): void {
    this.docNewOpenMs = ms;
  }

  /**
   * 시작 때 되살린 이름 없는 문서(고친 채 남은 파일)를 연 것처럼 등록한다. `blank`는 false.
   * `error`를 주면 되살리다 열지 못한(failed) 문서가 된다.
   */
  addRestoredUntitled(opts: { error?: CmdError } = {}): DocSummary {
    const number = this.freeNumber();
    const doc = this.addEditable(`새 문서 ${number}`, ['되살린 글']);
    const entry = this.find(doc.docId);
    if (entry.model) entry.model.initial = [''];
    if (opts.error) entry.doc.error = opts.error;
    entry.newDoc = { untitled: true, number, format: 'hwpx' };
    return this.summary(entry, false);
  }

  /** 그림 명령(넣기·바꾸기·지우기)이 든 다음 doc_edit 하나를 `code`로 거절한다(문서는 그대로). */
  failNextPicture(code: ErrorCode): void {
    this.pictureRejects.push(code);
  }

  /** 다음 doc_edit에서 핵심부처럼 문서를 보기만(NOT_PRESERVABLE)으로 바꾸고 NOT_EDITABLE로 거절한다. */
  switchViewOnlyOnNextEdit(docId: DocId): void {
    this.model(docId).viewOnlyNext = true;
  }

  /** doc_flush가 남길 저장 상태를 정한다. */
  setFlushOutcome(docId: DocId, s: SaveState): void {
    this.flushOutcomes.set(docId, s);
  }

  /** 다음 doc_flush 하나를 `code`로 실패시킨다. */
  rejectNextFlush(docId: DocId, code: ErrorCode): void {
    this.flushRejects.set(docId, code);
  }

  /** 그 문단을 지나는 찾은 곳은 locked, 그 문단을 건드리는 편집은 PART_LOCKED(핵심부의 잠김 흉내). */
  lockParagraph(docId: DocId, para: number): void {
    this.model(docId);
    const set = this.locked.get(docId) ?? new Set<number>();
    set.add(para);
    this.locked.set(docId, set);
  }

  /** doc_find를 부른 수. */
  findCalls(docId: DocId): number {
    return this.findCounts.get(docId) ?? 0;
  }

  setOriginalKept(docId: DocId, v: boolean): void {
    this.model(docId).originalKept = v;
  }

  // ---- M3g 지난 모습 시험 손잡이 ----

  /** 다음 지난 모습 남기기 하나를 실패시킨다(저장은 성공, `historyFailed` true). 여러 번 부르면 그만큼 쌓인다. */
  failNextHistory(): void {
    this.historyFails++;
  }

  /** 그 모습을 읽을 수 없게 한다(쪽 그림·견주기·돌아가기가 HISTORY_UNREADABLE). 없는 모습이면 던진다. */
  markUnreadable(docId: DocId, version: number): void {
    const v = this.versionsOf(this.find(docId)).find((x) => x.version === version);
    if (!v) throw new Error(`없는 모습입니다: ${docId} ${version}`);
    v.readable = false;
  }

  /** 이후 남기는 모습(받은 원본 포함)의 시각을 ms로 고정한다. 다시 부르면 바뀐다. 안 부르면 생성자 시계. */
  setHistoryClock(ms: number): void {
    this.historyClockMs = ms;
  }

  /** 이후 history_page_svg 응답을 ms만큼 늦춘다(0이면 끈다). 다른 명령은 그대로. */
  slowThumbs(ms: number): void {
    this.thumbMs = ms;
  }

  private histNow(): number {
    return this.historyClockMs ?? this.clock();
  }

  /** 이 문서가 기록을 남기는가: 편집 모형이 있는 받은 문서. 이 앱에서 만든 새 문서는 그 세션에서 남기지 않는다. */
  private keepsHistory(e: Entry): boolean {
    return e.model !== undefined && e.newDoc === undefined;
  }

  private histOf(m: EditModel): Hist {
    m.hist ??= { versions: [], next: 1, disk: [...m.initial], pending: new Set(), failed: false };
    return m.hist;
  }

  /** 받은 원본이 보관돼 있으면 0번 모습을 만든다(없을 때만). */
  private ensureOriginal(m: EditModel): void {
    const h = this.histOf(m);
    if (m.originalKept && h.versions[0]?.version !== 0) {
      h.versions.unshift({ version: 0, atMs: this.histNow(), paras: [...m.initial], sources: [], readable: true });
    }
  }

  /** 지금 문서의 모습들(오래된 것부터). 기록을 안 남기는 문서는 빈 열. */
  private versionsOf(e: Entry): FakeVersion[] {
    if (!e.model || !this.keepsHistory(e)) return [];
    this.ensureOriginal(e.model);
    return this.histOf(e.model).versions;
  }

  /** 모습 하나를 덧붙인다. 마지막 모습과 글이 같으면 만들지 않고, 실패 주입이 있으면 `failed`만 켠다. */
  private appendVersion(m: EditModel, paras: string[], sources: Iterable<HistorySource>): void {
    m.originalKept = true;
    this.ensureOriginal(m);
    const h = this.histOf(m);
    const last = h.versions[h.versions.length - 1];
    if (last && sameParas(last.paras, paras)) {
      h.failed = false;
      return;
    }
    if (this.historyFails > 0) {
      this.historyFails--;
      h.failed = true;
      return;
    }
    h.failed = false;
    h.versions.push({ version: h.next++, atMs: this.histNow(), paras: [...paras], sources: sortSources(sources), readable: true });
  }

  /** 저장이 성공했다: 받은 원본을 보관하고 지금 글을 지난 모습으로 남긴다(새 문서는 남기지 않는다). */
  private recordSave(e: Entry, m: EditModel): void {
    if (!this.keepsHistory(e)) return;
    const h = this.histOf(m);
    const src: HistorySource[] = h.pending.size > 0 ? [...h.pending] : ['typed'];
    h.pending.clear();
    h.disk = [...m.paragraphs];
    this.appendVersion(m, m.paragraphs, src);
  }

  private noteSource(m: EditModel, s: HistorySource): void {
    this.histOf(m).pending.add(s);
  }

  private historyCountOf(e: Entry): number {
    return this.versionsOf(e).length;
  }

  /** 열 수 있는 모습인지 거른다: 없는 모습 BAD_ARGS, 읽을 수 없음 HISTORY_UNREADABLE. */
  private pickVersion(e: Entry, version: number): FakeVersion {
    const v = this.versionsOf(e).find((x) => x.version === version);
    if (!v) throw fail('BAD_ARGS');
    if (!v.readable) throw fail('HISTORY_UNREADABLE');
    return v;
  }

  /** 지난 모습의 쪽 수: 한 쪽에 문단 20개. */
  private histPageCount(paras: string[]): number {
    return Math.max(1, Math.ceil(paras.length / FAKE_MODEL.parasPerPage));
  }

  private histSvg(paras: string[], page: number): string {
    const per = FAKE_MODEL.parasPerPage;
    const texts = paras
      .slice(page * per, page * per + per)
      .map((t, i) => {
        const y = FAKE_MODEL.originY + i * FAKE_MODEL.lineHeight + FAKE_MODEL.lineHeight * 0.8;
        return `<text x="${FAKE_MODEL.originX}" y="${y}" font-size="16" xml:space="preserve">${esc(t)}</text>`;
      })
      .join('');
    const { pageWidth: w, pageHeight: h } = FAKE_MODEL;
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="100%" height="100%" fill="#fff"/>${texts}</svg>`;
  }

  /** 모습의 글로 문서를 같은 번호로 다시 연 것처럼 바꾼다(수정 번호 0, 되돌리기 기록 비움, 저장됨). */
  private reopenWith(m: EditModel, paras: string[]): void {
    m.paragraphs = [...paras];
    m.shapes = paras.map((t) => newShape(cpLen(t)));
    m.fonts = new Set([BASE_FONT]);
    m.pics = [];
    m.tables = [];
    m.compose = null;
    m.undo = [];
    m.redo = [];
    m.revision = 0;
    m.save = { state: 'saved' };
    this.histOf(m).disk = [...paras];
  }

  private model(docId: DocId): EditModel {
    const m = this.find(docId).model;
    if (!m) throw new Error(`편집 가능한 문서가 아닙니다: ${docId}`);
    return m;
  }

  private sleep(): Promise<void> {
    return new Promise((r) => setTimeout(r, this.latencyMs));
  }

  private pagesOf(e: Entry): PageBox[] {
    if (!e.model) return e.doc.pages;
    const { width, height, landscape } = e.model.page;
    const [w, h] = (landscape ? [height, width] : [width, height]).map((v) => Math.round(v / HU_PER_PX));
    return pageStarts(e.model.shapes).map((_, i) => ({
      index: i, width: w, height: h, pageNumber: i + 1, footerTop: h - FAKE_MODEL.originY, headerBottom: FAKE_MODEL.originY,
    }));
  }

  private effective(m: EditModel): string[] {
    const out = [...m.paragraphs];
    const c = m.compose;
    if (c && c.text !== '' && c.at.cell.length === 0) {
      const ch = cp(out[c.at.para]);
      ch.splice(c.at.offset, 0, c.text);
      out[c.at.para] = ch.join('');
    }
    return out;
  }

  // ---- 머리말·꼬리말 자리(N5) ----

  /** 머리말·꼬리말·각주·글상자 자리면 그것. */
  private marginOf(m: EditModel, p: TextPos): Slot | null {
    if (p.section !== 0 || p.cell.length === 0) return null;
    const [last, ...hosts] = [p.cell[p.cell.length - 1], ...p.cell.slice(0, -1)];
    const note: NoteSlot = `note${last.control - NOTE_CONTROL}`;
    const mark = last.cell === 0 ? m.margins?.[note]?.mark : undefined;
    if (mark && mark.para === p.para && samePath(mark.cell ?? [], hosts)) return note;
    if (last.cell === 0 && last.control === BOX_CONTROL) {
      const at = m.margins?.box?.mark;
      return at?.para === p.para && samePath(at.cell ?? [], hosts) ? 'box' : null;
    }
    if (p.cell[0].cell !== 0) return null;
    if (p.cell.length > 1) {
      const kind = (['header', 'footer'] as const).find((w) => MARGIN_CONTROL[w] === p.cell[0].control);
      const slot: CellSlot = `${kind ?? 'header'}Cell${p.cell[1].cell}`;
      return kind && p.para === 0 && p.cell.length === 2 && p.cell[0].para === 0 && p.cell[1].control === MARGIN_TABLE.control && m.margins?.[kind] && m.margins[slot] ? slot : null;
    }
    if (p.para !== 0) return null;
    const which = MARGIN_SLOTS.find((w) => MARGIN_CONTROL[w] === p.cell[0].control);
    return which && m.margins?.[which] ? which : null;
  }

  /** 그 문단 목록의 자리 → 문서의 자리. */
  private outer(m: EditModel, which: Slot, p: TextPos): TextPos {
    return outerPos(which, p, m.margins?.[which]?.mark);
  }

  /** 그 쪽에 놓인 각주의 줄들(위에서부터 문단마다 하나)과 첫 줄의 y. */
  private noteLines(m: EditModel, page: number): { top: number; lines: { slot: NoteSlot; para: number; text: string }[] } {
    const starts = pageStarts(m.shapes);
    const slots = (Object.keys(m.margins ?? {}) as Slot[]).filter(isNote).filter((s) => {
      const at = m.margins![s]!.mark!.para;
      return at >= starts[page] && at < (starts[page + 1] ?? Infinity);
    });
    const lines = slots.flatMap((slot) => this.marginParas(m, slot).map((text, para) => ({ slot, para, text })));
    return { top: FAKE_MODEL.pageHeight - FAKE_MODEL.originY - lines.length * FAKE_MODEL.lineHeight, lines };
  }

  private marginParas(m: EditModel, which: Slot): string[] {
    const out = [...(m.margins?.[which]?.paras ?? [])];
    const c = m.compose;
    if (c && c.text !== '' && this.marginOf(m, c.at) === which) {
      const at = innerPos(c.at);
      const ch = cp(out[at.para]);
      ch.splice(at.offset, 0, c.text);
      out[at.para] = ch.join('');
    }
    return out;
  }

  /** 그 쪽에 걸리는가(감춘 쪽도 걸린 것이다). */
  private marginOn(z: FakeMargin, page: number): boolean {
    return !z.apply || z.apply === 'both' || (z.apply === 'odd') === (page % 2 === 0);
  }

  /** 자리의 네모. 머리말이면 들어온 쪽(보이지 않으면 가장 가까운 보이는 쪽)의 것이고, 어디에도 보이지 않으면 null. */
  private anyRect(m: EditModel, p: TextPos): CaretRect | null {
    const which = this.marginOf(m, p);
    const z = which && m.margins?.[which];
    if (!which || !z) return this.rectOf(p, m);
    if (isNote(which)) {
      const page = pageStarts(m.shapes).findLastIndex((s) => s <= z.mark!.para);
      const { top, lines } = this.noteLines(m, page);
      const row = lines.findIndex((l) => l.slot === which && l.para === innerPos(p).para);
      const { offset } = afterNumber(which, innerPos(p));
      return { page, x: FAKE_MODEL.originX + offset * FAKE_MODEL.charWidth, y: top + row * FAKE_MODEL.lineHeight, height: FAKE_MODEL.lineHeight };
    }
    if (which === 'box') {
      const { x, y, lines } = z.frame!;
      const { para, offset } = innerPos(p);
      if (para >= lines) return null;
      const page = pageStarts(m.shapes).findLastIndex((s) => s <= z.mark!.para);
      return { page, x: x + offset * FAKE_MODEL.charWidth, y: y + para * FAKE_MODEL.lineHeight, height: FAKE_MODEL.lineHeight };
    }
    const at = m.zonePage ?? 0;
    const page = pageStarts(m.shapes)
      .map((_, i) => i)
      .filter((i) => this.marginOn(z, i) && !z.hiddenOn?.includes(i))
      .sort((a, b) => Math.abs(a - at) - Math.abs(b - at) || a - b)[0];
    if (page === undefined) return null;
    const { para, offset } = innerPos(p);
    const top = slotKind(which) === 'header' ? 0 : FAKE_MODEL.pageHeight - FAKE_MODEL.originY;
    const left = cellOf(which) === null ? FAKE_MODEL.originX : MARGIN_TABLE.x + cellOf(which)! * MARGIN_TABLE.width;
    return { page, x: left + offset * FAKE_MODEL.charWidth, y: top + MARGIN_PAD + para * FAKE_MODEL.lineHeight, height: FAKE_MODEL.lineHeight };
  }

  /** 답에 붙는 `zone`(본문·표 칸이면 키가 없다). 그 자리가 본문이나 칸이면 들어온 쪽을 잊는다. */
  private zoneKey(m: EditModel, p: TextPos): { zone?: CaretZone } {
    const zone = this.marginOf(m, p);
    if (!zone) m.zonePage = null;
    return zone ? { zone: this.zoneName(m, zone) } : {};
  }

  private zoneName(m: EditModel, which: Slot): CaretZone {
    return m.margins?.[which]?.end ? 'endnote' : zoneOf(which);
  }

  /** 만들기와 정리(N5 ④). 규칙과 오류 코드는 핵심부 `zone_make`를 따른다. */
  private arrangeMargin(e: Entry, m: EditModel, c: Exclude<ZoneCmd, { kind: 'InsertZoneField' }>): EditResult {
    const margins = m.margins ?? {};
    const pages = this.pagesOf(e).length;
    const home = (page: number) => at0(pageStarts(m.shapes)[Math.min(page, pages - 1)], 0);
    const record = (after: NonNullable<EditModel['margins']>, before: TextPos, caret: TextPos, making = false) => {
      this.clearCompose(m);
      const same = { before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables };
      const [was, front] = [pageControls(m), m.front];
      const wasMargins = m.margins;
      m.margins = after;
      const slid = this.restack(m, this.frontAfter(m, was));
      m.undo.push({
        ...same, shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
        caretBefore: before, caretAfter: caret, stay: false, margins: { before: wasMargins, after }, front: { before: front, after: m.front }, making,
      });
      m.redo = [];
      this.markPending(m);
      this.noteSource(m, 'typed');
      return { ...this.bump(e, m, caret), ...slid };
    };
    const start = (s: MarginSlot) => outerPos(s, at0(0, 0));
    if (c.kind === 'MakeZone') {
      if (c.page >= pages) throw fail('PAGE_OUT_OF_RANGE');
      if (this.slotOn(m, c.which, c.page)) throw fail('BAD_ARGS');
      if (m.zoneRules?.canMake === false) throw fail('PART_LOCKED');
      const pair = slotsOf(c.which);
      const slot = pair.find((s) => !margins[s])!;
      const apply = pair.some((s) => margins[s]) ? (c.page % 2 === 0 ? 'odd' : 'even') : 'both';
      m.zonePage = c.page;
      return record({ ...margins, [slot]: { paras: [''], apply } }, home(c.page), start(slot), true);
    }
    if (c.kind === 'HideOnFirst') {
      if (c.section !== 0) throw fail('BAD_POSITION');
      if (m.zoneRules?.firstFixed) throw fail('ZONE_UNSUPPORTED');
      const pair = slotsOf(c.which).filter((s) => margins[s]);
      const seen = this.slotOn(m, c.which, m.zonePage ?? 0) ?? pair[0];
      if (pair.some((s) => margins[s]?.fixed || margins[s]?.locked)) throw fail('PART_LOCKED');
      if (!pair.some((s) => (margins[s]!.hiddenOn?.includes(0) ?? false) !== c.on)) return this.result(e, m, start(seen), null, 0);
      const after = { ...margins };
      for (const s of pair) {
        const rest = (after[s]!.hiddenOn ?? []).filter((p) => p !== 0);
        after[s] = { ...after[s]!, hiddenOn: c.on ? [0, ...rest] : rest };
      }
      return record(after, start(seen), start(seen));
    }
    const found = this.marginOf(m, c.at);
    if (!found) throw fail('BAD_POSITION');
    if (isNote(found) || found === 'box' || cellOf(found) !== null) throw fail('ZONE_UNSUPPORTED');
    const slot = found as MarginSlot;
    const z = margins[slot]!;
    if (z.locked || z.fixed) throw fail('PART_LOCKED');
    const which = slotKind(slot);
    const [one, even] = slotsOf(which);
    if (c.kind === 'DropZone') {
      const page = m.zonePage ?? 0;
      // 뒤의 것이 빈 순번으로 당겨진다(핵심부의 컨트롤 순번과 같다).
      const left = slot === one ? { [one]: margins[even], [even]: undefined } : { [even]: undefined };
      return record({ ...margins, ...left }, start(slot), home(page));
    }
    const split = (z.apply ?? 'both') !== 'both';
    if (split === c.on) return this.result(e, m, start(slot), null, 0);
    if (!c.on) return record({ ...margins, [even]: undefined, [one]: { ...z, apply: 'both' } }, start(slot), start(one));
    if (z.objects) throw fail('ZONE_UNSUPPORTED');
    const seen = (m.zonePage ?? 0) % 2 === 0 ? one : even;
    return record({ ...margins, [one]: { ...z, apply: 'odd' }, [even]: { ...z, apply: 'even' } }, start(slot), start(seen));
  }

  /** `p`(본문이나 칸)에 달린 각주들의 컨트롤 순번(차례대로). */
  private notesAt(m: EditModel, p: TextPos): number[] {
    return notesIn(m.margins).flatMap((n, i) => (n.mark.para === p.para && n.mark.offset === p.offset && samePath(n.mark.cell ?? [], p.cell) ? [NOTE_CONTROL + i] : []));
  }

  /** 각주를 넣거나 지울 수 없는 까닭(핵심부 `no_note`). */
  private noNote(e: Entry, m: EditModel, p: TextPos): { noNote?: NoNote } {
    const format = this.summary(e, true).format;
    if (this.marginOf(m, p) || p.cell.length > 1 || format === 'md' || format === 'odt') return { noNote: 'place' };
    if (m.viewOnly || this.locked.get(e.docId)?.has(p.para)) return { noNote: 'locked' };
    return m.zoneRules?.oddNumbers ? { noNote: 'numbers' } : {};
  }

  /** 미주를 넣거나 지울 수 없는 까닭(핵심부 `no_endnote`). `p`는 본문이나 칸의 자리다. */
  private noEndnote(e: Entry, m: EditModel, p: TextPos): NoEndnote | undefined {
    const { noNote } = this.noNote(e, m, p);
    const odd = m.zoneRules?.endnotes;
    if (noNote === 'place' || p.cell.length > 0) return 'place';
    return odd === 'layout' ? odd : noNote === 'locked' ? noNote : odd;
  }

  /** `p`에서의 두 까닭. 각주나 미주 안이면 그것이 달린 문단이 정하고, 종류가 다르면 자리가 아니다. */
  private noNotes(e: Entry, m: EditModel, p: TextPos): { noNote?: NoNote; noEndnote?: NoEndnote } {
    const slot = this.marginOf(m, p);
    const z = isNote(slot) ? m.margins![slot]! : null;
    const host = z ? markPos(z.mark!) : p;
    const noEndnote = z && !z.end ? 'place' : this.noEndnote(e, m, host) ?? (z && m.zoneRules?.endnoteKept ? 'locked' : undefined);
    return { ...(z?.end ? { noNote: 'place' } : this.noNote(e, m, host)), ...(noEndnote ? { noEndnote } : {}) };
  }

  /** `start`부터 `end`까지에 스타일을 입힐 수 있는 문단이 하나도 없으면 참이 실린다(핵심부 `no_style`): 표는 든 문단이 통째로 열려야 한다. */
  private noStyle(e: Entry, m: EditModel, start: TextPos, end: TextPos): { noStyle?: true } {
    const locks = this.locked.get(e.docId);
    let open = !m.viewOnly && !this.marginOf(m, start) && start.cell.length <= 1;
    if (open && locks) open = Array.from({ length: end.para - start.para + 1 }, (_, i) => start.para + i).some((p) => !locks.has(p));
    return open ? {} : { noStyle: true };
  }

  /** 각주와 미주 넣기와 지우기(N6 ②, M5 19절). 규칙과 오류 코드는 핵심부 `note_make`를 따른다. */
  private changeNote(e: Entry, m: EditModel, c: Extract<EditCmd, { kind: 'MakeNote' | 'DropNote' | 'MakeEndnote' | 'DropEndnote' }>): EditResult {
    const notes = notesIn(m.margins);
    const slot = this.marginOf(m, c.at);
    const making = c.kind === 'MakeNote' || c.kind === 'MakeEndnote';
    const end = c.kind === 'MakeEndnote' || c.kind === 'DropEndnote';
    if (slot && (making || !isNote(slot) || !!m.margins![slot]!.end !== end)) throw fail('ZONE_UNSUPPORTED');
    const host = slot ? markPos({ ...m.margins![slot]!.mark!, offset: 0 }) : c.at;
    const why = end ? this.noEndnote(e, m, host) ?? (!making && m.zoneRules?.endnoteKept ? 'locked' : undefined) : this.noNote(e, m, host).noNote;
    if (why) throw fail(({ place: 'ZONE_UNSUPPORTED', layout: 'ZONE_UNSUPPORTED', locked: 'PART_LOCKED', numbers: 'NOT_EDITABLE' } as const)[why]);
    let caret: TextPos;
    let sides: Snapshot['sides'];
    let after: NonNullable<EditModel['margins']>;
    if (c.kind === 'MakeNote' || c.kind === 'MakeEndnote') {
      if (c.at.cell.length === 0) this.checkPos(c.at, m.paragraphs);
      else if (!this.cellCaretRect(m, c.at)) throw fail('BAD_POSITION');
      const { para, offset, cell } = c.at;
      const mark: FakeMark = { para, offset, ...(cell.length > 0 ? { cell } : {}) };
      // 같은 문단에 놓인 표의 칸은 본문의 글 뒤로 친다.
      const at = (k: FakeMark) => [k.para, k.cell?.[0].cell ?? -1, k.cell?.[0].para ?? 0, k.offset];
      const order = (a: FakeMark, b: FakeMark) => at(a).map((v, i) => v - at(b)[i]).find((d) => d !== 0) ?? 0;
      const front = notes.filter((n, i) => order(n.mark, mark) < 0 || (order(n.mark, mark) === 0 && NOTE_CONTROL + i <= (c.after ?? -1))).length;
      after = withNotes(m.margins, notes.toSpliced(front, 0, { mark, paras: ['  '], ...(end ? { end } : {}) }));
      caret = outerPos(`note${front}`, at0(0, FAKE_NOTE_START), mark);
      sides = { before: c.after };
    } else {
      const control = slot ? c.at.cell.at(-1)!.control : c.control;
      if (control === undefined || (!slot && !this.notesAt(m, c.at).includes(control)) || !!notes[control - NOTE_CONTROL]?.end !== end) throw fail('BAD_POSITION');
      const { mark } = notes[control - NOTE_CONTROL];
      caret = markPos(mark);
      const left = this.notesAt(m, caret).filter((k) => k < control).at(-1);
      after = withNotes(m.margins, notes.toSpliced(control - NOTE_CONTROL, 1));
      sides = { before: slot ? undefined : control, after: left };
    }
    this.clearCompose(m);
    m.undo.push({
      before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables,
      shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: c.at, caretAfter: caret, stay: false, margins: { before: m.margins, after }, sides,
    });
    m.redo = [];
    m.margins = after;
    this.markPending(m);
    this.noteSource(m, 'typed');
    return beside(this.bump(e, m, caret), sides.after);
  }

  /** 글상자를 넣고 바꾸고 지운다. 가짜 문서에는 하나만 있다. */
  private changeBox(e: Entry, m: EditModel, c: Extract<EditCmd, { kind: 'InsertBox' | 'SetPicture' | 'DeletePicture' | 'SetBox' }>): EditResult {
    const had = m.margins?.box;
    const cells = (w: number, h: number) => ({ cols: Math.max(1, Math.round(w / HU_PER_PX / FAKE_MODEL.charWidth)), lines: Math.max(1, Math.round(h / HU_PER_PX / FAKE_MODEL.lineHeight)) });
    const para = c.kind === 'InsertBox' ? c.at.para : c.target.para;
    if (this.locked.get(e.docId)?.has(para) || had?.locked) throw fail('PART_LOCKED');
    let box: FakeMargin | undefined;
    let caret: TextPos;
    if (c.kind === 'InsertBox') {
      this.checkSize(c.width, c.height);
      if (c.at.cell.length > 0 && !this.cellAt(m.tables, c.at.para, c.at.cell)) throw fail('BAD_POSITION');
      if (c.at.cell.length === 0) this.checkPos(c.at, m.paragraphs);
      if (had) throw fail('EDIT_FAILED');
      const at = c.at.cell.length > 0 ? this.cellCaretRect(m, c.at)! : this.rectOf(c.at, m)!;
      const mark: FakeMark = { para: c.at.para, offset: c.at.offset, ...(c.at.cell.length > 0 ? { cell: c.at.cell } : {}) };
      box = { mark, paras: [''], frame: { x: at.x, y: at.y, ...cells(c.width, c.height) }, placement: c.placement };
      caret = outerPos('box', at0(0, 0), mark);
    } else {
      if (!had) throw fail('BAD_POSITION');
      caret = markPos(had.mark!);
      if (c.kind === 'SetBox') {
        const now = had.look ?? BOX_LOOK;
        const was = now.line ?? { style: 'solid' as const, width: 1, color: '#000000' };
        const line = c.edge === undefined ? now.line : c.edge.line && { style: c.edge.line.style ?? was.style, width: c.edge.line.width ?? was.width, color: c.edge.line.color ?? was.color };
        const look = { line, ...(c.fill === undefined ? { fill: now.fill, fancy: now.fancy } : { fill: c.fill.color, fancy: false }) };
        // 이미 그런 모양이면 고친 것이 없다(수정 번호가 그대로다).
        if (JSON.stringify(look) === JSON.stringify(now)) return this.result(e, m, caret, boxRef(had.mark!), 0);
        box = { ...had, look };
      } else if (c.kind === 'SetPicture') {
        if (c.natural) throw fail('BAD_POSITION');
        this.checkSize(c.width, c.height);
        const f = had.frame!;
        box = {
          ...had, placement: c.placement ?? had.placement,
          frame: { ...f, x: f.x + c.dx / HU_PER_PX, y: f.y + c.dy / HU_PER_PX, ...(c.width !== null && c.height !== null ? cells(c.width, c.height) : {}) },
        };
      }
    }
    const { box: _, ...rest } = m.margins ?? {};
    const after = box ? { ...rest, box } : rest;
    this.clearCompose(m);
    m.undo.push({
      before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables,
      shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: c.kind === 'InsertBox' ? c.at : caret, caretAfter: caret, stay: false, margins: { before: m.margins, after },
    });
    m.redo = [];
    m.margins = after;
    this.markPending(m);
    this.noteSource(m, 'typed');
    return this.bump(e, m, caret, box ? boxRef(box.mark!) : null);
  }

  /** 고른 글에 메모를 달 수 없는 까닭(핵심부 `no_memo`). */
  private noMemo(e: Entry, m: EditModel, start: TextPos, end: TextPos): { noMemo?: NoMemo } {
    const format: string | null = this.summary(e, true).format;
    if (format === 'md' || format === 'odt') return { noMemo: 'format' };
    if (this.marginOf(m, start) || start.cell.length > 1) return { noMemo: 'place' };
    if (start.para !== end.para || !samePath(start.cell, end.cell)) return { noMemo: 'many' };
    if (m.viewOnly || this.locked.get(e.docId)?.has(start.para)) return { noMemo: 'locked' };
    const over = (this.memosOf.get(e.docId) ?? []).some(
      (x) => x.start && x.end && x.start.para === start.para && samePath(x.start.cell, start.cell) && start.offset < x.end.offset && x.start.offset < end.offset,
    );
    return over ? { noMemo: 'taken' } : {};
  }

  /** 메모 달기. 오류 코드는 핵심부 `before_memo`를 따른다. 글은 그대로라 되돌리기 기록에는 메모 목록만 다르다. */
  private addMemo(e: Entry, m: EditModel, c: Extract<EditCmd, { kind: 'AddMemo' }>): EditResult {
    const { start, end } = c;
    if (start.para !== end.para || !samePath(start.cell, end.cell) || start.offset >= end.offset || c.text.trim() === '') throw fail('BAD_ARGS');
    // 핵심부 `memo_make::precheck`: 줄 바꿈·탭이 아닌 제어 글자와 U+FFFC·FFFE·FFFF, 4,000자 초과는 받지 않는다.
    if (/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\uFFFC\uFFFE\uFFFF]/.test(c.text) || [...c.text.trim()].length > 4000) throw fail('BAD_ARGS');
    const { noMemo } = this.noMemo(e, m, start, end);
    if (noMemo) throw fail(({ place: 'ZONE_UNSUPPORTED', many: 'BAD_ARGS', locked: 'PART_LOCKED', taken: 'NOT_EDITABLE', crossed: 'NOT_EDITABLE', format: 'NOT_EDITABLE' } as const)[noMemo]);
    const quote = start.cell.length === 0 ? this.textIn(m, start, end) : '';
    const before = this.memosOf.get(e.docId) ?? [];
    const number = Math.max(0, ...before.map((x) => x.number)) + 1;
    const after = [...before, { author: c.author ?? '', text: c.text, quote, start, end, page: 0, number }];
    this.clearCompose(m);
    m.undo.push({
      before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables,
      shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: start, caretAfter: end, stay: false, memos: { before, after },
    });
    m.redo = [];
    this.memosOf.set(e.docId, after);
    this.markPending(m);
    this.noteSource(m, 'typed');
    // 핵심부처럼 커서를 두라고 한다(글은 옮기지 않았다).
    return this.bump(e, m, end, null, 0, null, true);
  }

  /** 메모 고치기와 지우기. 오류 코드는 핵심부 `memo_change`를 따른다. */
  private changeMemo(e: Entry, m: EditModel, c: Extract<EditCmd, { kind: 'SetMemo' | 'DropMemo' }>): EditResult {
    const before = this.memosOf.get(e.docId) ?? [];
    const i = before.findIndex((x) => x.number === c.number && x.start && x.start.offset === c.at.offset && x.start.para === c.at.para && samePath(x.start.cell, c.at.cell));
    if (i < 0) throw fail('BAD_POSITION');
    if (c.kind === 'SetMemo' && (c.text.trim() === '' || [...c.text.trim()].length > 4000)) throw fail('BAD_ARGS');
    const why = c.kind === 'SetMemo' ? before[i].noEdit : before[i].noDrop;
    if (why) throw fail(({ place: 'ZONE_UNSUPPORTED', locked: 'PART_LOCKED', rich: 'NOT_EDITABLE', reply: 'NOT_EDITABLE' } as const)[why]);
    if (m.viewOnly || this.locked.get(e.docId)?.has(c.at.para)) throw fail('PART_LOCKED');
    const after = c.kind === 'SetMemo' ? before.with(i, { ...before[i], text: c.text }) : before.toSpliced(i, 1);
    this.clearCompose(m);
    m.undo.push({
      before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables,
      shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: c.at, caretAfter: c.at, stay: false, memos: { before, after },
    });
    m.redo = [];
    this.memosOf.set(e.docId, after);
    this.markPending(m);
    this.noteSource(m, 'typed');
    return this.bump(e, m, c.at, null, 0, null, true);
  }

  /** 그 범위(커서도 된다)에 닿은 링크. 커서는 링크의 가장자리도 닿은 것이다. */
  private linksAt(docId: DocId, start: TextPos, end: TextPos): FakeAnchors['links'] {
    const caret = start.offset === end.offset;
    return this.anchors(docId).links.filter(
      (l) => l.start.para === start.para && samePath(l.start.cell, start.cell) &&
        (caret ? l.start.offset <= start.offset && start.offset <= l.end.offset : l.start.offset < end.offset && start.offset < l.end.offset),
    );
  }

  /** 링크 걸기와 떼기, 책갈피 달기와 지우기. 오류 코드는 핵심부 `engine/anchor`를 따른다. */
  private changeAnchor(e: Entry, m: EditModel, c: Extract<EditCmd, { kind: 'SetLink' | 'AddBookmark' | 'DropBookmark' }>): EditResult {
    const at = c.kind === 'SetLink' ? c.start : c.at;
    const before = this.anchors(e.docId);
    const has = (name: string) => before.marks.some((b) => b.name === name);
    const format: string | null = this.summary(e, true).format;
    let [caret, after] = [at, before];
    if (c.kind === 'SetLink') {
      const { start, end, address } = c;
      if (start.para !== end.para || !samePath(start.cell, end.cell) || start.offset > end.offset) throw fail('BAD_ARGS');
      if (address !== undefined && !(address.startsWith('#') ? has(address.slice(1)) : /^(https?:\/\/|mailto:)[^\s]+$/.test(address))) throw fail('BAD_ARGS');
      const hit = this.linksAt(e.docId, start, end);
      const rest = before.links.filter((l) => !hit.includes(l));
      const inside = hit.length === 1 && hit[0].start.offset <= start.offset && end.offset <= hit[0].end.offset ? hit[0] : null;
      if (address === undefined) after = { ...before, links: rest };
      else if (inside) after = { ...before, links: [...rest, { ...inside, address }] };
      else if (hit.some((l) => l.start.offset < start.offset || l.end.offset > end.offset)) throw fail('NOT_EDITABLE');
      else if (start.offset === end.offset) throw fail('BAD_ARGS');
      else after = { ...before, links: [...rest, { start, end, address }] };
      caret = end;
      // 이미 그 주소면 고친 것이 없다(수정 번호가 그대로다).
      if (hit.length === 0 ? address === undefined : inside?.address === address) return this.result(e, m, caret, null, 0);
    } else if (c.kind === 'AddBookmark') {
      const name = c.name.trim();
      if (name === '' || [...name].length > 100 || has(name)) throw fail('BAD_ARGS');
      after = { ...before, marks: [...before.marks, { name, at, page: 0 }] };
    } else {
      const i = before.marks.findIndex((b) => b.name === c.name && !b.fixed && JSON.stringify(b.at) === JSON.stringify(at));
      if (i < 0) throw fail('BAD_POSITION');
      after = { ...before, marks: before.marks.toSpliced(i, 1) };
    }
    // 마크다운에는 링크만 적을 수 있다(핵심부의 답도 같다).
    if (format === 'odt' || (format === 'md' && c.kind !== 'SetLink')) throw fail('NOT_EDITABLE');
    const zone = this.marginOf(m, at);
    if (zone && m.margins?.[zone]?.end) throw fail('ZONE_UNSUPPORTED');
    if (m.viewOnly || this.locked.get(e.docId)?.has(at.para)) throw fail('PART_LOCKED');
    this.clearCompose(m);
    m.undo.push({
      before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables,
      shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: at, caretAfter: caret, stay: false, anchors: { before, after },
    });
    m.redo = [];
    this.anchorsOf.set(e.docId, after);
    this.markPending(m);
    this.noteSource(m, 'typed');
    return this.bump(e, m, caret, null, 0, null, true);
  }

  /** 그 쪽에 걸린 것(감춘 것도). */
  private slotOn(m: EditModel, which: MarginKind, page: number): MarginSlot | null {
    return slotsOf(which).find((s) => m.margins?.[s] && this.marginOn(m.margins[s], page)) ?? null;
  }

  /** 머리말·꼬리말·각주·글상자 안의 고침: 그 문단 목록만 든 작업 사본에 본문과 같은 명령을 적용한다. */
  private editMargin(e: Entry, m: EditModel, which: Slot, cmds: EditCmd[], rich: Unfolded | null = null): EditResult {
    const z = m.margins![which]!;
    const paras = [...z.paras];
    const work: Work = {
      paras, pics: [], picture: null, tables: [], cells: null, shapes: z.shapes ? cloneShapes(z.shapes) : paras.map((t) => newShape(cpLen(t))),
      page: m.page, fonts: new Set(m.fonts), cfg: m.cfg, skipped: 0, looks: cmds.every(isLook), shut: 0, leftOut: [],
    };
    const inside = (p: TextPos) => {
      if (this.marginOf(m, p) !== which) throw fail('BAD_POSITION');
      return innerPos(p);
    };
    let caret = at0(0, 0);
    let first: TextPos | null = null;
    for (const c of cmds) {
      let own: EditCmd;
      if ((isNote(which) || which === 'box') && !['InsertText', 'SplitParagraph', 'JoinWithPrevious', 'DeleteRange', 'ReplaceRange', 'FormatChars', 'FormatParas', 'PasteFormat'].includes(c.kind)) throw fail('ZONE_UNSUPPORTED');
      if (z.end && ['FormatChars', 'FormatParas', 'PasteFormat'].includes(c.kind)) throw fail('ZONE_UNSUPPORTED');
      if (c.kind === 'InsertText' || c.kind === 'SplitParagraph' || c.kind === 'JoinWithPrevious') own = { ...c, at: inside(c.at) };
      else if (c.kind === 'DeleteRange') own = { ...c, from: inside(c.from), to: inside(c.to) };
      else if (c.kind === 'ReplaceRange' || c.kind === 'FormatChars' || c.kind === 'FormatParas' || c.kind === 'PasteFormat') own = { ...c, start: inside(c.start), end: inside(c.end) };
      else if (c.kind === 'InsertZoneField') own = { kind: 'InsertText', at: inside(c.at), text: FAKE_FIELD[c.field] };
      else throw fail('ZONE_UNSUPPORTED');
      if (z.locked) throw fail('PART_LOCKED');
      const from = 'at' in own ? (own.at as TextPos) : 'from' in own ? own.from : (own as { start: TextPos }).start;
      // 문단 모양은 번호를 건드리지 않아 문단의 처음부터도 된다.
      if (own.kind !== 'JoinWithPrevious' && own.kind !== 'FormatParas' && own.kind !== 'PasteFormat' && afterNumber(which, from).offset !== from.offset) throw fail('BAD_POSITION');
      first ??= 'at' in own ? own.at : 'to' in own ? own.to : own.start;
      caret = this.applyCmd(work, own, undefined, () => undefined);
    }
    rich?.lay(work, innerPos);
    this.clearCompose(m);
    m.fonts = work.fonts;
    const after = { ...m.margins, [which]: { ...z, paras: work.paras, shapes: work.shapes } };
    const top = m.undo.at(-1);
    const only = cmds.length === 1 && cmds[0].kind === 'InsertText' ? cmds[0].at : null;
    if (top?.making && top.margins && only && m.redo.length === 0 && JSON.stringify(top.caretAfter) === JSON.stringify(only)) {
      top.margins = { ...top.margins, after };
      top.caretAfter = this.outer(m, which, caret);
      m.margins = after;
      return this.bump(e, m, this.outer(m, which, caret));
    }
    const same = { before: m.paragraphs, after: m.paragraphs, picsBefore: m.pics, picsAfter: m.pics, tablesBefore: m.tables, tablesAfter: m.tables };
    m.undo.push({
      ...same, shapesBefore: m.shapes, shapesAfter: m.shapes, pageBefore: m.page, pageAfter: m.page,
      caretBefore: this.outer(m, which, first ?? caret), caretAfter: this.outer(m, which, caret), stay: false, margins: { before: m.margins, after },
    });
    m.redo = [];
    m.margins = after;
    this.markPending(m);
    this.noteSource(m, 'typed');
    return withLeft(this.bump(e, m, this.outer(m, which, caret)), work);
  }

  private editableSvg(m: EditModel, page: number, box: PageBox): string {
    const paras = this.effective(m);
    const starts = pageStarts(m.shapes);
    const texts = paras
      .slice(starts[page], starts[page + 1])
      .map((t, i) => {
        const y = FAKE_MODEL.originY + i * FAKE_MODEL.lineHeight + FAKE_MODEL.lineHeight * 0.8;
        return `<text x="${FAKE_MODEL.originX}" y="${y}" font-size="16" xml:space="preserve">${esc(t)}</text>`;
      })
      .join('');
    // 쪽 번호는 모양과 상관없이 1·2·3으로만 그린다.
    const n = m.shapes[0].number;
    const number = n
      ? `<text data-page-number x="${box.width * [0.15, 0.5, 0.85][(n.pos - 1) % 3]}" y="${n.pos <= 3 ? FAKE_MODEL.originY / 2 : box.height - FAKE_MODEL.originY / 2}" font-size="14">${n.dash ? `- ${page + 1} -` : page + 1}</text>`
      : '';
    const margins = MARGIN_SLOTS
      .filter((s) => m.margins?.[s] && this.marginOn(m.margins[s], page) && !m.margins[s].hiddenOn?.includes(page))
      .flatMap((s) =>
        this.marginParas(m, s).map((raw, i) => {
          const w = slotKind(s);
          const t = raw.replaceAll(FAKE_FIELD.page, String(page + 1)).replaceAll(FAKE_FIELD.pages, String(starts.length));
          const y = (w === 'header' ? 0 : box.height - FAKE_MODEL.originY) + MARGIN_PAD + (i + 0.8) * FAKE_MODEL.lineHeight;
          return `<text data-margin="${w}" x="${FAKE_MODEL.originX}" y="${y}" font-size="16" xml:space="preserve">${esc(t)}</text>`;
        }),
      )
      .join('');
    const area = this.noteLines(m, page);
    const notes = area.lines
      .map(({ slot, para, text }, i) => {
        const t = para === 0 ? `${Number(slot.slice(4)) + 1})${text.slice(FAKE_NOTE_START)}` : text;
        return `<text data-note x="${FAKE_MODEL.originX}" y="${area.top + (i + 0.8) * FAKE_MODEL.lineHeight}" font-size="16" xml:space="preserve">${esc(t)}</text>`;
      })
      .join('');
    const pics = m.pics
      .map((p, i) => ({ p, rect: this.picRect(m.pics, i) }))
      .filter((x) => x.rect.page === page)
      .map(
        (x) =>
          `<rect data-picture="${x.p.name.slice(0, 8)}" x="${x.rect.x}" y="${x.rect.y}" width="${x.rect.width}" height="${x.rect.height}" fill="#d0d8e8" stroke="#789"/>`,
      )
      .join('');
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${box.width}" height="${box.height}" viewBox="0 0 ${box.width} ${box.height}"><rect width="100%" height="100%" fill="#fff"/>${texts}${margins}${notes}${pics}${this.tableSvg(m, page)}${number}</svg>`;
  }

  private find(docId: DocId): Entry {
    const e = this.entries.find((x) => x.docId === docId);
    if (!e) throw fail('UNKNOWN_DOC');
    this.ahead = e.model?.front.length ?? 0;
    return e;
  }

  private status(e: Entry): DocStatus {
    const openMs = e.doc.openMs ?? 0;
    const elapsedMs = Math.max(0, this.clock() - e.startedAt);
    if (elapsedMs < openMs) {
      const stage: OpenStage = elapsedMs === 0 ? 'queued' : elapsedMs < openMs / 2 ? 'reading' : 'layout';
      return { state: 'opening', elapsedMs, stage };
    }
    if (e.doc.panicked) return { state: 'failed', error: { code: 'ENGINE_PANIC', message: MESSAGES.ENGINE_PANIC } };
    if (e.doc.error) return { state: 'failed', error: e.doc.error };
    const m = e.model;
    return {
      state: 'ready',
      pageCount: this.pagesOf(e).length,
      revision: m?.revision ?? 0,
      editable: { editable: m !== undefined && !m.viewOnly, reason: m?.viewOnly ?? null },
      save: m?.save ?? { state: 'saved' },
      originalKept: m?.originalKept ?? false,
      historyCount: m ? this.historyCountOf(e) : 0,
      historyFailed: m?.hist?.failed ?? false,
      aiOffLost: this.aiOffLost.has(e.docId),
    };
  }

  private summary(e: Entry, existing: boolean): DocSummary {
    const m = /\.([a-z0-9]+)$/i.exec(e.doc.name)?.[1]?.toLowerCase();
    const format = e.newDoc && !m ? e.newDoc.format : m === 'hwp' || m === 'hwpx' || m === 'hwp3' || m === 'hml' || m === 'md' ? m : m === 'odt' ? ('odt' as DocSummary['format']) /* ODT 형식 값은 protocol.ts에 들어오면 이 캐스트를 뺀다 */ : null;
    let newDoc: DocSummary['newDoc'] = null;
    if (e.newDoc) {
      newDoc = { untitled: e.newDoc.untitled, blank: e.model ? this.isPristine(e.model) : true };
    }
    return { docId: e.docId, name: e.doc.name, format, status: this.status(e), existing, newDoc };
  }

  /** 만든 뒤 손대지 않았다(고쳤다가 모두 되돌린 것 포함). */
  private isPristine(m: EditModel): boolean {
    return (
      m.pics.length === 0 &&
      m.tables.length === 0 &&
      m.paragraphs.length === m.initial.length &&
      m.paragraphs.every((t, i) => t === m.initial[i]) &&
      JSON.stringify(m.shapes) === JSON.stringify(m.initialShapes)
    );
  }

  private record(name: string, args: unknown) {
    this.calls.push({ name, args });
  }

  async appInfo(): Promise<AppInfo> {
    this.record('app_info', null);
    return { name: '빛글', version: '0.0.0-fake' };
  }

  /** 시험이 바꿔 둔다. */
  power: Power = 'unknown';

  async appPower(): Promise<{ power: Power }> {
    this.record('app_power', null);
    return { power: this.power };
  }

  async docList(): Promise<DocSummary[]> {
    this.record('doc_list', null);
    if (this.latencyMs > 0) await this.sleep();
    return this.entries.map((e) => this.summary(e, false));
  }

  async docStatus(docId: DocId): Promise<DocSummary> {
    this.record('doc_status', { docId });
    if (this.latencyMs > 0) await this.sleep();
    return this.summary(this.find(docId), false);
  }

  async docPages(docId: DocId): Promise<PagesInfo> {
    this.record('doc_pages', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const pages = this.pagesOf(e);
    return { docId, pageCount: pages.length, pages: pages.map((p) => ({ ...p })) };
  }

  async pageSvg(docId: DocId, page: number): Promise<PageSvg> {
    this.record('page_svg', { docId, page });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (e.doc.panicked) throw fail('ENGINE_PANIC');
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const pages = this.pagesOf(e);
    if (!Number.isInteger(page) || page < 0 || page >= pages.length) throw fail('PAGE_OUT_OF_RANGE');
    const box = pages[page];
    if (e.model) return { docId, page, rev: e.model.revision, svg: this.editableSvg(e.model, page, box) };
    const svg =
      e.doc.svg?.(page) ??
      `<svg xmlns="http://www.w3.org/2000/svg" width="${box.width}" height="${box.height}" viewBox="0 0 ${box.width} ${box.height}"><rect width="100%" height="100%" fill="#fff"/></svg>`;
    return { docId, page, rev: 0, svg };
  }

  async docClose(docId: DocId): Promise<void> {
    this.record('doc_close', { docId });
    const e = this.find(docId);
    // 고친 이름 없는 문서는 저장하고 파일을 남긴다. 손대지 않은 것(되돌린 것 포함)은 파일이 없다.
    if (e.newDoc?.untitled && e.model && !this.isPristine(e.model)) this.leftoverNumbers.add(e.newDoc.number);
    this.entries = this.entries.filter((x) => x.docId !== docId);
    this.pictureStore.delete(docId);
  }

  // ---- M3f 새 문서 ----

  /** 빈 문서를 새 탭으로 만든다. 번호는 열린 이름 없는 문서와 남은 파일 번호를 모두 피한 가장 작은 번호. */
  async docNew(format: NewDocFormat = 'hwpx'): Promise<DocSummary> {
    this.record('doc_new', { format });
    if (this.latencyMs > 0) await this.sleep();
    const reject = this.docNewRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: MESSAGES[reject as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${reject}).` });
    if (format !== 'hwpx' && format !== 'hwp' && format !== 'md' && format !== 'odt') throw fail('BAD_ARGS');
    const number = this.freeNumber();
    const doc = this.addEditable(`새 문서 ${number}`, ['']);
    const entry = this.find(doc.docId);
    entry.newDoc = { untitled: true, number, format };
    if (this.docNewOpenMs > 0) entry.doc.openMs = this.docNewOpenMs;
    return this.summary(entry, false);
  }

  /** 열린 이름 없는 문서 번호와 남은 파일 번호를 모두 피한 가장 작은 번호. */
  private freeNumber(): number {
    const used = new Set<number>(this.leftoverNumbers);
    for (const x of this.entries) if (x.newDoc?.untitled) used.add(x.newDoc.number);
    let number = 1;
    while (used.has(number)) number++;
    return number;
  }

  /** 이름 없는 문서를 저장 없이 닫고 파일도 지운다. 받은 문서·이름을 정한 문서는 BAD_ARGS. */
  async docDiscard(docId: DocId): Promise<void> {
    this.record('doc_discard', { docId });
    const e = this.find(docId);
    if (!e.newDoc?.untitled) throw fail('BAD_ARGS');
    this.entries = this.entries.filter((x) => x.docId !== docId);
    this.pictureStore.delete(docId);
  }

  async openDialog(): Promise<DocSummary[]> {
    this.record('open_dialog', null);
    return [];
  }

  async devOpenPath(path: string): Promise<DocSummary> {
    this.record('doc_open_path', { path });
    throw fail('FORBIDDEN');
  }

  onDocsAdded(cb: (docs: DocSummary[]) => void): () => void {
    this.listeners.add(cb);
    return () => {
      this.listeners.delete(cb);
    };
  }

  // ---- M2 편집·저장 ----
  // 편집 가능한 문서(addEditable)만 모형으로 움직이고, 나머지는 NOT_EDITABLE로 거절한다.

  /** 호출을 기록하고 NOT_EDITABLE로 거절한다. */
  private refuse(name: string, args: unknown): never {
    this.record(name, args);
    throw fail('NOT_EDITABLE');
  }

  /** 요청 하나: 시작을 기록하고 겹침을 세며, 응답 시간을 늦춘 뒤 본체를 실행한다. */
  private async request<T>(name: string, args: unknown, docId: DocId, fn: (e: Entry, m: EditModel) => T): Promise<T> {
    this.record(name, args);
    const probe = this.entries.find((x) => x.docId === docId);
    if (probe && !probe.model) throw fail('NOT_EDITABLE');
    this.inFlight++;
    this.inFlightMax = Math.max(this.inFlightMax, this.inFlight);
    try {
      if (this.latencyMs > 0) await this.sleep();
      const e = this.find(docId);
      if (this.status(e).state !== 'ready') throw fail('NOT_READY');
      if (!e.model) throw fail('NOT_EDITABLE');
      return fn(e, e.model);
    } finally {
      this.inFlight--;
    }
  }

  /** 잠근 문단의 표에서 글만은 고칠 수 있는 칸(칸 번호). 시험이 채운다. */
  openCells = new Set<number>();

  private badPos(): never {
    throw fail('BAD_POSITION');
  }

  private checkPos(p: TextPos, paras: string[]): void {
    if (
      p.section !== 0 ||
      p.cell.length !== 0 ||
      !Number.isInteger(p.para) ||
      !Number.isInteger(p.offset) ||
      p.para < 0 ||
      p.para >= paras.length ||
      p.offset < 0 ||
      p.offset > cpLen(paras[p.para])
    ) {
      throw fail('BAD_POSITION');
    }
  }

  private rectOf(p: TextPos, m?: EditModel): CaretRect {
    const inCell = m && p.cell.length > 0 ? this.cellCaretRect(m, p) : null;
    if (inCell) return inCell;
    const per = FAKE_MODEL.parasPerPage;
    // 문서 모형을 받지 못한 부름(그림·표·찾기)은 쪽 나누기를 모른다: 문단 20개마다 한 쪽으로 센다.
    const starts = m ? pageStarts(m.shapes) : null;
    const page = starts ? starts.findLastIndex((s) => s <= p.para) : Math.floor(p.para / per);
    return {
      page,
      x: FAKE_MODEL.originX + p.offset * FAKE_MODEL.charWidth,
      y: FAKE_MODEL.originY + (p.para - (starts ? starts[page] : page * per)) * FAKE_MODEL.lineHeight,
      height: FAKE_MODEL.lineHeight,
    };
  }

  /** 지금 다루는 문서(`find`)의 첫 문단에서 표·그림 앞에 낀 쪽 컨트롤의 수. */
  private ahead = 0;

  /**
   * 쪽 컨트롤을 넣거나 뺀 뒤 첫 문단의 표·그림의 순번을 밀고, 민 것을 답의 꼴로 준다(핵심부 `control_shift`). 머리말·각주·글상자의
   * 순번은 정해 둔 수라 그대로다: 그 앞의 빈 순번이 하나 줄거나 는 것으로 알린다.
   */
  private restack(m: EditModel, front: string[]): { shifts?: ControlShift[] } {
    const by = front.length - m.front.length;
    m.front = front;
    this.ahead = front.length;
    const put = (control: number, delta: 1 | -1): ControlShift => ({ at: { section: 0, para: 0, cell: [], control }, delta });
    const one = by > 0 ? [put(0, 1), put(BOX_CONTROL, -1)] : [put(0, -1), put(BOX_CONTROL - 1, 1)];
    return by === 0 ? {} : { shifts: Array.from({ length: Math.abs(by) }, () => one).flat() };
  }

  /** `was`이던 쪽 컨트롤이 지금 것이 됐다: 사라진 것은 빼고 새 것은 끼운다. */
  private frontAfter(m: EditModel, was: string[]): string[] {
    return pageControls(m).filter((k) => m.front.includes(k) || !was.includes(k));
  }

  private bump(e: Entry, m: EditModel, caret: TextPos, picture: PicRef | null = null, skipped = 0, cells: CellSel | null = null, stay = false): EditResult {
    m.revision++;
    return this.result(e, m, caret, picture, skipped, cells, stay);
  }

  private result(e: Entry, m: EditModel, caret: TextPos, picture: PicRef | null, skipped: number, cells: CellSel | null = null, stay = false): EditResult {
    return {
      docId: e.docId,
      revision: m.revision,
      caret: { pos: caret, rect: this.anyRect(m, caret), ...this.zoneKey(m, caret) },
      pageCount: this.pagesOf(e).length,
      picture,
      skipped,
      cells,
      ...(stay ? { keepCaret: true as const } : {}),
    };
  }

  /** 조합 칸을 비운다. 비울 것이 있었으면 true. */
  private clearCompose(m: EditModel): boolean {
    const had = m.compose !== null && m.compose.text !== '';
    m.compose = null;
    return had;
  }

  private markPending(m: EditModel): void {
    if (m.save.state === 'saved') m.save = { state: 'pending' };
  }

  /** 그림의 글 자리 기준 쪽 네모(px). 떠 있는 그림은 오프셋을 더하고 쪽 안으로 자른다. */
  private picRect(pics: FakePic[], i: number): { page: number; x: number; y: number; width: number; height: number } {
    const p = pics[i];
    const base = this.rectOf(at0(p.para, p.offset));
    const width = p.width / HU_PER_PX;
    const height = p.height / HU_PER_PX;
    let x = base.x;
    let y = base.y;
    if (p.placement !== 'inline') {
      x = Math.max(0, Math.min(base.x + p.dx / HU_PER_PX, FAKE_MODEL.pageWidth - width));
      y = Math.max(0, Math.min(base.y + p.dy / HU_PER_PX, FAKE_MODEL.pageHeight - height));
    }
    return { page: base.page, x, y, width, height };
  }

  /** 그림의 같은 문단 안 컨트롤 순번(배열 순서). */
  private refOf(pics: FakePic[], i: number): PicRef {
    let control = pics[i].para === 0 ? this.ahead : 0;
    for (let k = 0; k < i; k++) if (pics[k].para === pics[i].para) control++;
    return { section: 0, para: pics[i].para, cell: [], control };
  }

  /** 문서 순서(문단·글 자리, 같으면 넣은 순서)로 맞춘다. */
  private sortPics(pics: FakePic[]): void {
    const order = new Map(pics.map((p, i) => [p, i]));
    pics.sort((x, y) => x.para - y.para || x.offset - y.offset || order.get(x)! - order.get(y)!);
  }

  /** `target`이 가리키는 그림의 배열 번호. 없으면 BAD_POSITION. */
  private picIndex(w: Work, t: PicRef): number {
    if (t.section !== 0 || t.cell.length !== 0 || !Number.isInteger(t.para) || !Number.isInteger(t.control) || t.control < 0) {
      throw fail('BAD_POSITION');
    }
    let n = t.para === 0 ? this.ahead : 0;
    for (let i = 0; i < w.pics.length; i++) {
      if (w.pics[i].para !== t.para) continue;
      if (n === t.control) return i;
      n++;
    }
    throw fail('BAD_POSITION');
  }

  /** 원래 크기(HU). 종이 글 너비보다 크면 비율을 지켜 그 너비로 줄이고 키우지 않는다. */
  private defaultSize(info: PicInfo): { width: number; height: number } {
    const scale = info.widthPx > TEXT_WIDTH_PX ? TEXT_WIDTH_PX / info.widthPx : 1;
    return {
      width: Math.max(1, Math.round(info.widthPx * scale * HU_PER_PX)),
      height: Math.max(1, Math.round(info.heightPx * scale * HU_PER_PX)),
    };
  }

  /** 크기 두 값이 함께 있거나 함께 없어야 하고, 있으면 가장 작은 크기 이상이어야 한다. */
  private checkSize(width: number | null, height: number | null): void {
    if ((width === null) !== (height === null)) throw fail('BAD_ARGS');
    if (width === null || height === null) return;
    if (!Number.isInteger(width) || !Number.isInteger(height)) throw fail('BAD_ARGS');
    if (width < PICTURE_MIN_HU || height < PICTURE_MIN_HU) throw fail('BAD_POSITION');
  }

  // ---- M3e 표 모형 ----

  /** 문단에 달린 표들을 순번 자리에. 첫 문단의 앞자리는 쪽 컨트롤이라 비었다. */
  private tablesOn(tables: FakeTable[], para: number): FakeTable[] {
    const own = tables.filter((t) => t.para === para);
    return para === 0 ? Object.assign([], Object.fromEntries(own.map((t, i) => [i + this.ahead, t]))) : own;
  }

  /** 표 하나의 자리를 찾는다. 본문 표의 `control`은 같은 문단 안 표 순번이고, 칸 안 표는 칸 길을 따라간다. 못 찾으면 BAD_POSITION. */
  private tableAt(tables: FakeTable[], ref: TableRef): { t: FakeTable; list: FakeTable[]; owner: FakeCell | null } {
    const ints = [ref.section, ref.para, ref.control, ...ref.cell.flatMap((s) => [s.control, s.cell, s.para])];
    if (ref.section !== 0 || ints.some((n) => !Number.isInteger(n) || n < 0)) throw fail('BAD_POSITION');
    let list = this.tablesOn(tables, ref.para);
    let owner: FakeCell | null = null;
    for (const step of ref.cell) {
      const cell = list[step.control]?.cells[step.cell];
      if (!cell) throw fail('BAD_POSITION');
      owner = cell;
      list = cell.inner;
    }
    const t = list[ref.control];
    if (!t) throw fail('BAD_POSITION');
    return { t, list, owner };
  }

  /** 글 자리의 칸 길이 가리키는 칸(칸 안 표를 만들 자리). 길이 비었으면 null, 못 찾으면 BAD_POSITION. */
  private cellAt(tables: FakeTable[], para: number, steps: CellStep[]): FakeCell | null {
    let list = this.tablesOn(tables, para);
    let owner: FakeCell | null = null;
    for (const step of steps) {
      if (![step.control, step.cell, step.para].every((n) => Number.isInteger(n) && n >= 0)) throw fail('BAD_POSITION');
      const cell = list[step.control]?.cells[step.cell];
      if (!cell) throw fail('BAD_POSITION');
      owner = cell;
      list = cell.inner;
    }
    return owner;
  }

  /** 본문 표의 표 참조(같은 문단 안 순번을 센다). */
  private bodyRef(tables: FakeTable[], t: FakeTable): TableRef {
    return { section: 0, para: t.para, cell: [], control: this.tablesOn(tables, t.para).indexOf(t) };
  }

  /** 칸 하나의 글 자리 길. */
  private cellSteps(ref: TableRef, t: FakeTable, cell: FakeCell, para = 0): CellStep[] {
    return [...ref.cell, { control: ref.control, cell: t.cells.indexOf(cell), para }];
  }

  private cellStart(ref: TableRef, t: FakeTable, cell: FakeCell): TextPos {
    return { section: 0, para: ref.para, offset: 0, cell: this.cellSteps(ref, t, cell) };
  }

  /** 칸의 처음(`pos`)을 그 칸 글의 끝으로. */
  private cellEnd(pos: TextPos, cell: FakeCell): TextPos {
    const lines = cell.text.split('\n');
    const steps = pos.cell.map((s) => ({ ...s }));
    steps[steps.length - 1].para = lines.length - 1;
    return { ...pos, offset: cpLen(lines[lines.length - 1]), cell: steps };
  }

  /** 모든 표를 쪽 px로 놓는다. 본문 표는 앵커 문단 줄 바로 아래에서 시작한다. */
  private placeTables(tables: FakeTable[]): PlacedTable[] {
    const out: PlacedTable[] = [];
    /** 문단에 놓인 표들의 높이: 같은 문단의 다음 표는 그 아래에 놓인다. */
    const used = new Map<number, number>();
    for (const t of tables) {
      const base = this.rectOf(at0(t.para, t.offset));
      const above = used.get(t.para) ?? 0;
      this.placeOne(out, t, this.bodyRef(tables, t), base.page, FAKE_MODEL.originX + (t.dx ?? 0), base.y + FAKE_MODEL.lineHeight + above + (t.dy ?? 0), TEXT_WIDTH_PX, 0);
      used.set(t.para, above + rowHeights(t).reduce((a, b) => a + b, 0));
    }
    return out;
  }

  private placeOne(out: PlacedTable[], t: FakeTable, ref: TableRef, page: number, x0: number, y0: number, placeW: number, depth: number): void {
    const lines = colLines(t);
    const hs = rowHeights(t);
    const ys: number[] = [0];
    for (const h of hs) ys.push(ys[ys.length - 1] + h);
    const boxes: TableCellBox[] = t.cells.map((c) => {
      const paras = c.text.split('\n');
      const steps = this.cellSteps(ref, t, c);
      const last = [...steps.slice(0, -1), { ...steps[steps.length - 1], para: paras.length - 1 }];
      return {
        row: c.row, col: c.col, rowSpan: c.rowSpan, colSpan: c.colSpan,
        x: x0 + lines[c.col] / HU_PER_PX, y: y0 + ys[c.row],
        w: (lines[c.col + c.colSpan] - lines[c.col]) / HU_PER_PX, h: ys[c.row + c.rowSpan] - ys[c.row],
        minW: CELL_MIN_HU / HU_PER_PX,
        align: c.align,
        start: { section: 0, para: ref.para, offset: 0, cell: steps },
        end: { section: 0, para: ref.para, offset: cpLen(paras[paras.length - 1]), cell: last },
      };
    });
    out.push({ t, ref, depth, page, x: x0, y: y0, w: lines[t.cols] / HU_PER_PX, h: ys[t.rows], placeW, boxes });
    t.cells.forEach((c, i) => {
      let iy = boxes[i].y + CELL_PAD_PX;
      c.inner.forEach((inner, k) => {
        const innerRef: TableRef = { section: 0, para: ref.para, cell: this.cellSteps(ref, t, c), control: k };
        this.placeOne(out, inner, innerRef, page, boxes[i].x + CELL_PAD_PX, iy, Math.max(0, (c.width - 2 * CELL_MARGIN_HU) / HU_PER_PX), depth + 1);
        iy += rowHeights(inner).reduce((a, b) => a + b, 0);
      });
    });
  }

  /** 표 칸의 글 자리 네모(커서). 못 찾으면 null. */
  private cellCaretRect(m: EditModel, pos: TextPos): CaretRect | null {
    if (pos.cell.length === 0 || pos.section !== 0) return null;
    for (const p of this.placeTables(m.tables)) {
      const last = pos.cell[pos.cell.length - 1];
      const same =
        p.ref.para === pos.para && p.ref.control === last.control && JSON.stringify(p.ref.cell) === JSON.stringify(pos.cell.slice(0, -1));
      const box = same ? p.boxes[last.cell] : undefined;
      if (box) return { page: p.page, x: box.x + 4 + pos.offset * FAKE_MODEL.charWidth, y: box.y + 2 + last.para * FAKE_MODEL.lineHeight, height: FAKE_MODEL.lineHeight };
    }
    return null;
  }

  private tableSvg(m: EditModel, page: number): string {
    return this.placeTables(m.tables)
      .filter((p) => p.page === page)
      .flatMap((p) =>
        p.t.cells.map((c, i) => {
          const b = p.boxes[i];
          const [top, bottom, left, right] = c.sides;
          const edge = (on: boolean, x1: number, y1: number, x2: number, y2: number) =>
            on ? `<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="#000"/>` : '';
          return (
            `<g data-table-cell="${p.depth}:${c.row}:${c.col}">` +
            `<rect x="${b.x}" y="${b.y}" width="${b.w}" height="${b.h}" fill="${c.fill ?? 'none'}"/>` +
            edge(top, b.x, b.y, b.x + b.w, b.y) + edge(bottom, b.x, b.y + b.h, b.x + b.w, b.y + b.h) +
            edge(left, b.x, b.y, b.x, b.y + b.h) + edge(right, b.x + b.w, b.y, b.x + b.w, b.y + b.h) +
            (c.text ? `<text x="${b.x + 4}" y="${b.y + 16}" font-size="14" xml:space="preserve">${esc(c.text.split('\n')[0])}</text>` : '') +
            '</g>'
          );
        }),
      )
      .join('');
  }

  /** 시험이 표 모양을 들여다보는 손잡이. 못 찾으면 BAD_POSITION. */
  tableState(docId: DocId, ref: TableRef): { rows: number; cols: number; cells: { row: number; col: number; rowSpan: number; colSpan: number; width: number; text: string; fill: string | null; sides: boolean[]; pad: number[]; inner: number }[] } {
    const { t } = this.tableAt(this.model(docId).tables, ref);
    return {
      rows: t.rows, cols: t.cols,
      cells: t.cells.map((c) => ({ row: c.row, col: c.col, rowSpan: c.rowSpan, colSpan: c.colSpan, width: c.width, text: c.text, fill: c.fill, sides: [...c.sides], pad: [c.pad.left, c.pad.right, c.pad.top, c.pad.bottom], inner: c.inner.length })),
    };
  }

  /** 본문 표의 표 참조 목록(문서 순서). 시험·화면 개발용 손잡이. */
  tableRefs(docId: DocId): TableRef[] {
    const m = this.model(docId);
    return m.tables.map((t) => this.bodyRef(m.tables, t));
  }

  /** 표 시험 문서: 둘째 문단(번호 1)에 3×3 표(첫 줄 앞 두 칸이 합쳐짐). 칸 글은 `A`·`B1`… 식이다. */
  addTableSample(name: string): DocSummary {
    const doc = this.addEditable(name, ['표 앞 문단입니다.', '', '', '', '', '', '표 뒤 문단입니다.']);
    const m = this.model(doc.docId);
    const t = makeTable(1, 0, 3, 3, TEXT_WIDTH_PX * HU_PER_PX - NEW_TABLE_SIDE_GAP_HU);
    const [a, b] = [coverOf(t, 0, 0)!, coverOf(t, 0, 1)!];
    a.colSpan = 2;
    a.width += b.width;
    t.cells.splice(t.cells.indexOf(b), 1);
    const names = ['합침', 'C', 'D', 'E', 'F', 'G', 'H', 'I'];
    t.cells.forEach((c, i) => (c.text = names[i] ?? ''));
    m.tables.push(t);
    return doc;
  }

  /** 첫 문단에 2×2 표가 둘 달린 시험 문서: 쪽 번호나 머리말을 넣으면 두 표의 순번이 밀린다. */
  addFrontTablesSample(name: string): DocSummary {
    const doc = this.addEditable(name, ['', '', '', '', '', '', '', '', '', '', '표 뒤 문단입니다.']);
    for (const names of [['가', '나', '다', '라'], ['1', '2', '3', '4']]) {
      const t = makeTable(0, 0, 2, 2, TEXT_WIDTH_PX * HU_PER_PX - NEW_TABLE_SIDE_GAP_HU);
      t.cells.forEach((c, i) => (c.text = names[i]));
      this.model(doc.docId).tables.push(t);
    }
    return doc;
  }

  /** 칸 안 표 시험 문서: 둘째 문단(번호 1)에 2×2 표, 그 (1,`col`) 칸 안에 2×2 표. (1,0) 칸이면 그 칸에 글도 있다. */
  addNestedTableSample(name: string, col: 0 | 1 = 1): DocSummary {
    const doc = this.addEditable(name, ['표 앞 문단입니다.', '', '', '', '', '', '', '', '표 뒤 문단입니다.']);
    const m = this.model(doc.docId);
    const t = makeTable(1, 0, 2, 2, TEXT_WIDTH_PX * HU_PER_PX - NEW_TABLE_SIDE_GAP_HU);
    t.cells.forEach((c, i) => (c.text = ['가', '나', '다', col === 1 ? '' : '라'][i]));
    const host = coverOf(t, 1, col)!;
    const inner = makeTable(0, 0, 2, 2, host.width - 2 * CELL_MARGIN_HU);
    inner.cells.forEach((c, i) => (c.text = ['1', '2', '3', '4'][i]));
    host.inner.push(inner);
    m.tables.push(t);
    return doc;
  }

  /** 놓일 자리 너비(HU): 본문은 종이 글 너비, 칸 안은 칸 너비에서 안 여백을 뺀 것. */
  private placeWidth(owner: FakeCell | null): number {
    return owner ? owner.width - 2 * CELL_MARGIN_HU : TEXT_WIDTH_PX * HU_PER_PX;
  }

  /** 범위가 표 안인가(아니면 BAD_POSITION). */
  private inTable(t: FakeTable, r: CellRange): void {
    const ok = [r.top, r.left, r.bottom, r.right].every((n) => Number.isInteger(n) && n >= 0) && r.bottom < t.rows && r.right < t.cols;
    if (!ok) throw fail('BAD_POSITION');
  }

  private pointIn(t: FakeTable, at: CellAt): FakeCell {
    if (!Number.isInteger(at.row) || !Number.isInteger(at.col) || at.row < 0 || at.col < 0 || at.row >= t.rows || at.col >= t.cols) throw fail('BAD_POSITION');
    const c = coverOf(t, at.row, at.col);
    if (!c) throw fail('BAD_POSITION');
    return c;
  }

  private selOf(ref: TableRef, range: CellRange): CellSel {
    return { table: ref, range: { ...range } };
  }

  /** 표 명령 하나를 작업 사본에 적용하고 결과 커서를 돌려준다. 오류는 모두 던지기 전에 사본을 바꾸지 않는다(사본은 요청마다 새로 만든다). */
  private applyTable(w: Work, c: Extract<EditCmd, { kind: `Table${string}` }>, locks: Set<number> | undefined): TextPos {
    const guard = (p: number) => {
      if (locks?.has(p)) throw fail('PART_LOCKED');
    };
    if (c.kind === 'TableCreate') {
      this.checkPos({ ...c.at, cell: [], offset: c.at.cell.length > 0 ? 0 : c.at.offset }, w.paras);
      const owner = this.cellAt(w.tables, c.at.para, c.at.cell);
      guard(c.at.para);
      const total = this.placeWidth(owner) - NEW_TABLE_SIDE_GAP_HU;
      if (Math.floor(total / c.cols) < CELL_MIN_HU) throw fail('TABLE_TOO_NARROW');
      if (owner) {
        const t = makeTable(c.at.para, 0, c.rows, c.cols, total);
        owner.inner.push(t);
        const ref: TableRef = { section: 0, para: c.at.para, cell: c.at.cell.map((s) => ({ ...s })), control: owner.inner.length - 1 };
        return this.cellStart(ref, t, t.cells[0]);
      }
      const t = makeTable(c.at.para, c.at.offset, c.rows, c.cols, total);
      w.tables.push(t);
      w.tables.sort((x, y) => x.para - y.para || x.offset - y.offset);
      return this.cellStart(this.bodyRef(w.tables, t), t, t.cells[0]);
    }
    if (c.kind === 'TablePasteNew') {
      const kept = this.keptCells;
      if (kept?.clip !== c.clip) throw fail('BAD_ARGS');
      const pos = this.applyTable(w, { kind: 'TableCreate', at: c.at, rows: kept.rows, cols: kept.cols }, locks);
      const step = pos.cell[pos.cell.length - 1];
      const ref: TableRef = { section: 0, para: pos.para, cell: pos.cell.slice(0, -1), control: step.control };
      const { t } = this.tableAt(w.tables, ref);
      t.cells = (JSON.parse(JSON.stringify(kept.cells)) as FakeCell[]);
      w.cells = this.selOf(ref, { top: 0, left: 0, bottom: t.rows - 1, right: t.cols - 1 });
      return this.cellEnd(pos, t.cells[0]);
    }
    const ref = c.table;
    const { t, list, owner } = this.tableAt(w.tables, ref);
    guard(ref.para);
    const start = (cell: FakeCell | undefined): TextPos => this.cellStart(ref, t, cell ?? t.cells[0]);
    switch (c.kind) {
      case 'TableInsertRow': {
        if (!Number.isInteger(c.row) || c.row < 0 || c.row >= t.rows) throw fail('BAD_POSITION');
        const n = c.below ? c.row + 1 : c.row;
        const lines = colLines(t);
        for (const cell of t.cells) {
          if (cell.row >= n) cell.row++;
          else if (cell.row + cell.rowSpan > n) cell.rowSpan++;
        }
        t.rows++;
        delete t.heights;
        for (let k = 0; k < t.cols; k++) if (!coverOf(t, n, k)) t.cells.push(newCell(n, k, lines[k + 1] - lines[k]));
        sortCells(t);
        return start(coverOf(t, n, 0));
      }
      case 'TableInsertCol': {
        if (!Number.isInteger(c.col) || c.col < 0 || c.col >= t.cols) throw fail('BAD_POSITION');
        const n = c.right ? c.col + 1 : c.col;
        const before = colLines(t);
        const newW = Math.max(1, before[c.col + 1] - before[c.col]);
        for (const cell of t.cells) {
          if (cell.col >= n) cell.col++;
          else if (cell.col + cell.colSpan > n) {
            cell.colSpan++;
            cell.width += newW;
          }
        }
        t.cols++;
        for (let r = 0; r < t.rows; r++) if (!coverOf(t, r, n)) t.cells.push(newCell(r, n, newW));
        sortCells(t);
        // 표가 놓일 자리보다 넓어지면 금 자리를 모두 같은 비율로 줄인다(하나라도 최소보다 좁아지면 전체 거절).
        const lines = colLines(t);
        const total = lines[t.cols];
        const room = this.placeWidth(owner);
        if (total > room) {
          const scaled = lines.map((x) => Math.round((x * room) / total));
          const widths = t.cells.map((cell) => scaled[cell.col + cell.colSpan] - scaled[cell.col]);
          if (widths.some((x) => x < CELL_MIN_HU)) throw fail('TABLE_TOO_NARROW');
          t.cells.forEach((cell, i) => (cell.width = widths[i]));
        }
        return start(coverOf(t, 0, n));
      }
      case 'TableDeleteRows': {
        if (!Number.isInteger(c.top) || c.top < 0 || c.bottom >= t.rows) throw fail('BAD_POSITION');
        const k = c.bottom - c.top + 1;
        if (k >= t.rows) throw fail('LAST_ROW');
        t.cells = t.cells.filter((cell) => {
          const s = cell.row;
          const ov = Math.max(0, Math.min(s + cell.rowSpan - 1, c.bottom) - Math.max(s, c.top) + 1);
          if (ov === 0) {
            if (s > c.bottom) cell.row -= k;
            return true;
          }
          if (ov === cell.rowSpan) return false;
          cell.rowSpan -= ov;
          if (s >= c.top) cell.row = c.top;
          return true;
        });
        t.rows -= k;
        delete t.heights;
        return start(coverOf(t, c.top < t.rows ? c.top : c.top - 1, 0));
      }
      case 'TableDeleteCols': {
        if (!Number.isInteger(c.left) || c.left < 0 || c.right >= t.cols) throw fail('BAD_POSITION');
        const k = c.right - c.left + 1;
        if (k >= t.cols) throw fail('LAST_COL');
        const lines = colLines(t);
        t.cells = t.cells.filter((cell) => {
          const s = cell.col;
          const e = s + cell.colSpan - 1;
          const ov = Math.max(0, Math.min(e, c.right) - Math.max(s, c.left) + 1);
          if (ov === 0) {
            if (s > c.right) cell.col -= k;
            return true;
          }
          if (ov === cell.colSpan) return false;
          cell.width -= lines[Math.min(e, c.right) + 1] - lines[Math.max(s, c.left)];
          cell.colSpan -= ov;
          if (s >= c.left) cell.col = c.left;
          return true;
        });
        t.cols -= k;
        return start(coverOf(t, 0, c.left < t.cols ? c.left : c.left - 1));
      }
      case 'TableMerge': {
        const r = c.range;
        this.inTable(t, r);
        if (r.top === r.bottom && r.left === r.right) throw fail('BAD_ARGS');
        const hit = cellsIn(t, r);
        const inside = (x: FakeCell) => x.row >= r.top && x.row + x.rowSpan - 1 <= r.bottom && x.col >= r.left && x.col + x.colSpan - 1 <= r.right;
        if (!hit.every(inside)) throw fail('CELLS_NOT_RECT');
        if (hit.length === 1) throw fail('BAD_ARGS');
        const first = hit[0];
        const merged: FakeCell = {
          row: r.top, col: r.left, rowSpan: r.bottom - r.top + 1, colSpan: r.right - r.left + 1,
          width: hit.filter((x) => x.row === r.top).reduce((s, x) => s + x.width, 0),
          text: hit.map((x) => x.text).filter((x) => x !== '').join('\n'),
          fill: first.fill, sides: [...first.sides], align: first.align, pad: first.pad, inner: hit.flatMap((x) => x.inner),
        };
        t.cells = [...t.cells.filter((x) => !hit.includes(x)), merged];
        sortCells(t);
        w.cells = this.selOf(ref, r);
        return start(merged);
      }
      case 'TableSplit': {
        const cell = this.pointIn(t, c.at);
        const { row, col, rowSpan: rs, colSpan: cs } = cell;
        const lines = colLines(t, cell);
        const ws = (n: number): number[] => {
          // n개로 나눌 때 부분 너비(HU). 합은 칸 너비와 같다.
          let out: number[];
          if (n <= cs) {
            const base = Math.floor(cs / n);
            const rem = cs % n;
            let at = col;
            out = Array.from({ length: n }, (_, j) => {
              const span = base + (j < rem ? 1 : 0);
              const v = lines[at + span] - lines[at];
              at += span;
              return v;
            });
          } else {
            const per = Math.floor(cell.width / n);
            out = Array.from({ length: n }, () => per);
          }
          out[n - 1] += cell.width - out.reduce((a, b) => a + b, 0);
          return out;
        };
        const spans = (n: number, have: number): number[] => {
          if (n > have) return Array.from({ length: n }, () => 1);
          const base = Math.floor(have / n);
          return Array.from({ length: n }, (_, j) => base + (j < have % n ? 1 : 0));
        };
        if (c.into === null && rs === 1 && cs === 1) throw fail('BAD_ARGS');
        const [R, C] = c.into ?? [rs, cs];
        const rowSpans = c.into === null ? Array.from({ length: rs }, () => 1) : spans(R, rs);
        const colSpans = c.into === null ? Array.from({ length: cs }, () => 1) : spans(C, cs);
        const widths = c.into === null ? (() => {
          const out = Array.from({ length: cs }, (_, j) => lines[col + j + 1] - lines[col + j]);
          out[cs - 1] += cell.width - out.reduce((a, b) => a + b, 0);
          return out;
        })() : ws(C);
        if (widths.some((x) => x < CELL_MIN_HU)) throw fail('TABLE_TOO_NARROW');
        // 칸 수가 모자라면 격자를 키운다: 이 칸 아래(오른쪽) 경계를 넘거나 닿는 다른 칸은 늘리고, 그 뒤 칸은 민다.
        const growRows = c.into !== null && R > rs ? R - rs : 0;
        const growCols = c.into !== null && C > cs ? C - cs : 0;
        const rb = row + rs;
        const cb = col + cs;
        for (const o of t.cells) {
          if (o === cell) continue;
          if (growRows) {
            if (o.row >= rb) o.row += growRows;
            else if (o.row + o.rowSpan >= rb) o.rowSpan += growRows;
          }
          if (growCols) {
            if (o.col >= cb) o.col += growCols;
            else if (o.col + o.colSpan >= cb) o.colSpan += growCols;
          }
        }
        t.rows += growRows;
        t.cols += growCols;
        const parts: FakeCell[] = [];
        let rr = row;
        rowSpans.forEach((rsp, i) => {
          let cc = col;
          colSpans.forEach((csp, j) => {
            const part = newCell(rr, cc, widths[j]);
            part.rowSpan = rsp;
            part.colSpan = csp;
            if (i === 0 && j === 0) Object.assign(part, { text: cell.text, fill: cell.fill, sides: cell.sides, align: cell.align, pad: cell.pad, inner: cell.inner });
            parts.push(part);
            cc += csp;
          });
          rr += rsp;
        });
        t.cells = [...t.cells.filter((x) => x !== cell), ...parts];
        sortCells(t);
        const range: CellRange = { top: row, left: col, bottom: row + rs + growRows - 1, right: col + cs + growCols - 1 };
        w.cells = this.selOf(ref, range);
        return start(parts[0]);
      }
      case 'TableMoveLine': {
        if (!Number.isInteger(c.line) || c.line < 1 || c.line > t.cols || !Number.isInteger(c.delta)) throw fail('BAD_POSITION');
        if (c.delta === 0) return start(t.cells[0]);
        const next = new Map<FakeCell, number>();
        for (const cell of t.cells) {
          if (cell.col + cell.colSpan === c.line) next.set(cell, cell.width + c.delta);
          else if (c.line < t.cols && cell.col === c.line) next.set(cell, cell.width - c.delta);
        }
        if ([...next.values()].some((x) => x < CELL_MIN_HU)) throw fail('TABLE_TOO_NARROW');
        for (const [cell, v] of next) cell.width = v;
        return start(t.cells[0]);
      }
      case 'TableFill': {
        this.inTable(t, c.range);
        for (const cell of cellsIn(t, c.range)) cell.fill = c.color;
        w.cells = this.selOf(ref, c.range);
        return start(coverOf(t, c.range.top, c.range.left));
      }
      case 'TableBorder': {
        const r = c.range;
        this.inTable(t, r);
        for (const cell of cellsIn(t, r)) {
          if (c.border === 'all') cell.sides = [true, true, true, true];
          else if (c.border === 'none') cell.sides = [false, false, false, false];
          else {
            const s = cell.sides;
            cell.sides = [
              s[0] || cell.row === r.top, s[1] || cell.row + cell.rowSpan - 1 === r.bottom,
              s[2] || cell.col === r.left, s[3] || cell.col + cell.colSpan - 1 === r.right,
            ];
          }
        }
        w.cells = this.selOf(ref, r);
        return start(coverOf(t, r.top, r.left));
      }
      case 'TableAlign': {
        this.inTable(t, c.range);
        for (const cell of cellsIn(t, c.range)) cell.align = c.align;
        w.cells = this.selOf(ref, c.range);
        return start(coverOf(t, c.range.top, c.range.left));
      }
      case 'TablePad': {
        this.inTable(t, c.range);
        const hit = cellsIn(t, c.range);
        const sum = (p: FakeCell['pad']) => p.left + p.right;
        const pads = hit.map(({ pad: p }) => ({
          left: c.pad.left ?? p.left, right: c.pad.right ?? p.right, top: c.pad.top ?? p.top, bottom: c.pad.bottom ?? p.bottom,
        }));
        if (hit.some((x, i) => sum(pads[i]) > sum(x.pad) && sum(pads[i]) + CELL_MIN_TEXT_HU > x.width)) throw fail('TABLE_TOO_NARROW');
        hit.forEach((x, i) => (x.pad = pads[i]));
        w.cells = this.selOf(ref, c.range);
        return start(coverOf(t, c.range.top, c.range.left));
      }
      case 'TableRowHeight': {
        if (c.top > c.bottom || c.height < ROW_HEIGHT_MIN_HU || c.height > ROW_HEIGHT_MAX_HU) throw fail('BAD_ARGS');
        if (c.bottom >= t.rows) throw fail('BAD_POSITION');
        t.heights = { ...t.heights };
        for (let r = c.top; r <= c.bottom; r++) t.heights[r] = c.height / HU_PER_PX;
        return start(t.cells[0]);
      }
      case 'TableEqualize': {
        const r = c.range;
        if (c.axis === 'width' ? r.left >= r.right : r.top >= r.bottom) throw fail('BAD_ARGS');
        this.inTable(t, r);
        if (c.axis === 'height') {
          const hs = rowHeights(t).slice(r.top, r.bottom + 1);
          t.heights = { ...t.heights };
          for (let k = r.top; k <= r.bottom; k++) t.heights[k] = hs.reduce((a, b) => a + b, 0) / hs.length;
          return start(t.cells[0]);
        }
        const lines = colLines(t);
        const [a, b] = [lines[r.left], lines[r.right + 1]];
        for (let k = r.left; k <= r.right; k++) lines[k] = a + Math.floor(((b - a) * (k - r.left)) / (r.right + 1 - r.left));
        for (const cell of t.cells) cell.width = lines[cell.col + cell.colSpan] - lines[cell.col];
        return start(t.cells[0]);
      }
      case 'TableTitle': {
        if (c.rows > t.rows) throw fail('BAD_POSITION');
        let rows = c.rows;
        for (const cell of t.cells) if (cell.row < rows) rows = Math.max(rows, cell.row + cell.rowSpan);
        if (rows > TITLE_ROWS_MAX || (rows > 0 && rows >= t.rows)) throw fail('BAD_ARGS');
        t.titleRows = rows;
        return start(t.cells[0]);
      }
      case 'TablePaste': {
        const kept = this.keptCells;
        if (kept?.clip !== c.clip) throw fail('BAD_ARGS');
        this.inTable(t, c.range);
        const r = c.range;
        const [h, k] = [r.bottom - r.top + 1, r.right - r.left + 1];
        const whole = h % kept.rows === 0 && k % kept.cols === 0;
        const [bottom, right] = whole ? [r.bottom, r.right] : [Math.min(t.rows, r.top + kept.rows) - 1, Math.min(t.cols, r.left + kept.cols) - 1];
        for (const cell of t.cells) {
          if (cell.row < r.top || cell.row > bottom || cell.col < r.left || cell.col > right) continue;
          const from = kept.cells.find((x) => x.row === (cell.row - r.top) % kept.rows && x.col === (cell.col - r.left) % kept.cols);
          if (!from) {
            // 뜬 쪽에서 합친 칸에 가린 자리는 비운다.
            [cell.text, cell.inner] = ['', []];
            continue;
          }
          const { row: _r, col: _c, rowSpan: _rs, colSpan: _cs, width: _w, ...look } = JSON.parse(JSON.stringify(from)) as FakeCell;
          Object.assign(cell, look);
        }
        w.cells = this.selOf(ref, { top: r.top, left: r.left, bottom, right });
        return this.cellEnd(start(coverOf(t, r.top, r.left)), coverOf(t, r.top, r.left)!);
      }
      case 'TableCaption': {
        if (owner) throw fail('BAD_ARGS');
        t.caption = captioned(t.caption, c.caption, 'top');
        return start(t.cells[0]);
      }
      case 'TableSet': {
        if (c.placement) [t.placement, t.dx, t.dy] = [c.placement, 0, 0];
        if (t.placement !== 'inline') [t.dx, t.dy] = [(t.dx ?? 0) + c.dx / HU_PER_PX, (t.dy ?? 0) + c.dy / HU_PER_PX];
        if (c.width !== undefined) {
          const lines = colLines(t);
          const scaled = lines.map((x) => Math.round((x * c.width!) / lines[t.cols]));
          const widths = t.cells.map((cell) => scaled[cell.col + cell.colSpan] - scaled[cell.col]);
          if (widths.some((x) => x < CELL_MIN_HU)) throw fail('TABLE_TOO_NARROW');
          t.cells.forEach((cell, i) => (cell.width = widths[i]));
        }
        if (c.height !== undefined) {
          const hs = rowHeights(t);
          const sum = hs.reduce((a, b) => a + b, 0);
          t.heights = Object.fromEntries(hs.map((x, i) => [i, (x * c.height!) / HU_PER_PX / sum]));
        }
        return start(t.cells[0]);
      }
      case 'TableMove': {
        if (owner) throw fail('BAD_ARGS');
        if (c.para >= w.paras.length) throw fail('BAD_POSITION');
        const to = c.para + (c.after ? 1 : 0);
        const from = t.para;
        const alone = w.paras[from] === '' && w.tables.filter((x) => x.para === from).length === 1 && !w.pics.some((p) => p.para === from);
        const whole = this.selOf(ref, { top: 0, left: 0, bottom: t.rows - 1, right: t.cols - 1 });
        if (alone && (to === from || to === from + 1)) {
          w.cells = whole;
          return start(t.cells[0]);
        }
        const at = alone && to > from ? to - 1 : to;
        w.tables.splice(w.tables.indexOf(t), 1);
        const [text, shape] = alone ? [w.paras.splice(from, 1)[0], w.shapes.splice(from, 1)[0]] : ['', newShape(0)];
        const move = (p: { para: number }) => {
          if (alone && p.para > from) p.para--;
          if (p.para >= at) p.para++;
        };
        w.tables.forEach(move);
        w.pics.forEach(move);
        w.paras.splice(at, 0, text);
        w.shapes.splice(at, 0, shape);
        [t.para, t.offset] = [at, 0];
        w.tables.push(t);
        w.tables.sort((x, y) => x.para - y.para || x.offset - y.offset);
        const now = this.bodyRef(w.tables, t);
        w.cells = { ...whole, table: now };
        return this.cellStart(now, t, t.cells[0]);
      }
      case 'TableDelete': {
        const arr = owner ? list : w.tables;
        arr.splice(arr.indexOf(t), 1);
        if (owner) return { section: 0, para: ref.para, offset: 0, cell: ref.cell.map((s) => ({ ...s })) };
        return at0(t.para, t.offset);
      }
      default:
        throw fail('BAD_ARGS');
    }
  }

  /** 글 편집이 그림 자리를 따라 옮기는 규칙. `keep`이 null을 내면 그림도 함께 지워진다. */
  private movePics(w: Work, keep: (p: FakePic) => { para: number; offset: number } | null): void {
    const out: FakePic[] = [];
    for (const p of w.pics) {
      const np = keep(p);
      if (np) out.push({ ...p, ...np });
    }
    w.pics = out;
    this.sortPics(w.pics);
    // 본문 표도 글 자리를 따라 옮긴다(앵커가 지워지면 표도 지워진다).
    w.tables = w.tables.flatMap((t) => {
      const np = keep({ para: t.para, offset: t.offset } as FakePic);
      return np ? [{ ...t, ...np }] : [];
    });
    w.tables.sort((x, y) => x.para - y.para || x.offset - y.offset);
  }

  /** 명령 하나를 작업 사본(문단·그림)에 적용하고 결과 커서를 돌려준다. */
  private applyCmd(w: Work, c: EditCmd, locks: Set<number> | undefined, info: (name: string) => PicInfo | undefined): TextPos {
    const paras = w.paras;
    const guard = (...ps: number[]) => {
      if (locks && ps.some((p) => locks.has(p))) throw fail('PART_LOCKED');
    };
    w.picture = null;
    const inCell = cellCmdAt(c);
    if (inCell) {
      const cell = this.cellAt(w.tables, inCell.para, inCell.cell);
      if (locks?.has(inCell.para) && !this.openCells.has(inCell.cell[inCell.cell.length - 1].cell)) throw fail('PART_LOCKED');
      const r = cell && editCell(cell.text, c as Parameters<typeof editCell>[1]);
      if (!cell || !r) throw fail('BAD_POSITION');
      cell.text = r.text;
      return r.caret;
    }
    if (isLook(c) && c.start.cell.length > 0) {
      const cell = this.cellAt(w.tables, c.start.para, c.start.cell)!;
      if (c.kind === 'PasteFormat' && !this.brush) throw fail('BAD_ARGS');
      const whole = c.kind === 'ApplyStyle';
      if ((locks?.has(c.start.para) && (whole || !this.openCells.has(c.start.cell.at(-1)!.cell))) || (whole && c.start.cell.length > 1)) {
        if (!w.looks) throw fail('PART_LOCKED');
        w.skipped++;
        w.shut++;
      } else if (c.kind === 'FormatChars') {
        this.checkCharProps(c.props);
        if (JSON.stringify(c.start) !== JSON.stringify(c.end)) cell.look = { ...cell.look, ...(c.props as Partial<CharVals>) };
      }
      return c.end;
    }
    switch (c.kind) {
      case 'InsertText':
      case 'InsertTextAfter': {
        this.checkPos(c.at, paras);
        // 줄 나눔(Shift+Enter)은 그 글자 하나로만 온다.
        if (c.text !== '\n' && /[\r\n]/.test(c.text)) throw fail('BAD_POSITION');
        guard(c.at.para);
        const ch = cp(paras[c.at.para]);
        ch.splice(c.at.offset, 0, c.text);
        paras[c.at.para] = ch.join('');
        const n = cpLen(c.text);
        const { para, offset } = c.at;
        {
          // 친 글은 앞 글자의 모양을 물려받는다(맨 앞이면 뒤 글자, 빈 문단이면 문단 끝 모양).
          const sh = w.shapes[para];
          let v = sh.chars[offset - 1] ?? sh.chars[offset] ?? sh.tail;
          // 코드 끝에서 친 글은 코드가 아니다.
          if (v.code && !sh.chars[offset]?.code) v = { ...v, code: undefined };
          sh.chars.splice(offset, 0, ...Array.from({ length: n }, () => v));
        }
        this.movePics(w, (p) => (p.para === para && p.offset >= offset ? { para, offset: p.offset + n } : { para: p.para, offset: p.offset }));
        return at0(c.at.para, c.at.offset + n);
      }
      case 'DeleteRange': {
        this.checkPos(c.from, paras);
        this.checkPos(c.to, paras);
        const f = c.from;
        const t = c.to;
        if (f.para > t.para || (f.para === t.para && f.offset > t.offset)) throw fail('BAD_POSITION');
        guard(...Array.from({ length: t.para - f.para + 1 }, (_, i) => f.para + i));
        if (f.para === t.para) {
          const ch = cp(paras[f.para]);
          ch.splice(f.offset, t.offset - f.offset);
          paras[f.para] = ch.join('');
          w.shapes[f.para].chars.splice(f.offset, t.offset - f.offset);
          this.movePics(w, (p) => {
            if (p.para !== f.para || p.offset <= f.offset) return { para: p.para, offset: p.offset };
            if (p.offset < t.offset) return null;
            return { para: p.para, offset: p.offset - (t.offset - f.offset) };
          });
        } else {
          // 문단 경계 하나(p의 끝 → p+1의 처음)도 여기서 합치기와 같은 결과가 된다.
          const head = cp(paras[f.para]).slice(0, f.offset).join('');
          const tail = cp(paras[t.para]).slice(t.offset).join('');
          paras.splice(f.para, t.para - f.para + 1, head + tail);
          const fs = w.shapes[f.para];
          w.shapes.splice(f.para, t.para - f.para + 1, {
            ...fs, chars: [...fs.chars.slice(0, f.offset), ...w.shapes[t.para].chars.slice(t.offset)],
          });
          const gone = t.para - f.para;
          this.movePics(w, (p) => {
            if (p.para < f.para) return { para: p.para, offset: p.offset };
            if (p.para === f.para) return p.offset > f.offset ? null : { para: p.para, offset: p.offset };
            if (p.para < t.para) return null;
            if (p.para === t.para) return p.offset < t.offset ? null : { para: f.para, offset: f.offset + p.offset - t.offset };
            return { para: p.para - gone, offset: p.offset };
          });
        }
        return at0(f.para, f.offset);
      }
      case 'SplitParagraph': {
        this.checkPos(c.at, paras);
        guard(c.at.para);
        const ch = cp(paras[c.at.para]);
        paras.splice(c.at.para, 1, ch.slice(0, c.at.offset).join(''), ch.slice(c.at.offset).join(''));
        const { para, offset } = c.at;
        {
          const sh = w.shapes[para];
          w.shapes.splice(para, 1, { ...sh, chars: sh.chars.slice(0, offset) }, { ...sh, chars: sh.chars.slice(offset), pageBreak: false, number: undefined, block: sh.block?.kind === 'heading' ? undefined : sh.block });
        }
        this.movePics(w, (p) => {
          if (p.para < para) return { para: p.para, offset: p.offset };
          if (p.para === para) return p.offset >= offset ? { para: para + 1, offset: p.offset - offset } : { para, offset: p.offset };
          return { para: p.para + 1, offset: p.offset };
        });
        return at0(c.at.para + 1, 0);
      }
      case 'PageBreak': {
        // 핵심부와 같다: 문단 맨 앞이면 표시만, 가운데면 나눈다. 이미 그런 것은 할 일이 없다.
        this.checkPos(c.at, paras);
        const { para, offset } = c.at;
        // 구역 첫 문단은 맨 앞에서도 나눈다.
        if (!c.on || (offset === 0 && para > 0)) {
          if (w.shapes[para].pageBreak === c.on) return at0(para, offset);
          if (c.on && locks?.has(para) && para > 0 && !locks.has(para - 1)) {
            // 통째로 지켜지는 문단 앞: 앞 문단 끝에서 나누고(새 쪽 맨 위에 빈 문단) 알린다.
            const at = this.applyCmd(w, { kind: 'PageBreak', at: at0(para - 1, cpLen(paras[para - 1])), on: true }, undefined, info);
            w.skipped++;
            return at;
          }
          guard(para);
          w.shapes[para] = { ...w.shapes[para], pageBreak: c.on };
          return at0(para, offset);
        }
        const at = this.applyCmd(w, { kind: 'SplitParagraph', at: c.at }, locks, info);
        w.shapes[at.para] = { ...w.shapes[at.para], pageBreak: true };
        return at;
      }
      case 'MakeToc': {
        // 핵심부의 규칙을 얇게: 제목 스타일의 문단을 모아 `제목 탭 쪽`을 넣는다. 고치기는 이어진 그런 줄을 갈아 넣는다.
        if (c.at.cell.length > 0 && !c.refresh) throw fail('NOT_EDITABLE');
        if (c.at.cell.length === 0) this.checkPos(c.at, paras);
        const line = (t: string) => /\S\t\d+$/.test(t);
        const level = (p: number) => Number(/^(?:제목|개요) (\d+)$/.exec(STYLES.find((x) => x.id === w.shapes[p].style)?.name ?? '')?.[1] ?? 9);
        const old = c.refresh || line(paras[c.at.para]) ? (line(paras[c.at.para]) ? c.at.para : paras.findIndex(line)) : -1;
        if (c.refresh && old < 0) throw fail('NO_TOC');
        let from = c.at.para;
        let gone = 0;
        if (old >= 0) {
          for (from = old; from > 0 && line(paras[from - 1]); ) from--;
          while (line(paras[from + gone] ?? '')) gone++;
        } else if (c.at.offset > 0) from = this.applyCmd(w, { kind: 'SplitParagraph', at: c.at }, locks, info).para;
        const heads = paras.flatMap((t, p) => (!line(t) && t.trim() !== '' && level(p) <= (c.depth ?? 3) ? [p] : []));
        if (heads.length === 0) throw fail('NO_HEADINGS');
        const moved = (p: number) => (p < from ? p : p + heads.length - gone);
        const lines = heads.map((p) => `${paras[p]}\t${Math.floor(moved(p) / FAKE_MODEL.parasPerPage) + 1}`);
        paras.splice(from, gone, ...lines);
        w.shapes.splice(from, gone, ...lines.map((t) => newShape(cpLen(t))));
        this.movePics(w, (p) => ({ ...p, para: moved(p.para) }));
        if (c.at.cell.length > 0) return { ...c.at, para: moved(c.at.para) };
        return old >= 0 ? at0(c.at.para < from ? c.at.para : c.at.para < from + gone ? from : moved(c.at.para), c.at.para < from || c.at.para >= from + gone ? c.at.offset : 0) : at0(from + lines.length, 0);
      }
      case 'SetPageNumber': {
        if (c.pos > 10 || c.style > 16) throw fail('BAD_ARGS');
        if (c.section !== 0) throw fail('BAD_POSITION');
        const { pos, style, dash } = c;
        if ((pos === 0) !== (w.shapes[0].number === undefined) || pos > 0) {
          if (locks?.has(0)) throw fail('NOT_EDITABLE');
          w.shapes[0] = { ...w.shapes[0], number: pos === 0 ? undefined : { pos, style, dash } };
        }
        return at0(0, 0);
      }
      case 'SetPage': {
        const g = c.margins;
        if (c.section !== 0) throw fail('BAD_POSITION');
        const [w0, h0] = c.landscape ? [c.height, c.width] : [c.width, c.height];
        const ok =
          Object.values(g).every((v) => v >= 0) &&
          [c.width, c.height].every((v) => v >= 0 && v <= PAGE_MAX_HU) &&
          w0 - g.left - g.right - g.gutter >= BODY_MIN_HU &&
          h0 - g.top - g.bottom - g.header - g.footer >= BODY_MIN_HU;
        if (!ok) throw fail('BAD_ARGS');
        w.page = { width: c.width, height: c.height, landscape: c.landscape, margins: { ...g } };
        return at0(0, 0);
      }
      case 'JoinWithPrevious': {
        this.checkPos(c.at, paras);
        if (c.at.offset !== 0) throw fail('BAD_POSITION');
        if (c.at.para === 0) return at0(0, 0);
        guard(c.at.para - 1, c.at.para);
        const prevLen = cpLen(paras[c.at.para - 1]);
        paras.splice(c.at.para - 1, 2, paras[c.at.para - 1] + paras[c.at.para]);
        const q = c.at.para;
        {
          const a = w.shapes[q - 1];
          w.shapes.splice(q - 1, 2, { ...a, chars: [...a.chars, ...w.shapes[q].chars] });
        }
        this.movePics(w, (p) => {
          if (p.para < q) return { para: p.para, offset: p.offset };
          if (p.para === q) return { para: q - 1, offset: p.offset + prevLen };
          return { para: p.para - 1, offset: p.offset };
        });
        return at0(c.at.para - 1, prevLen);
      }
      case 'ReplaceRange': {
        this.checkPos(c.start, paras);
        this.checkPos(c.end, paras);
        if (c.start.para !== c.end.para || c.start.offset >= c.end.offset) throw fail('BAD_POSITION');
        if (/[\u0000-\u0008\u000a-\u001f\u007f]/.test(c.text)) throw fail('BAD_POSITION');
        const ch = cp(paras[c.start.para]);
        if (ch.slice(c.start.offset, c.end.offset).join('') !== c.expect) throw fail('BAD_POSITION');
        guard(c.start.para);
        ch.splice(c.start.offset, c.end.offset - c.start.offset, c.text);
        paras[c.start.para] = ch.join('');
        {
          const sh = w.shapes[c.start.para];
          const v = sh.chars[c.start.offset] ?? sh.tail;
          sh.chars.splice(c.start.offset, c.end.offset - c.start.offset, ...Array.from({ length: cpLen(c.text) }, () => v));
        }
        const delta = cpLen(c.text) - (c.end.offset - c.start.offset);
        const { start, end } = c;
        this.movePics(w, (p) => {
          if (p.para !== start.para || p.offset <= start.offset) return { para: p.para, offset: p.offset };
          if (p.offset < end.offset) return null;
          return { para: p.para, offset: p.offset + delta };
        });
        return at0(c.start.para, c.start.offset + cpLen(c.text));
      }
      case 'InsertPicture': {
        this.checkPos(c.at, paras);
        const pic = info(c.name);
        if (!pic) throw fail('BAD_ARGS');
        this.checkSize(c.width, c.height);
        guard(c.at.para);
        const size = c.width !== null && c.height !== null ? { width: c.width, height: c.height } : this.defaultSize(pic);
        w.pics.push({
          para: c.at.para, offset: c.at.offset, name: c.name, info: pic,
          width: size.width, height: size.height, placement: c.placement, dx: 0, dy: 0,
        });
        this.sortPics(w.pics);
        // 같은 글 자리에서는 방금 넣은 것이 뒤에 온다(안정 정렬).
        let last = -1;
        w.pics.forEach((p, i) => {
          if (p.name === c.name && p.para === c.at.para && p.offset === c.at.offset) last = i;
        });
        w.picture = this.refOf(w.pics, last);
        this.clampPic(w.pics, last);
        return at0(c.at.para, c.at.offset);
      }
      case 'SetPicture': {
        const i = this.picIndex(w, c.target);
        guard(c.target.para);
        const p = w.pics[i];
        if (c.natural && (c.width !== null || c.height !== null)) throw fail('BAD_ARGS');
        this.checkSize(c.width, c.height);
        if (!Number.isInteger(c.dx) || !Number.isInteger(c.dy)) throw fail('BAD_ARGS');
        if (c.natural) Object.assign(p, this.defaultSize(p.info));
        else if (c.width !== null && c.height !== null) {
          p.width = c.width;
          p.height = c.height;
        }
        if (c.placement !== null && c.placement !== p.placement) {
          p.placement = c.placement;
          p.dx = 0;
          p.dy = 0;
        }
        if (p.placement !== 'inline') {
          p.dx += c.dx;
          p.dy += c.dy;
        }
        this.clampPic(w.pics, i);
        w.picture = this.refOf(w.pics, i);
        return at0(p.para, p.offset);
      }
      case 'ShapePicture': {
        const i = this.picIndex(w, c.target);
        guard(c.target.para);
        const p = w.pics[i];
        const now = p.shape ?? UNSHAPED;
        const [was, crop, angle] = [now.crop, c.crop ?? now.crop, c.angle ?? now.angle];
        const kept = (x: PicCrop) => [PICTURE_CROP_FULL - x.left - x.right, PICTURE_CROP_FULL - x.top - x.bottom];
        if (angle >= 360 || (crop && kept(crop).some((k) => k <= 0)) || (c.crop && !was)) throw fail('BAD_ARGS');
        // 바로 세운 크기로 자르고 다시 돌린다. 가짜는 90도씩만 셈하고, 비스듬한 것은 크기를 그대로 둔다.
        const lying = (a: number) => a % 180 === 90;
        let [width, height] = lying(now.angle) ? [p.height, p.width] : [p.width, p.height];
        if (was && crop) [width, height] = [(width * kept(crop)[0]) / kept(was)[0], (height * kept(crop)[1]) / kept(was)[1]].map(Math.round);
        if (width < PICTURE_MIN_PX * HU_PER_PX || height < PICTURE_MIN_PX * HU_PER_PX) throw fail('BAD_ARGS');
        [p.width, p.height] = lying(angle) ? [height, width] : [width, height];
        // 자른 변은 보이는 대로 말하므로 뒤집으면 서로 바뀐다.
        const flip = c.flip ?? now.flip;
        const swap = (x: PicCrop) => ({ left: flip.horz !== now.flip.horz ? x.right : x.left, right: flip.horz !== now.flip.horz ? x.left : x.right, top: flip.vert !== now.flip.vert ? x.bottom : x.top, bottom: flip.vert !== now.flip.vert ? x.top : x.bottom });
        p.shape = { crop: crop && !c.crop ? swap(crop) : crop, angle, flip };
        this.clampPic(w.pics, i);
        w.picture = this.refOf(w.pics, i);
        return at0(p.para, p.offset);
      }
      case 'PictureCaption': {
        const p = w.pics[this.picIndex(w, c.target)];
        guard(c.target.para);
        p.caption = captioned(p.caption, c.caption, 'bottom');
        w.picture = c.target;
        return at0(p.para, p.offset);
      }
      case 'DeletePicture': {
        const i = this.picIndex(w, c.target);
        guard(c.target.para);
        const p = w.pics[i];
        w.pics.splice(i, 1);
        return at0(p.para, p.offset);
      }
      case 'FormatChars':
      case 'FormatParas':
      case 'ApplyStyle':
      case 'PasteFormat':
        return this.applyFormat(w, c, locks);
      case 'SetBlockKind':
        this.checkPos(c.start, paras);
        this.checkPos(c.end, paras);
        for (let p = c.start.para; p <= c.end.para; p++) {
          guard(p);
          w.shapes[p] = { ...w.shapes[p], block: c.block };
        }
        return at0(c.end.para, c.end.offset);
      case 'MakeZone':
      case 'DropZone':
      case 'SplitOddEven':
      case 'HideOnFirst':
      case 'InsertZoneField':
      case 'MakeNote':
      case 'DropNote':
      case 'MakeEndnote':
      case 'DropEndnote':
      case 'PasteRich':
        // 머리말·꼬리말 자리의 것은 `docEdit`이 먼저 가른다. 여기까지 온 것은 본문 자리다. 서식까지 붙이기도 먼저 푼다.
        throw fail('BAD_POSITION');
      case 'AddMemo':
      case 'SetMemo':
      case 'DropMemo':
      case 'SetLink':
      case 'AddBookmark':
      case 'DropBookmark':
      case 'InsertBox':
      case 'SetBox':
        // `editNow`가 먼저 가른다.
        throw fail('BAD_ARGS');
      default:
        // 표 명령(M3e): 혼자 오고 값 검사는 `checkTableCmds`가 마쳤다.
        return this.applyTable(w, c, locks);
    }
  }

  /** 글자 모양 값 검사(문서를 보지 않는다): 모두 비면 BAD_ARGS, 범위 밖도 BAD_ARGS. 글꼴 이름은 `checkDoc`이 본다. */
  private checkCharProps(p: CharProps): void {
    const keys = (['font', 'size', 'bold', 'italic', 'underline', 'color', 'spacing', 'ratio', 'strike', 'shade', 'code'] as const).filter((k) => p[k] != null);
    if (keys.length === 0) throw fail('BAD_ARGS');
    if (p.size != null && !inRange(p.size, SIZE_MIN_HU, SIZE_MAX_HU)) throw fail('BAD_ARGS');
    if (p.spacing != null && !inRange(p.spacing, SPACING_MIN, SPACING_MAX)) throw fail('BAD_ARGS');
    if (p.ratio != null && !inRange(p.ratio, RATIO_MIN, RATIO_MAX)) throw fail('BAD_ARGS');
    for (const k of ['bold', 'italic', 'underline', 'strike', 'code'] as const) if (p[k] != null && typeof p[k] !== 'boolean') throw fail('BAD_ARGS');
    if (p.color != null && !(typeof p.color === 'string' && /^#[0-9a-f]{6}$/.test(p.color))) throw fail('BAD_ARGS');
    if (p.shade != null && p.shade !== NO_SHADE && !(/^#[0-9a-f]{6}$/.test(p.shade) && !['#000000', '#ffffff'].includes(p.shade))) throw fail('BAD_ARGS');
    if (p.font != null && (typeof p.font !== 'string' || p.font === '')) throw fail('BAD_ARGS');
  }

  /** 문단 모양 값 검사(문서를 보지 않는다). 글머리표·번호 모양이 문서에 있는지는 `checkDoc`이 본다. */
  private checkParaProps(p: ParaProps): void {
    const keys = (['align', 'lineSpacing', 'indent', 'marginLeft', 'marginRight', 'spaceBefore', 'spaceAfter', 'head'] as const).filter(
      (k) => p[k] != null,
    );
    if (keys.length === 0) throw fail('BAD_ARGS');
    if (p.align != null && !ALIGNS.has(p.align)) throw fail('BAD_ARGS');
    const ls = p.lineSpacing;
    if (ls != null) {
      const ok = ls.kind === 'percent' ? inRange(ls.value, 0, LINE_PCT_MAX) : ls.kind === 'fixed' && inRange(ls.value, 0, SIZE_MAX_HU);
      if (!ok) throw fail('BAD_ARGS');
    }
    if (p.indent != null && !inRange(p.indent, -INDENT_MAX_HU, INDENT_MAX_HU)) throw fail('BAD_ARGS');
    for (const k of ['marginLeft', 'marginRight', 'spaceBefore', 'spaceAfter'] as const) {
      if (p[k] != null && !inRange(p[k], 0, MARGIN_MAX_HU)) throw fail('BAD_ARGS');
    }
    const h = p.head;
    if (h != null) {
      if (h.kind === 'level') {
        if (!inRange(h.value, 0, LEVEL_MAX - 1)) throw fail('BAD_ARGS');
      } else if (h.kind === 'bullet' || h.kind === 'number') {
        if (!inRange(h.value, 0, 0xffff)) throw fail('BAD_ARGS');
      } else if (h.kind !== 'off') {
        throw fail('BAD_ARGS');
      }
    }
  }

  /**
   * 문서를 보는 검사(잠금을 거른 뒤, 바꾸기 전). 글꼴을 바꿀 수 없는 문서(`fontAddable` false)면 글꼴 바꾸기 전부가
   * FONT_NOT_ALLOWED다(문서에 있는 이름이어도). 바꿀 수 있으면 문서 글꼴·고정 목록에 없는 이름이 FONT_NOT_FOUND이고,
   * 문서에 없던 고정 목록 글꼴은 문서에 들어온다. 글머리표·번호 모양이 없으면 NO_BULLET·NO_NUMBERING, 없는 스타일은 STYLE_NOT_FOUND.
   */
  private checkDoc(w: Work, c: Extract<EditCmd, { kind: 'FormatChars' | 'FormatParas' | 'ApplyStyle' | 'PasteFormat' }>): void {
    if (c.kind === 'FormatChars') {
      const font = c.props.font;
      if (font == null) return;
      if (!w.cfg.fontAddable) throw fail('FONT_NOT_ALLOWED');
      if (!w.fonts.has(font) && !(FIXED_FONTS as readonly string[]).includes(font)) throw fail('FONT_NOT_FOUND');
      w.fonts.add(font);
    } else if (c.kind === 'FormatParas') {
      const h = c.props.head;
      if (h?.kind === 'bullet' && w.cfg.bullet === null) throw fail('NO_BULLET');
      if (h?.kind === 'number' && w.cfg.numbering === null) throw fail('NO_NUMBERING');
    } else if (c.kind === 'PasteFormat') {
      const { font } = this.brush!.char;
      w.leftOut = [];
      if (!w.fonts.has(font)) w.leftOut.push({ kind: 'font', name: font });
      const { head } = this.brush!.para;
      if ((head === 'bullet' && w.cfg.bullet === null) || (head === 'number' && w.cfg.numbering === null)) w.leftOut.push({ kind: 'head' });
    } else if (!STYLES.some((x) => x.id === c.style)) {
      throw fail('STYLE_NOT_FOUND');
    }
  }

  /**
   * 모양 명령 하나. 검사 차례는 핵심부와 같다: ① 고칠 수 있는 문서(docEdit가 먼저 본다) ② 범위 규칙(같은 그릇, start ≤ end:
   * BAD_POSITION) ③ 값(BAD_ARGS) ④ 문서 위치(BAD_POSITION) ⑤ 잠금(모두 잠김 PART_LOCKED, 일부면 건너뛰고 `w.skipped`에 센다.
   * 요청이 모양 명령뿐이면 모두 잠겨도 건너뛰기만 하고 요청의 명령이 모두 그럴 때 거절한다)
   * ⑥ 문서를 보는 검사(`checkDoc`) ⑦ 실행. 칠 곳이 없으면(빈 구간뿐) ⑤·⑥ 없이 아무것도 안 한다.
   */
  private applyFormat(w: Work, c: Extract<EditCmd, { kind: 'FormatChars' | 'FormatParas' | 'ApplyStyle' | 'PasteFormat' }>, locks: Set<number> | undefined): TextPos {
    const { start, end } = c;
    if (JSON.stringify(start.cell) !== JSON.stringify(end.cell) || start.section !== end.section) throw fail('BAD_POSITION');
    if (start.para > end.para || (start.para === end.para && start.offset > end.offset)) throw fail('BAD_POSITION');
    if (c.kind === 'FormatChars') this.checkCharProps(c.props);
    else if (c.kind === 'FormatParas') this.checkParaProps(c.props);
    else if (c.kind === 'PasteFormat' && !this.brush) throw fail('BAD_ARGS');
    this.checkPos(start, w.paras);
    this.checkPos(end, w.paras);
    const caret = at0(end.para, end.offset);
    const targets: { para: number; s: number; e: number }[] = [];
    for (let p = start.para; p <= end.para; p++) {
      const len = w.shapes[p].chars.length;
      const s = p === start.para ? start.offset : 0;
      const e = p === end.para ? end.offset : len;
      if (c.kind === 'FormatChars') {
        if (e > s) targets.push({ para: p, s, e });
      } else {
        targets.push({ para: p, s: 0, e: len });
      }
    }
    if (targets.length === 0) return caret;
    const open = targets.filter((t) => !locks?.has(t.para));
    if (open.length === 0) {
      if (!w.looks) throw fail('PART_LOCKED');
      w.skipped += targets.length;
      w.shut++;
      return caret;
    }
    this.checkDoc(w, c);
    w.skipped += targets.length - open.length;
    for (const t of open) {
      const sh = w.shapes[t.para];
      if (c.kind === 'FormatChars') {
        const pr = c.props;
        const next = (v: FakeChar): FakeChar => ({
          font: pr.font ?? v.font, size: pr.size ?? v.size, bold: pr.bold ?? v.bold, italic: pr.italic ?? v.italic,
          underline: pr.underline ?? v.underline, color: pr.color ?? v.color, spacing: pr.spacing ?? v.spacing, ratio: pr.ratio ?? v.ratio,
          strike: pr.strike ?? v.strike, shade: pr.shade ?? v.shade, code: pr.code == null ? v.code : pr.code || undefined,
        });
        for (let i = t.s; i < t.e; i++) sh.chars[i] = next(sh.chars[i]);
      } else if (c.kind === 'FormatParas') {
        const pr = c.props;
        const v = sh.para;
        let head = v.head;
        let level = v.level;
        const h = pr.head;
        if (h?.kind === 'off') head = 'none';
        else if (h?.kind === 'bullet') head = 'bullet';
        else if (h?.kind === 'number') head = 'number';
        else if (h?.kind === 'level' && v.head !== 'none') level = h.value; // 머리가 없는 문단은 건너뛴다(세지 않는다)
        sh.para = {
          align: pr.align ?? v.align,
          lineSpacing: pr.lineSpacing ? { kind: pr.lineSpacing.kind, value: pr.lineSpacing.value } : v.lineSpacing,
          indent: pr.indent ?? v.indent, marginLeft: pr.marginLeft ?? v.marginLeft, marginRight: pr.marginRight ?? v.marginRight,
          spaceBefore: pr.spaceBefore ?? v.spaceBefore, spaceAfter: pr.spaceAfter ?? v.spaceAfter, head, level,
        };
      } else if (c.kind === 'PasteFormat') {
        const { char, para } = this.brush!;
        const left = new Set(w.leftOut.map((x) => x.kind));
        const own = (v: FakeChar): FakeChar => ({ ...char, font: left.has('font') ? v.font : char.font });
        const from = t.para === start.para ? start.offset : 0;
        const to = t.para === end.para ? end.offset : sh.chars.length;
        for (let i = from; i < to; i++) sh.chars[i] = own(sh.chars[i]);
        if (sh.chars.length === 0) sh.tail = own(sh.tail);
        sh.para = left.has('head') ? { ...para, head: sh.para.head, level: sh.para.level } : { ...para };
      } else if (sh.style !== c.style) {
        const st = STYLES.find((x) => x.id === c.style)!;
        const look = (v: CharVals): CharVals => ({ ...v, size: st.size, bold: st.bold });
        sh.chars = sh.chars.map(look);
        sh.tail = look(sh.tail);
        sh.para = { ...st.para, head: sh.para.head, level: sh.para.level };
        sh.style = st.id;
      }
    }
    return caret;
  }

  /** 떠 있는 그림의 오프셋을 쪽 안으로 자른다(저장되는 값 자체를 맞춘다). */
  private clampPic(pics: FakePic[], i: number): void {
    const p = pics[i];
    if (p.placement === 'inline') {
      p.dx = 0;
      p.dy = 0;
      return;
    }
    const base = this.rectOf(at0(p.para, p.offset));
    const r = this.picRect(pics, i);
    p.dx = Math.round((r.x - base.x) * HU_PER_PX);
    p.dy = Math.round((r.y - base.y) * HU_PER_PX);
  }

  private caretBeforeOf(c: EditCmd): TextPos {
    switch (c.kind) {
      case 'InsertText':
      case 'InsertTextAfter':
      case 'MakeNote':
      case 'DropNote':
      case 'MakeEndnote':
      case 'DropEndnote':
      case 'SplitParagraph':
      case 'JoinWithPrevious':
      case 'PageBreak':
      case 'MakeToc':
        return { ...c.at, cell: [] };
      case 'SetPage':
        return at0(0, 0);
      case 'DeleteRange':
        return { ...c.from, cell: [] };
      case 'ReplaceRange':
      case 'AddMemo':
      case 'SetLink':
        return { ...c.start, cell: [] };
      case 'InsertPicture':
      case 'InsertBox':
        return { ...c.at, cell: [] };
      case 'SetPicture':
      case 'ShapePicture':
      case 'PictureCaption':
      case 'SetBox':
      case 'DeletePicture':
        return at0(c.target.para, 0);
      case 'FormatChars':
      case 'FormatParas':
      case 'ApplyStyle':
      case 'PasteFormat':
      case 'SetBlockKind':
        return { ...c.start, cell: [] };
      case 'PasteRich':
      case 'TableCreate':
      case 'TablePasteNew':
      case 'SetMemo':
      case 'DropMemo':
      case 'AddBookmark':
      case 'DropBookmark':
        return { ...c.at, cell: [] };
      case 'SetPageNumber':
      case 'MakeZone':
      case 'DropZone':
      case 'SplitOddEven':
      case 'HideOnFirst':
      case 'InsertZoneField':
        return at0(0, 0);
      default:
        return at0(c.table.para, 0);
    }
  }

  /** 표 명령의 문서를 보지 않는 검사(핵심부 `table::precheck`와 같다): 혼자 오기·범위 순서·나누기 수는 BAD_ARGS, 새 표 크기는 TABLE_SIZE. */
  private checkTableCmds(cmds: EditCmd[]): void {
    const isTable = (c: EditCmd) => c.kind.startsWith('Table');
    if (!cmds.some(isTable)) return;
    if (cmds.length > 1) throw fail('BAD_ARGS');
    const c = cmds[0];
    const ordered = (r: { top: number; left: number; bottom: number; right: number }) => r.top <= r.bottom && r.left <= r.right;
    switch (c.kind) {
      case 'TableDeleteRows':
        if (c.top > c.bottom) throw fail('BAD_ARGS');
        break;
      case 'TableDeleteCols':
        if (c.left > c.right) throw fail('BAD_ARGS');
        break;
      case 'TableBorder':
        if (!ordered(c.range) || (c.line?.width ?? 0) >= BORDER_WIDTHS_MM.length || !/^#[0-9a-fA-F]{6}$/.test(c.line?.color ?? '#000000')) throw fail('BAD_ARGS');
        break;
      case 'TableMerge':
      case 'TableAlign':
      case 'TablePaste':
        if (!ordered(c.range)) throw fail('BAD_ARGS');
        break;
      case 'TablePad': {
        const p = [c.pad.left, c.pad.right, c.pad.top, c.pad.bottom].filter((v) => v !== null);
        if (!ordered(c.range) || p.length === 0 || p.some((v) => v > CELL_PAD_MAX_HU)) throw fail('BAD_ARGS');
        break;
      }
      case 'TableFill':
        if (!ordered(c.range) || (c.color !== null && !/^#[0-9a-fA-F]{6}$/.test(c.color))) throw fail('BAD_ARGS');
        break;
      case 'TableSplit':
        if (c.into !== null) {
          const [n, m] = c.into;
          if (n < 1 || m < 1 || n > SPLIT_MAX || m > SPLIT_MAX || (n === 1 && m === 1)) throw fail('BAD_ARGS');
        }
        break;
      case 'TableCreate':
        if (c.rows < 1 || c.cols < 1 || c.rows > TABLE_MAX_ROWS || c.cols > TABLE_MAX_COLS) throw fail('TABLE_SIZE');
        break;
      default:
        break;
    }
  }

  /** 쪽 표 목록: 쪽마다 그 쪽의 표(바깥 표가 먼저). 없는 쪽은 빈 목록이다. */
  async tables(docId: DocId, pages: number[]): Promise<DocTables> {
    return this.request('doc_tables', { docId, pages }, docId, (_e, m) => {
      if (pages.length > TABLES_PAGES_MAX) throw fail('BAD_ARGS');
      const seen = [...new Set(pages)];
      const locks = this.locked.get(docId);
      const placed = this.placeTables(m.tables);
      return {
        docId,
        revision: m.revision,
        pages: seen.map((page) => ({
          page,
          tables: placed
            .filter((p) => p.page === page)
            .map((p): TableItem => ({
              at: p.ref,
              anchor: p.depth === 0 ? at0(p.ref.para, p.t.offset) : { section: 0, para: p.ref.para, offset: 0, cell: p.ref.cell },
              page: p.page, x: p.x, y: p.y, w: p.w, h: p.h,
              rows: p.t.rows, cols: p.t.cols, depth: p.depth, placeW: p.placeW,
              locked: m.viewOnly !== undefined || (locks?.has(p.ref.para) ?? false),
              titleRows: p.t.titleRows ?? 0, splits: true, placement: p.t.placement ?? 'block', ...(p.t.caption && { caption: p.t.caption }),
              cells: p.boxes,
              over: boxesOver(m, p.page),
            })),
        })),
      };
    });
  }

  async docEdit(docId: DocId, cmds: EditCmd[], caret?: CaretSpot): Promise<EditResult> {
    return this.request('doc_edit', { docId, cmds, ...(caret ? { caret } : {}) }, docId, (e, m) => {
      if (!caret) return this.editNow(e, m, cmds);
      // 가짜의 명령은 그릇 하나씩만 고친다: 그릇마다 나누어 고치고 되돌리기를 하나로 모은다. 하나라도 거절이면 모두 되돌린다.
      const was = { ...m, undo: [...m.undo], redo: [...m.redo] };
      const groups = new Map<Slot | null, EditCmd[]>();
      for (const c of cmds) {
        const slot = 'start' in c ? this.marginOf(m, c.start) : null;
        groups.set(slot, [...(groups.get(slot) ?? []), c]);
      }
      try {
        for (const own of groups.values()) this.editNow(e, m, own);
      } catch (x) {
        Object.assign(m, was);
        throw x;
      }
      const made = m.undo.splice(was.undo.length);
      const first = made[0];
      m.undo.push({
        ...made[made.length - 1], before: first.before, picsBefore: first.picsBefore, tablesBefore: first.tablesBefore, shapesBefore: first.shapesBefore, pageBefore: first.pageBefore,
        margins: { before: was.margins, after: m.margins ?? {} }, held: cmds,
      });
      m.revision = was.revision + 1;
      return this.heldResult(e, m, caret, cmds);
    });
  }

  /** 커서를 지키는 묶음의 답: `caret`이 `cmds`를 지난(`back`이면 되돌린) 뒤 있을 자리. */
  private heldResult(e: Entry, m: EditModel, caret: CaretSpot, cmds: EditCmd[], back = false): EditResult {
    const pos = (back ? [...cmds].reverse() : cmds).reduce((p, c) => {
      if (c.kind !== 'ReplaceRange' || p.para !== c.start.para || !samePath(p.cell, c.start.cell) || p.offset <= c.start.offset) return p;
      const [old, now] = [c.end.offset - c.start.offset, cpLen(c.text)];
      const [from, to] = back ? [now, old] : [old, now];
      const inside = p.offset - c.start.offset;
      return { ...p, offset: c.start.offset + (inside >= from ? inside - from + to : Math.min(inside, to)) };
    }, caret.pos);
    return { ...beside(this.result(e, m, pos, null, 0), caret.after), heldCaret: true };
  }

  private editNow(e: Entry, m: EditModel, cmds: EditCmd[]): EditResult {
    const docId = e.docId;
    if (m.viewOnlyNext) {
      m.viewOnlyNext = false;
      m.viewOnly = 'NOT_PRESERVABLE';
    }
    if (m.viewOnly) throw fail('NOT_EDITABLE');
    const reject = this.editRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: MESSAGES[reject as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${reject}).` });
    if (cmds.length === 0) throw fail('EDIT_FAILED');
    // 표 명령과 그림 명령이 섞이면 그림 검사가 먼저라 BAD_POSITION이다(핵심부 `apply`와 같은 차례).
    // 그림 명령끼리 여러 개 오는 것은 핵심부는 막지만 이 가짜는 지금까지 받아 왔고 시험이 기대고 있어 그대로 둔다.
    const isPic = (c: EditCmd) => c.kind === 'InsertPicture' || c.kind === 'SetPicture' || c.kind === 'ShapePicture' || c.kind === 'PictureCaption' || c.kind === 'DeletePicture';
    if (cmds.length > 1 && cmds.some(isPic) && cmds.some((c) => c.kind.startsWith('Table'))) throw fail('BAD_POSITION');
    const boxed = cmds.find((c) => c.kind === 'InsertBox' || c.kind === 'SetBox' || ((c.kind === 'SetPicture' || c.kind === 'DeletePicture') && c.target.control === BOX_CONTROL));
    if (boxed) {
      if (cmds.length > 1) throw fail('BAD_POSITION');
      return this.changeBox(e, m, boxed as Extract<EditCmd, { kind: 'InsertBox' | 'SetPicture' | 'DeletePicture' | 'SetBox' }>);
    }
    const [turn] = cmds;
    if (turn.kind === 'ShapePicture' && cmds.length === 1) {
      const p = m.pics.find((_, i) => JSON.stringify(this.refOf(m.pics, i)) === JSON.stringify(turn.target));
      const [now, to] = [p?.shape ?? UNSHAPED, { crop: turn.crop, angle: turn.angle, flip: turn.flip }];
      const same = (to.crop === undefined || JSON.stringify(to.crop) === JSON.stringify(now.crop)) && (to.angle === undefined || to.angle === now.angle) && (to.flip === undefined || JSON.stringify(to.flip) === JSON.stringify(now.flip));
      // 이미 그런 모양이면 고친 것이 없다(수정 번호가 그대로다).
      if (p && same) return this.result(e, m, at0(p.para, p.offset), turn.target, 0);
    }
    const arrange = cmds.find((c) => c.kind === 'MakeZone' || c.kind === 'DropZone' || c.kind === 'SplitOddEven' || c.kind === 'HideOnFirst');
    if (arrange) {
      if (cmds.length > 1) throw fail('BAD_ARGS');
      return this.arrangeMargin(e, m, arrange);
    }
    const note = cmds.find((c) => c.kind === 'MakeNote' || c.kind === 'DropNote' || c.kind === 'MakeEndnote' || c.kind === 'DropEndnote');
    if (note) {
      if (cmds.length > 1) throw fail('BAD_ARGS');
      return this.changeNote(e, m, note);
    }
    const memo = cmds.find((c) => c.kind === 'AddMemo' || c.kind === 'SetMemo' || c.kind === 'DropMemo');
    if (memo) {
      if (cmds.length > 1) throw fail('BAD_ARGS');
      return memo.kind === 'AddMemo' ? this.addMemo(e, m, memo) : this.changeMemo(e, m, memo);
    }
    const anchor = cmds.find((c) => c.kind === 'SetLink' || c.kind === 'AddBookmark' || c.kind === 'DropBookmark');
    if (anchor) {
      if (cmds.length > 1) throw fail('BAD_ARGS');
      return this.changeAnchor(e, m, anchor);
    }
    const rich = this.unfoldRich(cmds);
    if (rich) {
      const format: string | null = this.summary(e, true).format;
      if (format === 'md') throw fail('MD_EDIT_UNSUPPORTED');
      if (format === 'odt') throw fail('ODT_EDIT_UNSUPPORTED');
    }
    if (rich) cmds = rich.cmds;
    const spots = cmds.flatMap((c) => ('at' in c && 'cell' in c.at ? [c.at] : 'from' in c ? [c.from, c.to] : 'start' in c ? [c.start, c.end] : []));
    const margin = spots.map((p) => this.marginOf(m, p)).find((w) => w !== null);
    if (margin) return this.editMargin(e, m, margin, cmds, rich);
    this.checkTableCmds(cmds);
    if (cmds.some((c) => c.kind === 'InsertPicture' || c.kind === 'SetPicture' || c.kind === 'ShapePicture' || c.kind === 'PictureCaption' || c.kind === 'DeletePicture')) {
      const code = this.pictureRejects.shift();
      if (code) throw new BackendError({ code, message: MESSAGES[code as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${code}).` });
    }
    const work: Work = {
      paras: [...m.paragraphs], pics: m.pics.map((p) => ({ ...p })), picture: null, tables: cloneTables(m.tables), cells: null,
      shapes: cloneShapes(m.shapes), page: m.page, fonts: new Set(m.fonts), cfg: m.cfg, skipped: 0, looks: cmds.every(isLook), shut: 0, leftOut: [],
    };
    let caret = at0(0, 0);
    const locks = this.locked.get(docId);
    const store = this.pictureStore.get(docId);
    const pageCfg = this.pageCfgs.get(docId)?.(m.page);
    if (pageCfg?.locked && cmds.some((c) => c.kind === 'SetPage')) throw fail('PART_LOCKED');
    const stays = cmds.every((c) => c.kind === 'SetPage' || SHAPES_TABLE.has(c.kind));
    const format: string | null = this.summary(e, true).format;
    const md = format === 'md';
    for (const c of cmds) {
      if (c.kind === 'SetBlockKind' && !md) {
        if (format !== 'odt') throw fail('BAD_ARGS');
        if (c.block.kind === 'heading') throw fail('ODT_EDIT_UNSUPPORTED');
      }
      if (c.kind !== 'FormatChars') continue;
      const { bold: _b, italic: _i, strike: _s, code, ...others } = c.props;
      if (!md && code != null) throw fail('BAD_ARGS');
      if (md && Object.values(others).some((v) => v != null)) throw fail('MD_EDIT_UNSUPPORTED');
    }
    let notes = notesIn(m.margins);
    /** 지우거나 이은 뒤 커서가 그 뒤에 설 번호. */
    const cutAt = (c: EditCmd): number | undefined => {
      const spot = cutSpot(c, work.paras);
      const cut = spot ? notes.findLastIndex((n) => n.mark.para === spot.para && n.mark.offset === spot.offset) : -1;
      return cut < 0 ? undefined : NOTE_CONTROL + cut;
    };
    const firstCut = cutAt(cmds[0]);
    let side: number | undefined;
    for (const c of cmds) {
      if (c.kind === 'InsertTextAfter' && !notes.some((n, i) => NOTE_CONTROL + i === c.control && n.mark.para === c.at.para && n.mark.offset === c.at.offset)) throw fail('BAD_POSITION');
      // 지운 자리에 붙은 빈 넣기는 번호의 같은 쪽에 남는다(핵심부와 같다).
      const goesOn = (c.kind === 'InsertText' || c.kind === 'InsertTextAfter') && c.text === '' && c.at.para === caret.para && c.at.offset === caret.offset && JSON.stringify(c.at.cell) === JSON.stringify(caret.cell);
      if (!goesOn) side = cutAt(c);
      // 흉내 낸 구역의 명령은 하나뿐인 구역의 것으로 푼다.
      const own = c.kind === 'SetPage' && c.section === (pageCfg?.section ?? 0) ? { ...c, section: 0 } : c;
      const paras = [...work.paras];
      caret = this.applyCmd(work, own, locks, (name) => store?.get(name));
      notes = notes.flatMap((n, i) => {
        const mark = movedMark(n.mark, i, c, paras);
        return mark ? [{ ...n, mark }] : [];
      });
    }
    if (work.shut === cmds.length) throw fail('PART_LOCKED');
    rich?.lay(work, (p) => p);
    const margins = notesIn(m.margins).length > 0 ? { before: m.margins, after: withNotes(m.margins, notes) } : undefined;
    // 여기까지 오류가 없었다: 이제 조합 칸을 비우고 반영한다(수정 번호는 요청 하나에 1).
    const cleared = this.clearCompose(m);
    m.fonts = work.fonts;
    // 모양 명령뿐이고 아무것도 바뀌지 않았으면 같은 값이다: 기록·수정 번호·저장 표시 모두 그대로(조합 칸을 비웠으면 글이 바뀐 것이라 번호만 올린다).
    const onlyFormat = cmds.every((c) => isLook(c) || c.kind === 'PageBreak' || c.kind === 'SetPageNumber' || c.kind === 'SetPage');
    if (onlyFormat && JSON.stringify([work.paras, work.shapes, work.pics, work.page, work.tables]) === JSON.stringify([m.paragraphs, m.shapes, m.pics, m.page, m.tables])) {
      if (cleared) m.revision++;
      return withLeft(this.result(e, m, caret, null, work.skipped, null, stays), work);
    }
    // 표 명령인데 아무것도 바뀌지 않았으면(같은 값 채우기, 0 옮기기 …) 기록·수정 번호·저장 표시 모두 그대로다.
    if (cmds[0].kind.startsWith('Table') && JSON.stringify(work.tables) === JSON.stringify(m.tables)) {
      if (cleared) m.revision++;
      return this.result(e, m, caret, null, 0, work.cells, stays);
    }
    const [was, front] = [pageControls(m), m.front];
    m.undo.push({
      before: m.paragraphs, after: work.paras, picsBefore: m.pics, picsAfter: work.pics,
      tablesBefore: m.tables, tablesAfter: work.tables,
      shapesBefore: m.shapes, shapesAfter: work.shapes,
      pageBefore: m.page, pageAfter: work.page,
      caretBefore: this.caretBeforeOf(cmds[0]), caretAfter: caret,
      stay: stays || cmds.every((c) => c.kind === 'SetPage' || c.kind === 'SetPageNumber'),
      margins, sides: historySides(cmds, firstCut, side),
    });
    m.redo = [];
    if (margins) m.margins = margins.after;
    m.paragraphs = work.paras;
    m.pics = work.pics;
    m.tables = work.tables;
    m.shapes = work.shapes;
    m.page = work.page;
    const numbered = cmds[0].kind === 'SetPageNumber';
    const slid = numbered ? this.restack(m, this.frontAfter(m, was)) : {};
    if (numbered) m.undo[m.undo.length - 1].front = { before: front, after: m.front };
    this.markPending(m);
    this.noteSource(m, cmds.some((c) => c.kind === 'ReplaceRange') ? 'replace' : 'typed');
    return { ...withLeft(beside(this.bump(e, m, caret, work.picture, work.skipped, work.cells, stays), side), work), ...slid };
  }

  async docUndo(docId: DocId, caret?: CaretSpot): Promise<EditResult | null> {
    return this.request('doc_undo', { docId, ...(caret ? { caret } : {}) }, docId, (e, m) => {
      const cleared = this.clearCompose(m);
      const snap = m.undo.pop();
      if (!snap) {
        if (cleared) m.revision++;
        return null;
      }
      m.redo.push(snap);
      m.paragraphs = snap.before;
      m.pics = snap.picsBefore;
      m.tables = snap.tablesBefore;
      m.shapes = snap.shapesBefore;
      m.page = snap.pageBefore;
      if (snap.margins) m.margins = snap.margins.before;
      if (snap.memos) this.memosOf.set(docId, snap.memos.before);
      if (snap.anchors) this.anchorsOf.set(docId, snap.anchors.before);
      const slid = snap.front ? this.restack(m, snap.front.before) : {};
      this.markPending(m);
      this.noteSource(m, 'typed');
      if (snap.held && caret) {
        m.revision++;
        return this.heldResult(e, m, caret, snap.held, true);
      }
      return { ...beside(this.bump(e, m, snap.caretBefore, null, 0, null, snap.stay), snap.sides?.before), ...slid };
    });
  }

  async docRedo(docId: DocId, caret?: CaretSpot): Promise<EditResult | null> {
    return this.request('doc_redo', { docId, ...(caret ? { caret } : {}) }, docId, (e, m) => {
      const cleared = this.clearCompose(m);
      const snap = m.redo.pop();
      if (!snap) {
        if (cleared) m.revision++;
        return null;
      }
      m.undo.push(snap);
      m.paragraphs = snap.after;
      m.pics = snap.picsAfter;
      m.tables = snap.tablesAfter;
      m.shapes = snap.shapesAfter;
      m.page = snap.pageAfter;
      if (snap.margins) m.margins = snap.margins.after;
      if (snap.memos) this.memosOf.set(docId, snap.memos.after);
      if (snap.anchors) this.anchorsOf.set(docId, snap.anchors.after);
      const slid = snap.front ? this.restack(m, snap.front.after) : {};
      this.markPending(m);
      this.noteSource(m, 'typed');
      if (snap.held && caret) {
        m.revision++;
        return this.heldResult(e, m, caret, snap.held);
      }
      return { ...beside(this.bump(e, m, snap.caretAfter, null, 0, null, snap.stay), snap.sides?.after), ...slid };
    });
  }

  async docCompose(docId: DocId, at: TextPos, text: string, after?: number): Promise<EditResult> {
    return this.request('doc_compose', { docId, at, text, ...(after === undefined ? {} : { after }) }, docId, (e, m) => {
      const which = this.marginOf(m, at);
      if (which) {
        if (m.margins?.[which]?.locked && text !== '') throw fail('PART_LOCKED');
        this.checkPos(innerPos(at), m.margins![which]!.paras);
        if (afterNumber(which, innerPos(at)).offset !== at.offset) throw fail('BAD_POSITION');
        m.compose = text === '' ? null : { at, text };
        return this.bump(e, m, { ...at, offset: at.offset + cpLen(text) });
      }
      // 위치는 임시 글이 없는 문서 기준이다.
      this.checkPos(at, m.paragraphs);
      if (/[\r\n]/.test(text)) throw fail('EDIT_FAILED');
      m.compose = text === '' ? null : { at: { ...at, cell: [] }, text };
      return beside(this.bump(e, m, at0(at.para, at.offset + cpLen(text))), text === '' ? after : undefined);
    });
  }

  async docHit(docId: DocId, page: number, x: number, y: number): Promise<Caret | null> {
    return this.request('doc_hit', { docId, page, x, y }, docId, (e, m) => {
      const pages = this.pagesOf(e);
      if (!Number.isInteger(page) || page < 0 || page >= pages.length) throw fail('PAGE_OUT_OF_RANGE');
      const paras = this.effective(m);
      const area = this.noteLines(m, page);
      const row = area.lines[Math.floor((y - area.top) / FAKE_MODEL.lineHeight)];
      if (row) {
        const at = Math.floor((x - FAKE_MODEL.originX) / FAKE_MODEL.charWidth);
        const pos = this.outer(m, row.slot, afterNumber(row.slot, at0(row.para, Math.max(0, Math.min(at, cpLen(row.text))))));
        m.zonePage = null;
        const { shut, mark } = m.margins![row.slot]!;
        if (shut === 'place' || shut === 'layout') return { pos: markPos(mark!), rect: null, shut };
        return { pos, rect: this.anyRect(m, pos), zone: this.zoneName(m, row.slot), ...(shut ? { shut } : {}) };
      }
      const box = m.margins?.box;
      const f = box?.frame;
      if (f && boxPage(m) === page) {
        const [col, para] = [Math.floor((x - f.x) / FAKE_MODEL.charWidth), Math.floor((y - f.y) / FAKE_MODEL.lineHeight)];
        if (col >= 0 && col < (f.cols ?? BOX_COLS) && para >= 0 && para < f.lines) {
          const texts = this.marginParas(m, 'box');
          const row = Math.min(para, texts.length - 1);
          const pos = this.outer(m, 'box', at0(row, Math.min(col, cpLen(texts[row]))));
          m.zonePage = null;
          return { pos, rect: this.anyRect(m, pos), zone: 'textBox' };
        }
      }
      if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
      // 머리말·꼬리말 상자 안이면 답이 없다. 글이 없는 다른 곳(그 밖의 여백, 글 아래)은 가장 가까운 본문이다.
      const b = pages[page];
      const [head, foot] = [b.headerBottom ?? FAKE_MODEL.originY, b.footerTop ?? b.height - FAKE_MODEL.originY];
      const inside = x >= FAKE_MODEL.originX && x <= b.width - FAKE_MODEL.originX;
      if (inside && ((y >= MARGIN_PAD && y < head) || (y > foot && y <= b.height - MARGIN_PAD))) return null;
      const starts = pageStarts(m.shapes);
      const line = Math.max(0, Math.min(Math.floor((y - FAKE_MODEL.originY) / FAKE_MODEL.lineHeight), FAKE_MODEL.parasPerPage - 1));
      const para = Math.min(starts[page] + line, (starts[page + 1] ?? paras.length) - 1);
      const col = Math.floor((x - FAKE_MODEL.originX) / FAKE_MODEL.charWidth);
      const pos = at0(para, Math.max(0, Math.min(col, cpLen(paras[para]))));
      m.zonePage = null;
      return { pos, rect: this.rectOf(pos, m) };
    });
  }

  async docCaret(docId: DocId, pos: TextPos, after?: number): Promise<CaretAt | null> {
    return this.request('doc_caret', { docId, pos, ...(after === undefined ? {} : { after }) }, docId, (_e, m) => {
      const which = this.marginOf(m, pos);
      if (which) this.checkPos(innerPos(pos), this.marginParas(m, which));
      const key = this.zoneKey(m, pos);
      if (which) {
        const at = this.anyRect(m, pos);
        return at && { ...at, ...key };
      }
      if (pos.cell.length > 0) {
        // 표 칸 안 자리(표 시험): 칸이 있으면 그 칸 안 자리 네모다.
        const r = this.cellCaretRect(m, pos);
        if (!r) throw fail('BAD_POSITION');
        return r;
      }
      this.checkPos(pos, this.effective(m));
      const at = this.rectOf(pos, m);
      const end = after !== undefined && this.notesAt(m, pos).includes(after) && notesIn(m.margins)[after - NOTE_CONTROL].end;
      return at && end ? { ...at, endnote: true } : at;
    });
  }

  async docSelect(docId: DocId, anchor: TextPos, focus: TextPos): Promise<Selection> {
    return this.request('doc_select', { docId, anchor, focus }, docId, (_e, m) => {
      const which = this.marginOf(m, anchor);
      const to = this.marginOf(m, focus);
      // 본문에서 각주나 글상자까지 고르면 그것이 달린 자리에서 멈춘다.
      if (which === null && (isNote(to) || to === 'box')) focus = markPos(m.margins![to]!.mark!);
      else if (which !== to) throw fail('BAD_POSITION');
      if (which === null && (isNote(to) || to === 'box') && focus.cell.length > 0) {
        if (!samePath(anchor.cell, focus.cell)) throw fail('BAD_POSITION');
        return { anchor, focus, rects: [] };
      }
      // 본문 표의 한 칸 안: 가짜의 칸 글은 한 줄이라 네모는 두지 않는다.
      const cell = which === null && anchor.para === focus.para && samePath(anchor.cell, focus.cell) ? this.cellAt(m.tables, anchor.para, anchor.cell) : null;
      if (cell) return { anchor, focus: { ...focus, offset: Math.max(0, Math.min(focus.offset, cpLen(cell.text))) }, rects: [] };
      const key = this.zoneKey(m, anchor);
      const own = (p: TextPos) => (which ? this.outer(m, which, p) : p);
      if (which) [anchor, focus] = [afterNumber(which, innerPos(anchor)), afterNumber(which, innerPos(focus))];
      const paras = which ? this.marginParas(m, which) : this.effective(m);
      this.checkPos(anchor, paras);
      // focus는 본문 안으로 자른다(컨테이너가 본문 하나뿐이다).
      const para = Math.max(0, Math.min(Number.isInteger(focus.para) ? focus.para : 0, paras.length - 1));
      const off = Math.max(0, Math.min(Number.isInteger(focus.offset) ? focus.offset : 0, cpLen(paras[para])));
      const f = at0(para, off);
      const a = at0(anchor.para, anchor.offset);
      const [s, t] = a.para < f.para || (a.para === f.para && a.offset <= f.offset) ? [a, f] : [f, a];
      const rects: SelRect[] = [];
      for (let p = s.para; p <= t.para; p++) {
        const from = p === s.para ? s.offset : 0;
        const to = p === t.para ? t.offset : cpLen(paras[p]);
        if (to <= from) continue;
        const r = this.anyRect(m, own(at0(p, from)));
        if (r) rects.push({ page: r.page, x: r.x, y: r.y, width: (to - from) * FAKE_MODEL.charWidth, height: r.height });
      }
      return { anchor: own(a), focus: own(f), rects, ...key };
    });
  }

  async docMove(docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null, after?: number, extend?: boolean): Promise<Moved> {
    return this.request('doc_move', { docId, pos, motion, preferredX, ...(after === undefined ? {} : { after }), ...(extend === undefined ? {} : { extend }) }, docId, (_e, m) => {
      const which = this.marginOf(m, pos);
      const key = this.zoneKey(m, pos);
      const own = (p: TextPos) => (which ? this.outer(m, which, p) : p);
      const here = this.notesAt(m, pos);
      const word = motion === 'wordLeft' || motion === 'wordRight';
      const [toLeft, toRight] = [motion === 'left' || motion === 'wordLeft', motion === 'right' || motion === 'wordRight'];
      if (toRight && here.some((k) => k > (after ?? -1))) return { pos, rect: this.anyRect(m, pos), preferredX: null, after: here.find((k) => k > (after ?? -1)) };
      if (toLeft && after !== undefined && here.includes(after)) {
        const left = here.filter((k) => k < after).at(-1);
        return { pos, rect: this.anyRect(m, pos), preferredX: null, ...(left === undefined ? {} : { after: left }) };
      }
      if (which) pos = afterNumber(which, innerPos(pos));
      const paras = which ? this.marginParas(m, which) : this.effective(m);
      this.checkPos(pos, paras);
      const last = paras.length - 1;
      let np = at0(pos.para, pos.offset);
      let px: number | null = null;
      const objects = which ? [] : [...notesIn(m.margins).map((n) => n.mark), ...m.pics].filter((o) => o.para === pos.para).map((o) => o.offset);
      const edge = word ? wordEdge(paras[pos.para], pos.offset, toRight, objects) : null;
      switch (motion) {
        case 'left':
        case 'wordLeft':
          if (edge !== null) np = at0(pos.para, edge);
          else if (pos.offset > 0) np = at0(pos.para, pos.offset - 1);
          else if (pos.para > 0) np = at0(pos.para - 1, cpLen(paras[pos.para - 1]));
          break;
        case 'right':
        case 'wordRight':
          if (edge !== null) np = at0(pos.para, edge);
          else if (pos.offset < cpLen(paras[pos.para])) np = at0(pos.para, pos.offset + 1);
          else if (pos.para < last) np = at0(pos.para + 1, 0);
          break;
        case 'up':
        case 'down': {
          px = preferredX ?? this.anyRect(m, own(pos))?.x ?? 0;
          const para = pos.para + (motion === 'up' ? -1 : 1);
          if (para >= 0 && para <= last) {
            const col = Math.round((px - FAKE_MODEL.originX) / FAKE_MODEL.charWidth);
            np = at0(para, Math.max(0, Math.min(col, cpLen(paras[para]))));
          }
          break;
        }
        case 'lineStart':
          np = at0(pos.para, 0);
          break;
        case 'lineEnd':
          np = at0(pos.para, cpLen(paras[pos.para]));
          break;
        case 'docStart':
          np = at0(0, 0);
          break;
        case 'docEnd':
          np = at0(last, cpLen(paras[last]));
          break;
      }
      np = afterNumber(which, np);
      const behind = which || !['left', 'wordLeft', 'lineEnd', 'docEnd'].includes(motion) ? undefined : this.notesAt(m, np).at(-1);
      return { pos: own(np), rect: this.anyRect(m, own(np)), preferredX: px, ...key, ...(behind === undefined ? {} : { after: behind }) };
    });
  }

  async docText(docId: DocId, from: TextPos, to: TextPos): Promise<string> {
    return this.request('doc_text', { docId, from, to }, docId, (_e, m) => this.textIn(m, from, to));
  }

  private textIn(m: EditModel, from: TextPos, to: TextPos): string {
    const which = this.marginOf(m, from);
    if (which && which === this.marginOf(m, to)) [from, to] = [innerPos(from), innerPos(to)];
    const paras = which ? this.marginParas(m, which) : this.effective(m);
    const cell = which ? null : this.cellAt(m.tables, from.para, from.cell);
    if (cell) return cellSlice(cell.text, from, to) ?? this.badPos();
    this.checkPos(from, paras);
    // 핵심부처럼 뒤 구역의 자리는 이 구역의 끝으로 자른다.
    if (to.section > from.section) to = at0(paras.length - 1, cpLen(paras[paras.length - 1]));
    this.checkPos(to, paras);
    const [s, t] = from.para < to.para || (from.para === to.para && from.offset <= to.offset) ? [from, to] : [to, from];
    const out: string[] = [];
    for (let p = s.para; p <= t.para; p++) {
      const ch = cp(paras[p]);
      out.push(ch.slice(p === s.para ? s.offset : 0, p === t.para ? t.offset : ch.length).join(''));
    }
    return out.join('\n');
  }

  /** 접기: 소문자가 글자 하나면 그것, 아니면 그대로(길이가 변하지 않는다). */
  private fold(c: string): string {
    const l = c.toLowerCase();
    return cp(l).length === 1 ? l : c;
  }

  /** 문단의 글자 묶음 경계(스칼라 번호). */
  private boundaries(chars: string[]): Set<number> {
    const set = new Set<number>([0]);
    let n = 0;
    for (const seg of new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(chars.join(''))) {
      n += cpLen(seg.segment);
      set.add(n);
    }
    return set;
  }

  private checkRange(r: FindRange, paras: string[]): boolean {
    const { start: s, end: t } = r;
    return (
      s.section === 0 && t.section === 0 && s.cell.length === 0 && t.cell.length === 0 &&
      Number.isInteger(s.para) && s.para === t.para && s.para >= 0 && s.para < paras.length &&
      Number.isInteger(s.offset) && Number.isInteger(t.offset) &&
      s.offset >= 0 && s.offset < t.offset && t.offset <= cpLen(paras[s.para])
    );
  }

  async docFind(docId: DocId, query: string, options?: FindOptions, skip = 0): Promise<FindResult> {
    this.record('doc_find', { docId, query, ...(options ? { options } : {}), ...(skip > 0 ? { skip } : {}) });
    this.findCounts.set(docId, (this.findCounts.get(docId) ?? 0) + 1);
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (cpLen(query) > FIND_QUERY_MAX_CHARS) throw fail('BAD_ARGS');
    const m = e.model;
    if (!m) return { docId, revision: 0, total: 0, truncated: false, matches: [] };
    // apply처럼 조합 칸을 먼저 비운다(위치를 임시 글 없는 문서 기준으로 맞춘다).
    if (this.clearCompose(m)) m.revision++;
    const result: FindResult = { docId, revision: m.revision, total: 0, truncated: false, matches: [] };
    const { ignoreSpace = false, matchCase = false, wholeWord = false } = options ?? {};
    const key = (c: string) => (/[\u00a0\u2007]/.test(c) ? ' ' : matchCase ? c : this.fold(c));
    const counts = (c: string) => !(ignoreSpace && c === ' ');
    const q = cp(query).map(key).filter(counts);
    if (q.length === 0 || /[\r\n]/.test(query)) return result;
    const latin = (c: string | undefined) => c !== undefined && /[0-9A-Za-z\u00c0-\u024f]/.test(c);
    const search = (text: string, from: number, make: (a: number, b: number) => Omit<FindMatch, 'text'>) => {
      const chars = cp(text);
      const hay = chars.map((c, at) => ({ c: key(c), at })).filter((h) => h.at >= from && counts(h.c));
      const bounds = this.boundaries(chars);
      for (let i = 0; i + q.length <= hay.length; i++) {
        if (!q.every((c, k) => hay[i + k].c === c)) continue;
        const [a, b] = [hay[i].at, hay[i + q.length - 1].at + 1];
        if (!bounds.has(a) || !bounds.has(b)) continue;
        if (wholeWord && ((latin(chars[a]) && latin(chars[a - 1])) || (latin(chars[b - 1]) && latin(chars[b])))) continue;
        result.total++;
        if (result.total > skip && result.matches.length < FIND_MAX_MATCHES) result.matches.push({ ...make(a, b), text: chars.slice(a, b).join('') });
        i += q.length - 1;
      }
    };
    const locks = this.locked.get(docId);
    const pageOf = (para: number) => Math.floor(para / FAKE_MODEL.parasPerPage);
    const slots = Object.keys(m.margins ?? {}) as Slot[];
    m.paragraphs.forEach((text, para) => {
      const shut = m.viewOnly !== undefined || (locks?.has(para) ?? false);
      search(text, 0, (a, b) => ({ start: at0(para, a), end: at0(para, b), page: pageOf(para), lastPage: pageOf(para), locked: shut }));
      // 그 문단에 달린 머리말·꼬리말, 글상자, 각주.
      const here = slots.map((slot) => ({ slot, first: this.outer(m, slot, at0(0, 0)) })).filter((x) => x.first.para === para);
      here.sort((x, y) => x.first.cell[0].control - y.first.cell[0].control || x.first.cell.length - y.first.cell.length);
      for (const { slot } of here) {
        const z = m.margins![slot]!;
        const zone = this.zoneName(m, slot);
        const shown = isMarginZone(zone) ? this.shownOn(m, z) : [pageOf(para)];
        const [page, lastPage] = shown.length > 0 ? [shown[0], shown[shown.length - 1]] : [null, null];
        z.paras.forEach((own, i) =>
          search(own, afterNumber(slot, at0(i, 0)).offset, (a, b) => ({
            start: this.outer(m, slot, at0(i, a)), end: this.outer(m, slot, at0(i, b)), page, lastPage, zone,
            locked: shut || !!z.locked || !!z.later || !!z.inTable, ...(shown.length > 0 ? {} : { hidden: true as const }),
          })),
        );
      }
    });
    result.truncated = result.total > skip + FIND_MAX_MATCHES;
    return result;
  }

  /** 머리말·꼬리말이 그려지는 쪽들. */
  private shownOn(m: EditModel, z: FakeMargin): number[] {
    return pageStarts(m.shapes).map((_, i) => i).filter((i) => this.marginOn(z, i) && !z.hiddenOn?.includes(i));
  }

  async docFindRects(docId: DocId, ranges: FindRange[], pages?: [number, number]): Promise<FindRects> {
    this.record('doc_find_rects', { docId, ranges, ...(pages ? { pages } : {}) });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (ranges.length > FIND_RECTS_MAX) throw fail('BAD_ARGS');
    const m = e.model;
    if (!m) return { docId, revision: 0, rects: ranges.map(() => []) };
    const rects = ranges.map((r): SelRect[] => {
      const which = this.marginOf(m, r.start);
      const cell = !which && r.start.cell.length > 0;
      if (!cell && (which ? this.marginOf(m, r.end) !== which : !this.checkRange(r, m.paragraphs))) return [];
      const a = which ? this.anyRect(m, r.start) : cell ? this.cellCaretRect(m, r.start) : this.rectOf(r.start);
      if (!a) return [];
      const box = { page: a.page, x: a.x, y: a.y, width: (r.end.offset - r.start.offset) * FAKE_MODEL.charWidth, height: a.height };
      const on = which && pages && isMarginZone(zoneOf(which)) ? this.shownOn(m, m.margins![which]!).filter((p) => p >= pages[0] && p <= pages[1]) : [];
      return on.length > 0 ? on.map((page) => ({ ...box, page })) : [box];
    });
    return { docId, revision: m.revision, rects };
  }

  // ---- K1 공문 표기 검사: 규칙은 핵심부에 있다. 여기서는 꼴만 맞춘다 ----
  /** 가짜 규칙 셋: 붙여 쓴 날짜(확실함), `첨부`(확실하지 않음), `??`(알리기만). 본문만 본다. */
  async docCheck(docId: DocId): Promise<CheckResult> {
    this.record('doc_check', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const m = e.model;
    if (!m) return { docId, revision: 0, total: 0, findings: [] };
    if (this.clearCompose(m)) m.revision++;
    const page = (para: number) => Math.floor(para / FAKE_MODEL.parasPerPage);
    const findings = m.paragraphs.flatMap((text, para) =>
      [...text.matchAll(/(\d{4})\.(\d{1,2})\.(\d{1,2})|첨부|\?\?/g)].map((x): CheckFinding => {
        const from = cp(text.slice(0, x.index)).length;
        const date = x[1] !== undefined;
        return {
          id: 0,
          rule: date ? 'date' : x[0] === '첨부' ? 'attach' : 'item',
          start: at0(para, from),
          end: at0(para, from + cp(x[0]).length),
          text: x[0],
          message: '가짜 까닭입니다.',
          fix: date ? `${x[1]}. ${x[2]}. ${x[3]}.` : x[0] === '첨부' ? '붙임' : null,
          sure: date,
          page: page(para),
          lastPage: page(para),
          locked: m.viewOnly !== undefined || this.isLocked(docId, para),
        };
      }),
    );
    return { docId, revision: m.revision, total: findings.length, findings: findings.map((f, id) => ({ ...f, id })) };
  }

  // ---- 메모와 링크 ----
  private memosOf = new Map<DocId, Memo[]>();
  private linksOf = new Map<DocId, { page: number; from: number; to: number; link: LinkAt }[]>();

  /** 문서에 메모를 달아 둔다(핵심부는 받은 파일에서 읽는다). */
  setMemos(docId: DocId, memos: Memo[]): void {
    this.memosOf.set(docId, memos);
  }

  private anchorsOf = new Map<DocId, FakeAnchors>();
  private anchors(docId: DocId): FakeAnchors {
    return this.anchorsOf.get(docId) ?? { links: [], marks: [] };
  }

  /** 문서에 책갈피와 글에 걸린 링크를 둔다(핵심부는 받은 파일에서 읽는다). */
  setAnchors(docId: DocId, to: Partial<FakeAnchors>): void {
    this.anchorsOf.set(docId, { ...this.anchors(docId), ...to });
  }

  async docBookmarks(docId: DocId): Promise<DocBookmarks> {
    this.record('doc_bookmarks', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const { marks } = this.anchors(docId);
    return { docId, revision: e.model?.revision ?? 0, total: marks.length, bookmarks: marks };
  }

  /** 쪽 `page`의 가로 `from`~`to`(쪽 px)를 링크로 둔다. */
  setLink(docId: DocId, page: number, from: number, to: number, link: LinkAt): void {
    this.linksOf.set(docId, [...(this.linksOf.get(docId) ?? []), { page, from, to, link }]);
  }

  async docMemos(docId: DocId): Promise<DocMemos> {
    this.record('doc_memos', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const memos = this.memosOf.get(docId) ?? [];
    return { docId, revision: e.model?.revision ?? 0, total: memos.length, memos };
  }

  /** 원문은 문단을 빈 줄로 이은 글이다(핵심부는 저장과 같은 길로 쓴다). `changed`는 `setSource`로 정한 문단이다. */
  private changedOf = new Map<DocId, number[]>();
  setSource(docId: DocId, changed: number[]): void {
    this.changedOf.set(docId, changed);
  }

  async docSource(docId: DocId): Promise<DocSource> {
    this.record('doc_source', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (this.summary(e, true).format !== 'md') throw fail('BAD_ARGS');
    const m = this.model(docId);
    const changed = this.changedOf.get(docId) ?? [];
    const lines = this.effective(m).flatMap((text, para) => [...(para > 0 ? [{ text: '', changed: false }] : []), { text, para, changed: changed.includes(para) }]);
    return { docId, revision: m.revision, lines, more: 0 };
  }

  private duesOf = new Map<DocId, { dues: DocDue[]; outside: number; total: number }>();

  /** 문서의 기한을 둔다(핵심부는 규칙으로 찾는다). */
  setDues(docId: DocId, dues: DocDue[], outside = 0, total = dues.length): void {
    this.duesOf.set(docId, { dues, outside, total });
  }

  async docDues(docId: DocId): Promise<DocDues> {
    this.record('doc_dues', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const { dues, outside, total } = this.duesOf.get(docId) ?? { dues: [], outside: 0, total: 0 };
    return { docId, revision: e.model?.revision ?? 0, total, sureTotal: dues.filter((d) => d.sure).length, dues, outside };
  }

  /**
   * 채울 곳: `at`에서 시작하고 그 문단의 끝에서 `after`글자 앞까지다. 문서 차례로 둔다. 문단이 늘거나 줄면 다시 둔다. 지금 든 값은 받을 때의
   * 것이고, `fresh`면 이번에 채운 것이다.
   */
  setSlots(docId: DocId, slots: { at: TextPos; after?: number; guide: string; fresh?: boolean }[]): void {
    const m = this.model(docId);
    this.slotsOf.set(docId, slots.map(({ fresh, ...s }) => {
      const slot = { after: 0, ...s };
      return { ...slot, given: !fresh && this.slotEnd(m, slot) > s.at.offset };
    }));
  }
  /** `given`은 값이 든 채 받은 것. */
  private slotsOf = new Map<DocId, { at: TextPos; after: number; guide: string; given: boolean }[]>();
  private slotEnd(m: EditModel, s: { at: TextPos; after: number }): number {
    return cpLen(this.cellAt(m.tables, s.at.para, s.at.cell)?.text ?? this.effective(m)[s.at.para]) - s.after;
  }

  async docSlot(docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean, enter: boolean, start?: TextPos): Promise<SlotAt | null> {
    return this.request('doc_slot', { docId, from, dir, empty, enter, ...(start && { start }) }, docId, (_e, m) => {
      const order = (p: TextPos) => [p.para, ...(p.cell.length > 0 ? [0, p.cell[0].control, p.cell[0].cell, p.offset] : [p.offset])];
      const less = (a: TextPos, b: TextPos) => {
        const [x, y] = [order(a), order(b)];
        const i = y.findIndex((v, k) => v !== x[k]);
        return i >= 0 && (x[i] === undefined || x[i] < y[i]);
      };
      const same = (a: TextPos, b: TextPos) => !less(a, b) && !less(b, a);
      const read = (this.slotsOf.get(docId) ?? []).map((s) => {
        const end = { ...s.at, offset: this.slotEnd(m, s) };
        const filled = end.offset > s.at.offset;
        return { start: s.at, end, guide: s.guide, filled, given: s.given && filled };
      });
      // 비었거나 이번에 채운 틀에 맞붙은 뒤의 빈 틀에는 칠 수 없다(글이 앞 틀에 든다). 그리로는 옮기지 않는다.
      const all = read.map((s, i) => ({ ...s, ready: !s.filled && !(i > 0 && !read[i - 1].given && same(read[i - 1].end, s.start)) }));
      // 물은 자리가 든 틀: 통째로 고른 값의 틀, 그 자리까지 이번에 채운 틀, 빈 틀, 그 밖의 앞의 틀.
      const near = all.filter((s) => from && same({ ...s.start, offset: 0 }, { ...from, offset: 0 }) && s.start.offset <= from.offset && from.offset <= s.end.offset);
      const picked = start && near.find((s) => s.filled && same(s.start, start) && s.end.offset === from?.offset);
      const here = picked ?? near.find((s) => s.filled && !s.given && s.end.offset === from?.offset) ?? near.find((s) => !s.filled) ?? near[0];
      const list = dir === 1 ? all : [...all].reverse();
      const fits = list.filter((s) => s.ready || (!empty && s.filled));
      let to = fits[0];
      let moved = true;
      let wrapped = false;
      if (empty && !to) {
        to = list.filter((s) => !s.filled)[0];
        moved = false;
      } else if (from && empty) {
        const at = picked?.start ?? from;
        const next = fits.find((s) => (dir === 1 ? less(at, s.start) : less(s.start, at)));
        to = next ?? fits[0];
        wrapped = !next;
        moved = !!next || to !== here;
      } else if (from) {
        if (!here) return null;
        const now = list.indexOf(here);
        const next = list.slice(now + 1).find((s) => s.ready || s.filled);
        moved = !!next;
        to = next ?? list[now];
      }
      const count = (keep: (s: (typeof all)[number]) => boolean) => all.filter(keep).length;
      if (!to) return null;
      const step = from?.cell[0];
      const table = step && this.tablesOn(m.tables, from.para)[step.control];
      const inside = to.start.para === from?.para && to.start.cell[0]?.control === step?.control;
      const skips = !!table && table.cells.length > 1 && (wrapped || (!inside && step.cell !== table.cells.length - 1));
      const { given: _, ...found } = to;
      // 번호와 틀이 맞붙어 있으면 번호가 앞이다.
      const after = this.notesAt(m, to.start).at(-1);
      return { ...found, ...(after === undefined ? {} : { after }), moved, index: all.indexOf(to) + 1, total: all.length, left: count((s) => !s.filled), ready: count((s) => s.ready), skips };
    });
  }

  async docLinkAt(docId: DocId, page: number, x: number, y: number): Promise<LinkAt | null> {
    this.record('doc_link_at', { docId, page, x, y });
    if (this.latencyMs > 0) await this.sleep();
    if (this.status(this.find(docId)).state !== 'ready') throw fail('NOT_READY');
    return this.linksOf.get(docId)?.find((l) => l.page === page && x >= l.from && x <= l.to)?.link ?? null;
  }

  // ---- M3g 지난 모습 ----
  async historyList(docId: DocId): Promise<HistoryList> {
    this.record('history_list', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const vs = this.versionsOf(e);
    const disk = e.model?.hist?.disk ?? [];
    let current = -1;
    for (let i = vs.length - 1; i >= 0 && current < 0; i--) if (sameParas(vs[i].paras, disk)) current = i;
    const entries: HistoryEntry[] = vs
      .map((v, i): HistoryEntry => ({
        version: v.version,
        atMs: v.atMs,
        size: new TextEncoder().encode(v.paras.join('\n')).length,
        sources: [...v.sources],
        original: v.version === 0,
        readable: v.readable,
        current: i === current,
      }))
      .reverse();
    return { docId, entries };
  }

  async historyPageSvg(docId: DocId, version: number, page: number): Promise<HistorySvg> {
    this.record('history_page_svg', { docId, version, page });
    if (this.latencyMs > 0) await this.sleep();
    if (this.thumbMs > 0) await new Promise((r) => setTimeout(r, this.thumbMs));
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const v = this.pickVersion(e, version);
    const pageCount = this.histPageCount(v.paras);
    if (!Number.isInteger(page) || page < 0 || page >= pageCount) throw fail('PAGE_OUT_OF_RANGE');
    return { docId, version, page, pageCount, svg: this.histSvg(v.paras, page) };
  }

  private countAnswer: { same: boolean; count: number | null } = { same: false, count: null };
  /** `historyCount`의 답을 정한다(시험 손잡이). 기본은 셀 것이 없음. */
  setHistoryCount(answer: { same: boolean; count: number | null }): void {
    this.countAnswer = answer;
  }

  async historyCount(docId: DocId): Promise<HistoryCount> {
    this.record('history_count', { docId });
    const e = this.find(docId);
    return { docId, revision: e.model?.revision ?? 0, ...this.countAnswer };
  }

  async historyDiff(docId: DocId, version: number): Promise<HistoryDiff> {
    this.record('history_diff', { docId, version });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const v = this.pickVersion(e, version);
    const m = e.model;
    if (!m) throw fail('BAD_ARGS');
    const base = { docId, version, revision: m.revision };
    const items = diffParas(v.paras, m.paragraphs);
    const per = FAKE_MODEL.parasPerPage;
    // 이웃한 같은 종류(같은 쪽)는 한 띠로 합친다. 수는 문단 수로 센다.
    const bands: { kind: DiffKind; para: number; n: number }[] = [];
    for (const it of items ?? []) {
      const prev = bands[bands.length - 1];
      if (prev && it.kind !== 'removed' && prev.kind === it.kind && prev.para + prev.n === it.para && Math.floor(prev.para / per) === Math.floor(it.para / per)) {
        prev.n += it.n;
      } else bands.push({ ...it });
    }
    if (!items || bands.length > DIFF_MAX_MARKS) {
      return { ...base, tooMany: true, added: 0, changed: 0, removed: 0, marks: [] };
    }
    const count = (k: DiffKind) => (items.filter((x) => x.kind === k).reduce((s, x) => s + x.n, 0));
    const marks: DiffMark[] = bands.map((b) => ({
      kind: b.kind,
      at: at0(b.para, 0),
      page: Math.floor(b.para / per),
      y: DIFF_ORIGIN_Y + DIFF_ROW * (b.para % per),
      height: b.kind === 'removed' ? 0 : DIFF_ROW * b.n,
    }));
    return { ...base, tooMany: false, added: count('added'), changed: count('changed'), removed: count('removed'), marks };
  }

  async historyClose(docId: DocId): Promise<void> {
    this.record('history_close', { docId });
  }

  async historyRestore(docId: DocId, version: number): Promise<HistoryRestored> {
    this.record('history_restore', { docId, version });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const target = this.pickVersion(e, version);
    const m = e.model;
    if (!m) throw fail('BAD_ARGS');
    if (m.viewOnly) throw fail('NOT_EDITABLE');
    this.refuseBlockedRestore(m);
    // 고친 것이 아직 저장 전이면 먼저 저장한다. 돌아가기 직전 모습은 그 저장본(또는 마지막 모습)이다.
    if (m.save.state === 'pending' || m.save.state === 'saving') {
      m.save = { state: 'saved' };
      this.recordSave(e, m);
    }
    const vs = this.versionsOf(e);
    const before = vs[vs.length - 1].version;
    this.reopenWith(m, target.paras);
    this.appendVersion(m, target.paras, ['restore']);
    return { summary: this.summary(e, false), before, targetAtMs: target.atMs };
  }

  /** 돌아가기·받은 원본 되돌리기의 공통 거절: 저장할 수 없는 상태(위치 필요·문제, 바깥에서 바뀜 포함)면 RESTORE_BLOCKED. */
  private refuseBlockedRestore(m: { save: { state: string } }): void {
    if (m.save.state === 'needsLocation' || m.save.state === 'problem') throw fail('RESTORE_BLOCKED');
  }

  async docRevertOriginal(docId: DocId): Promise<DocSummary> {
    const probe = this.entries.find((x) => x.docId === docId);
    if (!probe?.model) this.refuse('doc_revert_original', { docId });
    this.record('doc_revert_original', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    const m = e.model;
    if (!m) throw fail('NOT_EDITABLE');
    if (!m.originalKept) throw fail('NO_ORIGINAL');
    // 받은 원본으로 되돌리기도 지난 모습으로 돌아가기(0번)와 같은 거절 규칙을 탄다.
    this.refuseBlockedRestore(m);
    // 고친 것이 아직 저장 전이면 먼저 저장한다(그 저장본도 지난 모습이다).
    if (m.save.state === 'pending' || m.save.state === 'saving') {
      m.save = { state: 'saved' };
      this.recordSave(e, m);
    }
    // 같은 문서 번호로 원본을 다시 연다: 수정 번호는 0부터, 되돌리기 기록은 비운다.
    m.paragraphs = [...m.initial];
    m.shapes = cloneShapes(m.initialShapes);
    m.page = A4;
    m.fonts = new Set([BASE_FONT]);
    m.pics = [];
    m.front = [];
    m.compose = null;
    m.undo = [];
    m.redo = [];
    m.revision = 0;
    m.save = { state: 'saved' };
    if (this.keepsHistory(e)) {
      this.histOf(m).disk = [...m.initial];
      this.appendVersion(m, m.initial, ['revert']);
    }
    return this.summary(e, false);
  }

  async docFlush(docId: DocId): Promise<DocSummary> {
    this.record('doc_flush', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const reject = this.flushRejects.get(docId);
    if (reject) {
      this.flushRejects.delete(docId);
      throw new BackendError({ code: reject, message: MESSAGES[reject as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${reject}).` });
    }
    const e = this.find(docId);
    const m = e.model;
    if (m && this.status(e).state === 'ready' && m.compose === null) {
      const wasPending = m.save.state === 'pending' || m.save.state === 'saving';
      const out = this.flushOutcomes.get(docId);
      if (out) m.save = out;
      else if (m.save.state === 'pending' || m.save.state === 'saving') m.save = { state: 'saved' };
      // 저장이 성공했다(고친 것이 있었다): 받은 원본을 보관하고 이 저장본을 지난 모습으로 남긴다.
      if (wasPending && (m.save.state as SaveState['state']) === 'saved') this.recordSave(e, m);
    }
    return this.summary(e, false);
  }

  // ---- M3c 그림 넣기 ----
  async picPut(docId: DocId, bytes: Uint8Array): Promise<PicInfo> {
    return this.request('pic_put', { docId, bytes: bytes.length }, docId, (_e, m) => {
      if (bytes.length > PICTURE_MAX_BYTES) throw fail('PICTURE_TOO_LARGE');
      const sn = sniffPicture(bytes);
      if (!sn || sn.w === 0 || sn.h === 0 || sn.w > PICTURE_MAX_SIDE_PX || sn.h > PICTURE_MAX_SIDE_PX) throw fail('PICTURE_FORMAT');
      const name = sha256Hex(bytes);
      const store = this.pictureStore.get(docId) ?? new Map<string, PicInfo>();
      this.pictureStore.set(docId, store);
      const info = store.get(name) ?? { name, format: sn.format, widthPx: sn.w, heightPx: sn.h, bytes: bytes.length };
      // 핵심부와 같다: 같은 바이트는 가장 최근으로 옮기고, 되돌리기 기록이 가리키는 이름 밖에는 최근 8개만 둔다.
      store.delete(name);
      store.set(name, info);
      const used = new Set([m.pics, ...[...m.undo, ...m.redo].flatMap((x) => [x.picsBefore, x.picsAfter])].flatMap((l) => l.map((p) => p.name)));
      for (const old of [...store.keys()].filter((n) => !used.has(n)).slice(0, -PICTURE_STORE_SPARE)) store.delete(old);
      return { ...info };
    });
  }

  async docPictures(docId: DocId, pages: number[]): Promise<PagePictures> {
    return this.request('doc_pictures', { docId, pages }, docId, (_e, m) => {
      if (pages.length > PICTURES_PAGES_MAX) throw fail('BAD_ARGS');
      const locks = this.locked.get(docId);
      const items = m.pics.map((p, i): PicItem => {
        const r = this.picRect(m.pics, i);
        return {
          at: this.refOf(m.pics, i),
          anchor: at0(p.para, p.offset),
          page: r.page, x: r.x, y: r.y, width: r.width, height: r.height,
          placement: p.placement,
          z: p.placement === 'inline' ? 0 : p.placement === 'wrap' ? 1 : 2,
          natural: [p.info.widthPx, p.info.heightPx],
          locked: m.viewOnly !== undefined || (locks?.has(p.para) ?? false),
          over: boxesOver(m, r.page),
          shape: p.shape ?? UNSHAPED,
          ...(p.caption && { caption: p.caption }),
        };
      });
      const box = m.margins?.box;
      if (box) {
        const page = boxPage(m);
        const [x, y, width, height] = boxesOver(m, page)[0];
        const placement = box.placement ?? 'front';
        items.push({
          at: boxRef(box.mark!), anchor: markPos(box.mark!), page, x, y, width, height, placement,
          z: 3, natural: null, locked: m.viewOnly !== undefined || (box.locked ?? false), over: [], box: true, look: box.look ?? BOX_LOOK,
        });
      }
      return {
        docId,
        revision: m.revision,
        pages: pages.map((page) => ({ page, pictures: items.filter((it) => it.page === page) })),
      };
    });
  }

  // ---- N4 용지 ----
  async docPageSetup(docId: DocId, page: number): Promise<PageSetup> {
    this.record('doc_page_setup', { docId, page });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (page >= this.pagesOf(e).length) throw fail('PAGE_OUT_OF_RANGE');
    const m = e.model;
    const now = m?.page ?? A4;
    const cfg = this.pageCfgs.get(docId)?.(now) ?? {};
    const mirrored = cfg.mirrored ?? false;
    const g = now.margins;
    const [w, h] = now.landscape ? [now.height, now.width] : [now.width, now.height];
    const x = mirrored ? g.right : g.left + g.gutter;
    const y = g.header + g.top;
    const px = (v: number) => v / HU_PER_PX;
    return {
      docId, revision: m?.revision ?? 0, section: cfg.section ?? 0, sections: cfg.sections ?? 1, ...now, margins: { ...g },
      body: { x: px(x), y: px(y), width: px(w - g.left - g.right - g.gutter), height: px(h - y - g.bottom - g.footer) },
      mirrored, wide: cfg.wide ?? 0, locked: !m || m.viewOnly !== undefined || (cfg.locked ?? false),
    };
  }

  // ---- N5 머리말·꼬리말 ----
  /** 네모는 여백 띠 전체다. 머리말·꼬리말은 `setMargin`으로 둔 것만 있다. */
  async docZone(docId: DocId, page: number, which: MarginKind, at?: { x: number; y: number }): Promise<ZoneInfo> {
    this.record('doc_zone', { docId, page, which, ...at });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const box = this.pagesOf(e)[page];
    if (!box) throw fail('PAGE_OUT_OF_RANGE');
    const m = e.model;
    const edge = FAKE_MODEL.originY;
    const [y, end] = which === 'header' ? [0, box.headerBottom ?? edge] : [box.footerTop ?? box.height - edge, box.height];
    const out: ZoneInfo = {
      docId, revision: m?.revision ?? 0, page, which, exists: false, caret: null,
      rect: { x: 0, y, width: box.width, height: end - y },
      apply: null, section: 0, inherited: false, hidden: false, locked: !m || m.viewOnly !== undefined, later: false,
    };
    const pair = slotsOf(which).filter((s) => m?.margins?.[s]);
    const slot = m && this.slotOn(m, which, page);
    const z = slot && m?.margins?.[slot];
    const first = m?.zoneRules?.firstFixed ? 'fixed' : pair.some((s) => m?.margins?.[s]?.hiddenOn?.includes(0)) ? 'on' : 'off';
    Object.assign(out, {
      canMake: !z && !out.locked && m?.zoneRules?.canMake !== false, oddEven: pair.some((s) => (m?.margins?.[s]?.apply ?? 'both') !== 'both'), firstHidden: first, canArrange: false,
    });
    if (!m || !z || !slot) return out;
    const hidden = z.hiddenOn?.includes(page) ?? false;
    if (z.inTable) return { ...out, exists: true, hidden, locked: true };
    m.zonePage = page;
    let pos = at0(0, 0);
    let own: Slot = slot;
    if (at && !hidden) {
      const n = Math.floor((at.x - MARGIN_TABLE.x) / MARGIN_TABLE.width);
      if (n >= 0 && m.margins?.[`${which}Cell${n}`]) own = `${which}Cell${n}`;
      const paras = this.marginParas(m, own);
      const para = Math.max(0, Math.min(Math.floor((at.y - y - MARGIN_PAD) / FAKE_MODEL.lineHeight), paras.length - 1));
      const col = Math.floor((at.x - (own === slot ? FAKE_MODEL.originX : MARGIN_TABLE.x + n * MARGIN_TABLE.width)) / FAKE_MODEL.charWidth);
      pos = at0(para, Math.max(0, Math.min(col, cpLen(paras[para]))));
    }
    const caret = outerPos(own, pos);
    const shut = out.locked || (z.locked ?? false) || (z.later ?? false);
    return {
      ...out, exists: true, canArrange: !shut && !z.fixed, caret: { pos: caret, rect: this.anyRect(m, caret), zone: which },
      apply: z.apply ?? 'both', inherited: z.inherited ?? false, hidden, locked: shut, later: z.later ?? false,
    };
  }

  // ---- M3d 글자·문단 모양과 스타일 ----
  // 질의는 보기 전용·편집 모형 없는 문서에도 답한다(값 보기). 그런 문서는 늘 locked다.
  async docFormat(docId: DocId, start: TextPos, end: TextPos): Promise<FormatState> {
    this.record('doc_format', { docId, start, end });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const m = e.model;
    if (!m) {
      return {
        docId, revision: 0, chars: { ...DEFAULT_CHAR }, charsFirst: { ...DEFAULT_CHAR }, paras: { ...DEFAULT_PARA },
        parasFirst: { ...DEFAULT_PARA }, style: 0, locked: true, pageBreak: false, noStyle: true,
      };
    }
    const shut = this.noStyle(e, m, start, end);
    const near = start.para === end.para && samePath(start.cell, end.cell) ? this.linksAt(docId, start, end) : [];
    const memo = { ...this.noMemo(e, m, start, end), ...(near.length === 1 ? { link: near[0].address } : {}) };
    const which = this.marginOf(m, start);
    if (which !== this.marginOf(m, end)) throw fail('BAD_POSITION');
    if (!which && this.cellAt(m.tables, start.para, start.cell)) {
      const locked = !!this.locked.get(docId)?.has(start.para) && !this.openCells.has(start.cell[start.cell.length - 1].cell);
      const at = start;
      const look = this.cellAt(m.tables, at.para, at.cell)?.look;
      return this.docFormat(docId, at0(at.para, 0), at0(at.para, 0)).then(({ noNote: _, noEndnote: _end, noMemo: _memo, link: _link, ...f }) => ({
        ...f, chars: { ...f.chars, ...look }, charsFirst: { ...f.charsFirst, ...look }, locked, ...this.noNotes(e, m, at), ...shut, ...memo,
      }));
    }
    const z = which && m.margins![which]!;
    // 각주를 넣거나 지울 수 있는지는 번호가 달린 문단이 정한다. 머리말·꼬리말에는 넣을 수 없다.
    const noNotes = this.noNotes(e, m, start);
    if (!which && start.cell.length > 0 && this.cellCaretRect(m, start)) {
      // 표 칸(각주 시험): 글과 모양은 들고 있지 않아 처음 값으로 답한다.
      return {
        docId, revision: m.revision, chars: { ...DEFAULT_CHAR }, charsFirst: { ...DEFAULT_CHAR }, paras: { ...DEFAULT_PARA },
        parasFirst: { ...DEFAULT_PARA }, style: 0, locked: false, pageBreak: false, ...noNotes, ...shut, ...memo,
      };
    }
    if (z) [start, end] = [innerPos(start), innerPos(end)];
    const all = z ? (z.shapes ?? z.paras.map((t) => newShape(cpLen(t)))) : m.shapes;
    this.checkPos(start, z ? z.paras : m.paragraphs);
    this.checkPos(end, z ? z.paras : m.paragraphs);
    if (start.para > end.para || (start.para === end.para && start.offset > end.offset)) throw fail('BAD_POSITION');
    const locks = z ? undefined : this.locked.get(docId);
    // 잠긴 문단은 명령이 건너뛰므로 열린 문단이 하나라도 있으면 세지 않는다.
    const span = Array.from({ length: end.para - start.para + 1 }, (_, i) => start.para + i);
    const open = span.some((p) => !locks?.has(p)) ? span.filter((p) => !locks?.has(p)) : span;
    const vals: FakeChar[] = [];
    const lettered = (p: number) => (p === end.para ? end.offset : all[p].chars.length) > (p === start.para ? start.offset : 0);
    for (const p of open.some(lettered) ? open : span) {
      const sh = all[p];
      const s = p === start.para ? start.offset : 0;
      const t = p === end.para ? end.offset : sh.chars.length;
      for (let i = s; i < t; i++) vals.push(sh.chars[i]);
    }
    if (vals.length === 0) {
      // 빈 범위(커서)는 커서 앞 글자, 오프셋 0이면 그 글자다.
      const sh = all[start.para];
      vals.push(sh.chars[start.offset - 1] ?? sh.chars[start.offset] ?? sh.tail);
    }
    const shapes = all.slice(start.para, end.para + 1);
    const opened = open.map((p) => all[p]);
    const styles = new Set(opened.map((x) => x.style));
    // 커서가 형광펜을 칠한 글의 안에 있으면 그 이어진 칠.
    const line = all[start.para].chars;
    const pen = start.para === end.para && start.offset === end.offset ? line[start.offset]?.shade : undefined;
    let [from, to] = [start.offset, start.offset];
    if (pen !== undefined && pen !== 'none') {
      while (line[from - 1]?.shade === pen) from--;
      while (line[to]?.shade === pen) to++;
    }
    const run = from < start.offset ? { shadeRun: [from, to] as [number, number] } : {};
    const kinds = new Set(shapes.map((x, i) => (locks?.has(start.para + i) ? '' : JSON.stringify(x.block ?? { kind: 'body' }))));
    const format: string | null = this.summary(e, true).format;
    const md = format === 'md';
    const block = (md || format === 'odt') && kinds.size === 1 && !kinds.has('') ? { block: shapes[0].block ?? { kind: 'body' as const } } : {};
    const marks = md ? { strike: vals.every((v) => v.strike), code: vals.every((v) => v.code === true) } : {};
    const plain = vals.map(({ code: _c, ...v }): CharVals => v);
    return {
      docId,
      revision: m.revision,
      chars: mixOf(plain),
      charsFirst: plain[0],
      paras: mixOf(opened.map((x) => x.para)),
      parasFirst: { ...opened[0].para },
      style: styles.size === 1 ? opened[0].style : null,
      locked: m.viewOnly !== undefined || (z ? z.locked === true : shapes.every((_, i) => locks?.has(start.para + i))),
      pageBreak: shapes[0].pageBreak,
      ...block,
      ...marks,
      ...run,
      ...noNotes,
      ...shut,
      ...memo,
    };
  }

  /** 쪽 번호의 지금 값. 가짜 문서는 구역이 하나고 첫 문단이 잠기면 바꿀 수 없다(핵심부는 첫 쪽의 다른 문단도 찾는다). */
  async docPageNumber(docId: DocId, page: number): Promise<PageNumberState> {
    this.record('doc_page_number', { docId, page });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (page >= this.pagesOf(e).length) throw fail('PAGE_OUT_OF_RANGE');
    const m = e.model;
    const n = m?.shapes[0].number;
    return {
      docId, revision: m?.revision ?? 0, section: 0, pos: n?.pos ?? 0, style: n?.style ?? 0, dash: n?.dash ?? false,
      locked: !m || m.viewOnly !== undefined || (this.locked.get(docId)?.has(0) ?? false),
    };
  }

  /** 기억한 모양 하나(`docCopyFormat`). */
  private brush: { char: CharVals; para: ParaVals } | null = null;

  async docCopyFormat(docId: DocId, start: TextPos, end: TextPos): Promise<void> {
    this.record('doc_copy_format', { docId, start, end });
    const s = await this.docFormat(docId, start, end);
    this.brush = { char: s.charsFirst, para: s.parasFirst };
  }

  /** 기억한 글 하나(`docCopyRich`). `shapes`의 글자는 고른 것만이다. */
  private rich: { clip: number; paras: string[]; shapes: FakeParaShape[]; part: boolean } | null = null;
  private clips = 0;

  async docCopyRich(docId: DocId, revision: number, from: TextPos, to: TextPos): Promise<RichCopy | null> {
    return this.request('doc_copy_rich', { docId, revision, from, to }, docId, (e, m) => {
      const clip = ++this.clips;
      this.rich = null;
      if (m.revision !== revision || this.summary(e, true).format === 'md') return null;
      const text = this.textIn(m, from, to);
      if (text === '') return null;
      const which = this.marginOf(m, from);
      const [a, b] = which ? [innerPos(from), innerPos(to)] : [from, to];
      const list = which ? m.margins![which]!.shapes : m.shapes;
      const inTable = !which && from.cell.length > 0;
      const paras = text.split('\n');
      // 표 칸의 글에는 모양이 없다(가짜의 한계).
      const shapes = paras.map((t, i) => {
        const sh = inTable || !list ? newShape(cpLen(t)) : list[a.para + i];
        const s = inTable || i > 0 ? 0 : a.offset;
        return { ...sh, chars: sh.chars.slice(s, s + cpLen(t)) };
      });
      const whole = paras.length > 1 || (!inTable && a.offset === 0 && b.offset === (list?.[a.para].chars.length ?? b.offset));
      this.rich = { clip, paras, shapes, part: !whole };
      const inside = (p: { para: number; offset: number }) => !which && !inTable && (p.para > a.para || (p.para === a.para && p.offset >= a.offset)) && (p.para < b.para || (p.para === b.para && p.offset < b.offset));
      const [tables, pictures, notes] = [m.tables.filter(inside), m.pics.filter(inside), notesIn(m.margins).filter((n) => !n.mark.cell && inside(n.mark))];
      return { clip, text, dropped: { tables: tables.length, pictures: pictures.length, notes: notes.length, fields: 0, others: 0 } };
    });
  }

  /** 모양째 기억한 칸들(`docCopyCells`). */
  private keptCells: FakeCells | null = null;

  async docCopyCells(docId: DocId, revision: number, table: TableRef, range: CellRange): Promise<CellsCopy | null> {
    return this.request('doc_copy_cells', { docId, revision, table, range }, docId, (e, m) => {
      const clip = ++this.clips;
      this.keptCells = null;
      if (m.revision !== revision || this.summary(e, true).format === 'md') return null;
      const { t } = this.tableAt(m.tables, table);
      this.inTable(t, range);
      const hit = JSON.parse(JSON.stringify(cellsIn(t, range))) as FakeCell[];
      const [top, left] = [Math.min(...hit.map((c) => c.row)), Math.min(...hit.map((c) => c.col))];
      const one = hit.length === 1;
      const rows = one ? 1 : Math.max(...hit.map((c) => c.row + c.rowSpan)) - top;
      const cols = one ? 1 : Math.max(...hit.map((c) => c.col + c.colSpan)) - left;
      for (const c of hit) Object.assign(c, { row: c.row - top, col: c.col - left }, one && { rowSpan: 1, colSpan: 1 });
      this.keptCells = { clip, rows, cols, cells: hit };
      return { clip, rows, cols, objects: hit.some((c) => c.inner.length > 0), dropped: { tables: 0, pictures: 0, notes: 0, fields: 0, others: 0 } };
    });
  }

  /** `PasteRich`(묶음의 마지막 명령)를 글 명령으로 푼다. 없으면 null. */
  private unfoldRich(cmds: EditCmd[]): Unfolded | null {
    const c = cmds.at(-1);
    if (c?.kind !== 'PasteRich') return null;
    const rich = this.rich;
    if (rich?.clip !== c.clip) throw fail('BAD_ARGS');
    const text: EditCmd[] = [];
    let cur = c.at;
    rich.paras.forEach((t, i) => {
      if (i > 0) {
        text.push({ kind: 'SplitParagraph', at: cur });
        cur = nextPara(cur);
      }
      text.push({ kind: 'InsertText', at: cur, text: t });
      cur = { ...cur, offset: cur.offset + cpLen(t) };
    });
    const lay = (w: Work, own: (p: TextPos) => TextPos): void => {
      const at = own(c.at);
      if (at.cell.length > 0) return;
      const last = rich.paras.length - 1;
      rich.shapes.forEach((sh, i) => {
        const mine = w.shapes[at.para + i];
        const s = i === 0 ? at.offset : 0;
        const look = (v: FakeChar, was: FakeChar): FakeChar => {
          if (w.fonts.has(v.font)) return v;
          if (!w.leftOut.some((l) => l.kind === 'font' && l.name === v.font)) w.leftOut.push({ kind: 'font', name: v.font });
          return { ...v, font: was.font };
        };
        sh.chars.forEach((v, k) => (mine.chars[s + k] = look(v, mine.chars[s + k])));
        // 붙인 글뿐인 문단만 문단 모양을 입는다.
        const alone = s === 0 && (i < last || mine.chars.length === s + sh.chars.length);
        if (alone && !rich.part) mine.para = { ...sh.para };
      });
    };
    return { cmds: [...cmds.slice(0, -1), ...behindNote(text, c.after)], lay };
  }

  async docCatalog(docId: DocId): Promise<DocCatalog> {
    this.record('doc_catalog', { docId });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    const m = e.model;
    const counts = new Map<string, number>();
    for (const sh of m?.shapes ?? []) {
      for (const c of sh.chars) if (c.color !== DEFAULT_CHAR.color) counts.set(c.color, (counts.get(c.color) ?? 0) + 1);
    }
    const colors = [...counts].sort((x, y) => y[1] - x[1]).slice(0, USED_COLORS_MAX).map(([c]) => c);
    const cfg = m?.cfg ?? DEFAULT_CFG;
    // 글꼴 표 가운데 글에 쓰인 것만(핵심부와 같다).
    const shapes = [...(m?.shapes ?? []), ...Object.values(m?.margins ?? {}).flatMap((z) => z?.shapes ?? [])];
    const used = new Set(shapes.flatMap((sh) => sh.chars.map((c) => c.font)));
    return {
      docId,
      revision: m?.revision ?? 0,
      styles: STYLES.map((x) => ({ id: x.id, name: x.name })),
      fonts: [BASE_FONT, ...FIXED_FONTS.filter((f) => f !== BASE_FONT)],
      docFonts: (m ? [...m.fonts].filter((f) => used.has(f)) : [BASE_FONT]).map((name) => ({ name, drawn: name })),
      colors,
      bullet: cfg.bullet,
      numbering: cfg.numbering,
      fontAddable: cfg.fontAddable,
    };
  }

  /** 앱의 고르기 창이나 끌어 놓기로 받은 셈 치는 파일들(시험 손잡이). 비었으면 취소한 것이다. */
  pickedFiles: { name: string; bytes: Uint8Array }[] = [];
  private picks = 0;

  private picked(): PickedPictures {
    if (this.pickedFiles.length === 0) return { pick: 0, files: [] };
    return { pick: ++this.picks, files: this.pickedFiles.map((f) => ({ name: f.name, bytes: f.bytes.length })) };
  }

  async pictureDialog(docId: DocId): Promise<PickedPictures> {
    this.record('picture_dialog', { docId });
    return this.picked();
  }

  async picturesFromDrop(dropId: number): Promise<PickedPictures> {
    this.record('pictures_from_drop', { dropId });
    return this.picked();
  }

  async pictureRead(pick: number, index: number, head: number | null): Promise<Uint8Array> {
    this.record('picture_read', { pick, index, head });
    const f = this.pickedFiles[index];
    if (!f) throw fail('NOT_FOUND');
    return f.bytes.slice(0, head ?? undefined);
  }

  async picturesDone(pick: number): Promise<void> {
    this.record('pictures_done', { pick });
  }

  /** 다음 `saveAsDialog` 하나를 이 코드로 실패시킨다(시험 손잡이). */
  saveAsRejects: (keyof typeof MESSAGES)[] = [];

  async saveAsDialog(docId: DocId): Promise<SavedAs | null> {
    this.record('save_as_dialog', { docId });
    const reject = this.saveAsRejects.shift();
    if (reject) throw fail(reject);
    return null;
  }

  /** `saveCopyDialog`의 다음 답: 사본 이름, null이면 취소(시험 손잡이). */
  copyDialogName: string | null = null;
  /** 그 사본에 함께 두지 못한 그림의 수. */
  copyPicturesLeft = 0;
  /** 다음 `saveCopyDialog` 하나를 이 코드로 실패시킨다. */
  saveCopyRejects: (keyof typeof MESSAGES)[] = [];
  private copies: string[] = [];

  async saveCopyDialog(docId: DocId): Promise<SavedCopy | null> {
    this.record('save_copy_dialog', { docId });
    const reject = this.saveCopyRejects.shift();
    if (reject) throw fail(reject);
    if (this.copyDialogName === null) return null;
    this.copies.push(this.copyDialogName);
    const made = { copy: this.copies.length, name: this.copyDialogName };
    return this.copyPicturesLeft > 0 ? { ...made, picturesLeft: this.copyPicturesLeft } : made;
  }

  /** `docConvert`가 말할 것(시험이 채운다). */
  convertNotes: ConvertNote[] = [];
  /** 다음 `docConvert` 하나를 이 코드로 실패시킨다. */
  convertRejects: (keyof typeof MESSAGES)[] = [];
  private convertTicket: { ticket: number; docId: DocId; revision: number; name: string } | null = null;
  private convertLast = 0;

  async docConvert(docId: DocId, to: DocFormat): Promise<ConvertReport> {
    this.record('doc_convert', { docId, to });
    const reject = this.convertRejects.shift();
    if (reject) throw fail(reject);
    const d = (await this.docList()).find((x) => x.docId === docId);
    if (!d) throw fail('UNKNOWN_DOC');
    if (d.status.state !== 'ready') throw fail('NOT_READY');
    if (!(convertTo(d.format) as readonly DocFormat[]).includes(to)) throw fail('NOT_EDITABLE');
    const name = `${d.name.replace(/\.(hwpx?|md|odt|hml)$/i, '')}.${to}`;
    this.convertTicket = { ticket: ++this.convertLast, docId, revision: d.status.revision, name };
    return { ticket: this.convertLast, to, name, notes: JSON.parse(JSON.stringify(this.convertNotes)) as ConvertNote[] };
  }

  /** `saveConvertDialog`가 사람이 고른 것으로 칠 이름. null이면 취소다. */
  convertDialogName: string | null = null;
  /** 다음 `saveConvertDialog` 하나를 이 코드로 실패시킨다. */
  saveConvertRejects: (keyof typeof MESSAGES)[] = [];

  async saveConvertDialog(docId: DocId, ticket: number): Promise<SavedCopy | null> {
    this.record('save_convert_dialog', { docId, ticket });
    const reject = this.saveConvertRejects.shift();
    if (reject) throw fail(reject);
    const kept = this.convertTicket;
    const now = (await this.docList()).find((x) => x.docId === docId)?.status;
    if (!kept || kept.ticket !== ticket || kept.docId !== docId || now?.state !== 'ready' || now.revision !== kept.revision) throw fail('CONVERT_STALE');
    if (this.convertDialogName === null) return null;
    this.convertTicket = null;
    this.copies.push(this.convertDialogName);
    return { copy: this.copies.length, name: this.convertDialogName };
  }

  async docOpenCopy(copy: number): Promise<DocSummary> {
    this.record('doc_open_copy', { copy });
    const name = this.copies[copy - 1];
    if (name === undefined) throw new BackendError({ code: 'NOT_FOUND', message: '파일을 찾을 수 없습니다.' });
    return this.addEditable(name, ['']);
  }

  /** 바깥 파일의 모습(시험이 채운다). 없으면 그대로다. `unread`면 지금 읽을 수 없고 까닭은 `outsideWhy`다. */
  outside = new Map<DocId, OutsideReport['change']>();
  outsideWhy: keyof typeof MESSAGES = 'NOT_FOUND';

  /** 바깥 내용의 번호(바꾸면 새 내용이다). */
  outsideMark = 1;
  /** 다음 다시 읽기가 낼 오류(새 파일이 열리지 않음). */
  reloadRejects: ErrorCode | null = null;

  async docOutside(docId: DocId): Promise<OutsideReport> {
    this.record('doc_outside', { docId });
    const st = this.status(this.find(docId));
    const change = st.state === 'ready' && st.save.state === 'saving' ? 'busy' : (this.outside.get(docId) ?? 'same');
    if (change === 'changed' || change === 'edited') return { change, mark: this.outsideMark };
    if (change === 'unread') return { change, error: { code: this.outsideWhy, message: MESSAGES[this.outsideWhy] } };
    return { change };
  }

  async docReload(docId: DocId): Promise<DocSummary> {
    this.record('doc_reload', { docId });
    this.find(docId); // 닫은 문서면 UNKNOWN_DOC.
    if (this.reloadRejects) {
      const code = this.reloadRejects;
      this.reloadRejects = null;
      throw new BackendError({ code, message: '손상되었거나 읽을 수 없는 문서입니다.' });
    }
    if (this.outside.get(docId) === 'edited') throw new BackendError({ code: 'RESTORE_BLOCKED', message: '저장하지 않은 고침이 있습니다.' });
    if (this.outside.get(docId) === 'unread') throw fail(this.outsideWhy);
    this.outside.delete(docId);
    return (await this.docList()).find((d) => d.docId === docId)!;
  }

  /** 지난번에 열어 둔 탭(시험이 채운다): 이름과 쪽. 한 번 되살리면 비운다. */
  lastSession: { tabs: { name: string; page: number }[]; active: number | null; waiting?: number } = { tabs: [], active: null };
  /** 적어 둔 탭 목록(마지막 것). */
  remembered: { tabs: TabRef[]; active: DocId | null; settled: boolean } | null = null;

  async sessionRemember(tabs: TabRef[], active: DocId | null, settled: boolean): Promise<void> {
    this.record('session_remember', { tabs, active, settled });
    this.remembered = { tabs: structuredClone(tabs), active, settled };
  }

  async sessionRestore(): Promise<SessionRestore> {
    this.record('session_restore', {});
    const last = this.lastSession;
    this.lastSession = { tabs: [], active: null };
    const tabs = last.tabs.map((t) => ({ doc: this.addEditable(t.name, ['']), page: t.page }));
    return { tabs, active: last.active === null ? null : (tabs[last.active]?.doc.docId ?? null), waiting: last.waiting ?? 0 };
  }

  /** 최근 문서(시험이 채운다). */
  recents: RecentList = { enabled: true, items: [], hidden: 0 };

  async recentList(): Promise<RecentList> {
    this.record('recent_list', {});
    return structuredClone(this.recents);
  }

  /** 파일이 없어진 번호(시험이 채운다). `recentCheck`가 빼고 답한다. */
  recentMissing: number[] = [];
  /** 확인이 늦는 것을 흉내낸다(시험이 채운다). */
  recentCheckWait: Promise<void> | null = null;

  async recentCheck(): Promise<RecentList> {
    this.record('recent_check', {});
    await this.recentCheckWait;
    const left = this.recents.items.filter((x) => !this.recentMissing.includes(x.id));
    this.recents.hidden += this.recents.items.length - left.length;
    this.recents.items = left;
    return structuredClone(this.recents);
  }

  async recentOpen(id: number): Promise<DocSummary> {
    this.record('recent_open', { id });
    const r = this.recents.items.find((x) => x.id === id);
    if (!r) throw new BackendError({ code: 'NOT_FOUND', message: '파일을 찾을 수 없습니다.' });
    return this.addEditable(r.name, ['']);
  }

  async recentRemove(id: number): Promise<RecentList> {
    this.record('recent_remove', { id });
    this.recents.items = this.recents.items.filter((x) => x.id !== id);
    return structuredClone(this.recents);
  }

  async recentClear(): Promise<RecentList> {
    this.record('recent_clear', {});
    this.recents.items = [];
    this.recents.hidden = 0;
    return structuredClone(this.recents);
  }

  async recentSetEnabled(enabled: boolean): Promise<RecentList> {
    this.record('recent_set_enabled', { enabled });
    this.recents = { enabled, items: enabled ? this.recents.items : [], hidden: enabled ? this.recents.hidden : 0 };
    return structuredClone(this.recents);
  }

  // ---- 첫 바퀴 B4 PDF·인쇄: 정해 둔 답을 돌려주고, 시험이 답·오류를 바꾼다. 파일은 만들지 않는다. ----
  /** `pdfExport`의 다음 답(`setPdfAnswer`). 기본은 문서 이름 + `.pdf`, 4쪽. */
  private pdfAnswer: PdfExported | null = null;
  /** `pdfSaveDialog`의 다음 답: 값이면 그 답, null이면 취소(`setPdfDialogAnswer`). */
  private pdfDialogAnswer: PdfExported | null = null;
  private pdfRejects: ErrorCode[] = [];
  private printerList: Printers | null = { printers: [{ name: 'Office_Laser', isDefault: true }, { name: 'Color_Inkjet', isDefault: false }] };
  private printRejects: ErrorCode[] = [];

  /** 다음 `pdfExport`들의 답을 정한다(null이면 기본 답). */
  setPdfAnswer(a: PdfExported | null): void {
    this.pdfAnswer = a;
  }

  /** `pdfSaveDialog`의 답을 정한다(null이면 사용자가 취소한 것). */
  setPdfDialogAnswer(a: PdfExported | null): void {
    this.pdfDialogAnswer = a;
  }

  /** 다음 `pdfExport`·`pdfSaveDialog` 하나를 이 code로 실패시킨다. */
  failNextPdf(code: ErrorCode): void {
    this.pdfRejects.push(code);
  }

  /** 프린터 목록을 정한다(null이면 `NO_PRINTER`). */
  setPrinters(list: Printers | null): void {
    this.printerList = list;
  }

  private duplexOf = new Map<string, PrinterDuplex>();
  /** 그 프린터의 `print_duplex` 답을 정한다. 기본은 모름. */
  setDuplex(printer: string, answer: PrinterDuplex): void {
    this.duplexOf.set(printer, answer);
  }

  async printDuplex(printer: string): Promise<PrinterDuplex> {
    this.record('print_duplex', { printer });
    return { ...(this.duplexOf.get(printer) ?? { duplex: null, duplexNone: false }) };
  }

  /** 다음 `docPrint` 하나를 이 code로 실패시킨다. */
  failNextPrint(code: ErrorCode): void {
    this.printRejects.push(code);
  }

  private takePdfReject(): void {
    const code = this.pdfRejects.shift();
    if (code) throw new BackendError({ code, message: MESSAGES[code as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${code}).` });
  }

  private defaultPdfAnswer(docId: DocId): PdfExported {
    const e = this.find(docId);
    return { name: `${e.doc.name.replace(/\.[A-Za-z0-9]{1,5}$/, '')}.pdf`, pages: 4, textAsPaths: [], needsPlace: false };
  }

  async pdfExport(docId: DocId, range?: string): Promise<PdfExported> {
    this.record('pdf_export', range === undefined ? { docId } : { docId, range });
    this.takePdfReject();
    return { ...(this.pdfAnswer ?? this.defaultPdfAnswer(docId)) };
  }

  async pdfSaveDialog(docId: DocId, range?: string): Promise<PdfExported | null> {
    this.record('pdf_save_dialog', range === undefined ? { docId } : { docId, range });
    this.takePdfReject();
    return this.pdfDialogAnswer ? { ...this.pdfDialogAnswer } : null;
  }

  async printList(): Promise<Printers> {
    this.record('print_list', {});
    if (!this.printerList || this.printerList.printers.length === 0) throw fail('NO_PRINTER');
    return { printers: this.printerList.printers.map((p) => ({ ...p })) };
  }

  async docPrint(docId: DocId, printer: string, opts: PrintOptions): Promise<PrintSent> {
    this.record('doc_print', { docId, printer, ...(opts.range === undefined ? {} : { range: opts.range }), copies: opts.copies, duplex: opts.duplex, ...(opts.duplexNone ? { duplexNone: true } : {}) });
    const code = this.printRejects.shift();
    if (code) throw new BackendError({ code, message: MESSAGES[code as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${code}).` });
    return { job: `${printer}-12` };
  }

  // ---- 첫 바퀴 D1 키 보관: "있다/없다"만 든다. 키 값은 들지도, `calls`에 적지도 않는다. ----
  private secretSaved = false;
  private secretAvailable = true;

  /** 보안 저장소를 쓸 수 없는 컴퓨터처럼 만든다(시험 손잡이). */
  setSecretStoreAvailable(available: boolean): void {
    this.secretAvailable = available;
    if (!available) this.secretSaved = false;
  }

  async secretStatus(provider: SecretProvider): Promise<SecretStatus> {
    this.record('secret_status', { provider });
    return { saved: this.secretAvailable && this.secretSaved, available: this.secretAvailable };
  }

  async secretSet(provider: SecretProvider, key: string): Promise<void> {
    this.record('secret_set', { provider });
    const k = key.trim();
    // 핵심부와 같은 규칙: 1~512자, 제어 문자 없음. 거절 글에 키를 싣지 않는다.
    if (provider !== 'anthropic' || k.length === 0 || [...k].length > 512 || /[\u0000-\u001f\u007f-\u009f]/.test(k)) {
      throw new BackendError({ code: 'BAD_ARGS', message: '내부 오류입니다(코드: BAD_ARGS).' });
    }
    if (!this.secretAvailable) {
      throw new BackendError({ code: 'KEY_STORE_UNAVAILABLE', message: '운영체제 보안 저장소를 쓸 수 없어 키를 저장하지 못했습니다.' });
    }
    this.secretSaved = true;
  }

  async secretDelete(provider: SecretProvider): Promise<void> {
    this.record('secret_delete', { provider });
    if (!this.secretAvailable) {
      throw new BackendError({ code: 'KEY_STORE_UNAVAILABLE', message: '운영체제 보안 저장소를 쓸 수 없어 키를 저장하지 못했습니다.' });
    }
    this.secretSaved = false;
  }

  /** 다음부터 `secret_test`가 줄 답(시험 손잡이). */
  keyCheck: SecretTest['state'] = 'valid';

  async secretTest(provider: SecretProvider): Promise<SecretTest> {
    this.record('secret_test', { provider });
    if (!this.secretSaved) throw new BackendError({ code: 'AI_NO_KEY', message: '설정에서 API 키를 넣으세요.' });
    return { state: this.keyCheck };
  }

  // ---- 첫 바퀴 D3 말로 고치기: 개발 서버의 가짜 제공자와 같은 꼴(고칠 문단마다 고른 글 뒤에 " (고침)"을 붙이는 제안). ----
  /** 다음 `ai_prepare`나 `ai_suggest`를 이 코드로 거절한다(시험 손잡이). 문구는 핵심부 표가 아니라 코드 이름만 싣는다. */
  /** AI를 끈 문서. */
  aiOff = new Set<DocId>();
  /** 껐다고 적지 못한 문서(시험 손잡이). */
  aiOffLost = new Set<DocId>();
  /** 모든 문서를 막은 까닭과, 그 뒤에 켠 문서. */
  aiOffAll: 'AI_OFF_FULL' | 'AI_OFF_UNREAD' | null = null;
  private aiOn = new Set<DocId>();
  private whyOff(docId: DocId): ErrorCode | null {
    return this.aiOff.has(docId) ? 'AI_OFF' : this.aiOn.has(docId) ? null : this.aiOffAll;
  }
  private refuseOff(docId: DocId | undefined): void {
    const code = docId === undefined ? null : this.whyOff(docId);
    if (code) throw new BackendError({ code, message: code });
  }
  async aiDoc(docId: DocId, off?: boolean): Promise<AiDoc> {
    return this.request('ai_doc', { docId, ...(off === undefined ? {} : { off }) }, docId, () => {
      if (off !== undefined) {
        (off ? this.aiOff : this.aiOn).add(docId);
        (off ? this.aiOn : this.aiOff).delete(docId);
      }
      const why = this.whyOff(docId);
      return { off: why !== null, why };
    });
  }
  async aiOffClear(): Promise<void> {
    this.calls.push({ name: 'ai_off_clear', args: {} });
    this.aiOff.clear();
    this.aiOffAll = null;
  }

  prepareRejects: ErrorCode[] = [];
  aiRejects: ErrorCode[] = [];
  /** 다음 `ai_prepare`의 답을 고쳐 준다(시험 손잡이). */
  onPrepared: (p: AiPrepared) => AiPrepared = (p) => p;
  private aiSeq = 0;
  /** 짜 둔 것: 번호 → 문서, 수정 번호, 고칠 글들. */
  private preps = new Map<string, { docId: DocId; revision: number; targets: { at: TextPos; find: string }[] }>();
  /** `ai_suggest`가 보낸 글(시험이 화면에 보인 것과 견준다). */
  aiSent: AiReady[] = [];

  async aiPrepare(docId: DocId, prompt: string, { from, to, cells, bare, typing, purpose, left }: AiAt): Promise<AiPrepared> {
    // 요청 말은 기록하지 않는다(문서 글·요청 말을 남기지 않는 규칙과 같게).
    const at = { ...(from ? { from } : {}), ...(to ? { to } : {}), ...(cells ? { cells } : {}), ...(bare ? { bare } : {}), ...(typing ? { typing } : {}), ...(purpose ? { purpose } : {}), ...(left === undefined ? {} : { left }) };
    return this.request('ai_prepare', { docId, ...at }, docId, (_e, m) => {
      if (m.viewOnly) throw fail('NOT_EDITABLE');
      if (prompt.trim() === '' && purpose !== 'review') throw fail('BAD_ARGS');
      if (purpose === 'review' && (bare || typing)) throw fail('BAD_ARGS');
      this.refuseOff(docId);
      const reject = this.prepareRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      if (typing && m.compose) throw staleAi();
      const paras = this.effective(m);
      for (const p of [left === undefined ? from : undefined, to]) if (p) this.checkPos(p, paras);
      const mask = (t: string) => t.replace(/01[016-9]-\d{3,4}-\d{4}/g, '〔전화1〕');
      const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
      if (purpose === 'review') prompt = ['맞춤법, 띄어쓰기, 어색한 문장을 찾아 고쳐 주세요.', prompt.trim()].filter(Boolean).join(' ');
      const made = (kind: AiReady['kind'], list: { para: number; role: AiPart['role']; cell?: CellStep[]; text?: string }[], targets: { at: TextPos; find: string }[], selection = '') => {
        const parts = list.map(({ para, role, cell = [], text = paras[para] }) => ({ at: { section: 0, para, cell }, role, chars: cpLen(text), labels: [], faint: false, text: mask(text) }));
        const prepId = `prep-${++this.aiSeq}`;
        this.preps.set(prepId, { docId, revision: m.revision, targets });
        const all = [...parts.map((p) => p.text), mask(prompt.trim())].join('\n');
        const ready: AiReady = {
          state: 'ready', prepId, revision: m.revision, kind, parts, selection: mask(selection), request: mask(prompt.trim()),
          chars: parts.reduce((n, p) => n + cpLen(p.text), 0), masked: all.split('〔').length - 1, locked: 0, confirm: parts.length > 12, outside: 0,
        };
        this.ready.set(prepId, ready);
        return ready;
      };
      if (purpose === 'review' && !cells) {
        // 고른 글이 있으면 그 글, 없으면 글이 있는 문단 모두(`from`만 있으면 그 문단부터). 한 번에 `reviewMost`문단까지.
        // `left`가 있으면 끝에서 그만큼 앞의 문단과 견주어 더 앞에서 시작한다.
        const wordy = paras.flatMap((text, para) => (/\p{L}/u.test(text) ? [para] : []));
        const first = Math.min(from?.para ?? 0, left === undefined ? Infinity : (wordy[Math.max(0, wordy.length - left)] ?? paras.length));
        const [a, b] = from && to ? (from.para <= to.para ? [from, to] : [to, from]) : [pos(first, 0), null];
        const all = paras.flatMap((text, para) => {
          if (!/\p{L}/u.test(text) || para < a.para || (b && para > b.para)) return [];
          const ch = cp(text);
          const [start, end] = b ? [para === a.para ? a.offset : 0, para === b.para ? b.offset : ch.length] : [0, ch.length];
          return end > start ? [{ at: pos(para, start), find: ch.slice(start, end).join('') }] : [];
        });
        if (all.length === 0) return this.onPrepared({ state: 'miss', why: 'blank' });
        const now = b ? all : all.slice(0, this.reviewMost);
        const ready = made('review', now.map(({ at }) => ({ para: at.para, role: 'target' })), now, b ? now.map((x) => x.find).join('\n') : '');
        if (now.length < all.length) ready.rest = { count: all.length - now.length, at: pos(all[now.length].at.para, 0) };
        this.reviews.add(ready.prepId);
        return this.onPrepared(ready);
      }
      if (cells) {
        const { t } = this.tableAt(m.tables, cells.table);
        this.inTable(t, cells.range);
        const full = cellsIn(t, cells.range).flatMap((c) => {
          const at = this.cellStart(cells.table, t, c);
          return c.text.split('\n').flatMap((text, k) => (text.trim() ? [{ at: { ...at, cell: [...at.cell.slice(0, -1), { ...at.cell[at.cell.length - 1], para: k }] }, find: text }] : []));
        });
        if (full.length === 0) return this.onPrepared({ state: 'miss', why: 'blank' });
        return this.onPrepared(made('cells', full.map(({ at, find }) => ({ para: at.para, role: 'target', cell: at.cell, text: find })), full, full.map((x) => x.find).join('\n')));
      }
      if (from && to && JSON.stringify(from) !== JSON.stringify(to)) {
        const [a, b] = from.para < to.para || (from.para === to.para && from.offset <= to.offset) ? [from, to] : [to, from];
        // 고른 글이 있는 문단마다 하나(핵심부 가짜 제공자와 같다).
        const targets = paras.slice(a.para, b.para + 1).flatMap((text, k) => {
          const ch = cp(text);
          const [start, end] = [k === 0 ? a.offset : 0, a.para + k === b.para ? b.offset : ch.length];
          return end > start ? [{ at: pos(a.para + k, start), find: ch.slice(start, end).join('') }] : [];
        });
        if (targets.length === 0) return this.onPrepared({ state: 'miss', why: 'noTarget' });
        // 끝이 닿았을 뿐 고른 글자가 없는 문단은 고른 것이 아니다.
        const [first, last] = [targets[0].at.para, targets[targets.length - 1].at.para];
        const list = paras.flatMap((text, para) => {
          const role = para < first || para > last ? ('around' as const) : ('target' as const);
          return text === '' || para < first - 1 || para > last + 1 || (bare && role === 'around') ? [] : [{ para, role }];
        });
        return this.onPrepared(made('selection', list, targets, targets.map((t) => t.find).join('\n')));
      }
      // 핵심부의 추리기를 흉내만 낸다: 따옴표에 든 말이나 첫 낱말(조사를 뗀 것)이 있는 문단, "이 문단"이면 커서 문단.
      const pick = (kind: AiReady['kind'], hits: number[]) =>
        this.onPrepared(made(kind, hits.map((para) => ({ para, role: 'target' })), hits.map((para) => ({ at: pos(para, 0), find: paras[para] }))));
      if (prompt.trim().startsWith('이 문단')) return from && paras[from.para] !== '' ? pick('caret', [from.para]) : this.onPrepared({ state: 'miss', why: 'noTarget' });
      const word = /['‘](.+?)['’]/.exec(prompt)?.[1] ?? /^\s*(\S+?)(?:을|를|은|는|이|가)?(?=\s|$)/.exec(prompt)?.[1] ?? '';
      const hits = paras.flatMap((text, i) => (text.includes(word) ? [i] : []));
      return hits.length > 0 ? pick('word', hits) : this.onPrepared({ state: 'miss', why: 'none', word });
    });
  }

  /** 검토로 짠 번호들과, 한 번에 싣는 문단 수. */
  private reviews = new Set<string>();
  reviewMost = 400;
  /** 짜 둔 것이 화면에 준 글. */
  private ready = new Map<string, AiReady>();

  async aiSuggest(docId: DocId, prepId: string): Promise<AiSuggestion> {
    return this.request('ai_suggest', { docId, prepId }, docId, (_e, m) => {
      this.refuseOff(docId);
      const prep = this.preps.get(prepId);
      this.preps.delete(prepId);
      if (!prep || prep.docId !== docId || prep.revision !== m.revision) throw staleAi();
      const reject = this.aiRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      this.aiSent.push(this.ready.get(prepId)!);
      if (this.reviews.has(prepId)) {
        // 핵심부 가짜 제공자와 같이 흔한 잘못만 찾는다.
        const wrong = [['몇일', '며칠', "맞춤법: '며칠'이 맞습니다."], ['되요', '돼요', "맞춤법: '되어요'가 줄어 '돼요'입니다."], ['바램니다', '바랍니다', "맞춤법: '바라다'에서 온 말입니다."]];
        const found = prep.targets.flatMap(({ at, find }) => wrong.flatMap(([from, to, reason]) => {
          const k = find.indexOf(from);
          if (k < 0) return [];
          const start = { ...at, offset: at.offset + cpLen(find.slice(0, k)) };
          const end = { ...start, offset: start.offset + cpLen(from) };
          return [{ start, end, find: from, replace: to, reason, edits: [{ start, end, text: to, expect: from }] }];
        }));
        return { id: `ai-${++this.aiSeq}`, changes: found, note: '', dropped: 0, more: 0 };
      }
      // 핵심부는 바뀐 글자만 넣는다: 뒤에 붙이기는 끝 글자를 닻으로.
      const changes = prep.targets.map(({ at, find }) => {
        const ch = cp(find);
        const end = { ...at, offset: at.offset + ch.length };
        const last = { start: { ...end, offset: end.offset - 1 }, end, text: `${ch[ch.length - 1]} (고침)`, expect: ch[ch.length - 1] };
        return { start: at, end, find, replace: `${find} (고침)`, reason: '가짜 제안', edits: [last] };
      });
      if (changes.length === 0) throw new BackendError({ code: 'AI_NOT_FOUND', message: '고칠 곳을 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요.' });
      return { id: `ai-${++this.aiSeq}`, changes, note: '가짜 제공자의 제안입니다.', dropped: 0, more: 0 };
    });
  }

  /** 공문 정리로 나간 글. */
  briefSent: AiReady[] = [];
  private briefs = new Map<DocId, Partial<DocBrief>>();
  /** 공문 정리의 답을 둔다. 자리는 부르는 쪽이 문서에 맞춘다. */
  setBrief(docId: DocId, brief: Partial<DocBrief>): void {
    this.briefs.set(docId, brief);
  }

  async aiPrepareBrief(docId: DocId): Promise<AiPrepared> {
    return this.request('ai_prepare', { docId, purpose: 'brief' }, docId, (_e, m) => {
      this.refuseOff(docId);
      const reject = this.prepareRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      if (m.compose) throw staleAi();
      const mask = (t: string) => t.replace(/01[016-9]-\d{3,4}-\d{4}/g, '〔전화1〕');
      const parts = this.effective(m).flatMap((text, para): AiPart[] =>
        text.trim() === '' ? [] : [{ at: { section: 0, para, cell: [] }, role: 'target', chars: cpLen(text), labels: [], faint: false, text: mask(text) }]);
      if (parts.length === 0) return this.onPrepared({ state: 'miss', why: 'blank' });
      const prepId = `prep-${++this.aiSeq}`;
      const texts = parts.map((p) => p.text);
      const ready: AiReady = {
        state: 'ready', prepId, revision: m.revision, kind: 'brief', parts, selection: '', request: '위 문서에서 할 일과 기한을 정리해 주세요.',
        chars: texts.reduce((n, t) => n + cpLen(t), 0), masked: texts.join('').split('〔').length - 1, locked: 0, confirm: true, outside: this.duesOf.get(docId)?.outside ?? 0,
      };
      this.ready.set(prepId, ready);
      return this.onPrepared(ready);
    });
  }

  async aiBrief(docId: DocId, prepId: string): Promise<DocBrief> {
    return this.request('ai_brief', { docId, prepId }, docId, (_e, m) => {
      this.refuseOff(docId);
      const ready = this.ready.get(prepId);
      this.ready.delete(prepId);
      if (!ready || ready.kind !== 'brief' || ready.revision !== m.revision) throw staleAi();
      const reject = this.aiRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      this.briefSent.push(ready);
      return { gist: '', asks: [], others: [], more: 0, outside: ready.outside, ...this.briefs.get(docId), docId, revision: ready.revision };
    });
  }

  // ---- 양식 채우기: 빈칸은 시험이 두고, 규칙은 `이름: 값` 줄에서 첫 이름이 같은 것만 본다. ----
  private forms = new Map<DocId, FormBlank[]>();
  formLocked = 0;
  /** 양식 채우기로 나간 글. */
  fillSent: AiReady[] = [];
  /** 다음 `ai_fill`이 줄 값: 이름 → 값과 자료에 그대로 있는지. */
  fillAnswer: Record<string, { value: string; sure: boolean }> = {};
  fillNote = '';
  setForm(docId: DocId, blanks: FormBlank[]): void {
    this.forms.set(docId, blanks);
  }

  private formSheet(docId: DocId, revision: number, text: string): FormSheet {
    const blanks = this.forms.get(docId) ?? [];
    const pairs = text.split('\n').flatMap((l) => { const m = /^\s*([^:]+?)\s*:\s*(.+)$/.exec(l); return m ? [[m[1], m[2]] as const] : []; });
    const at = (name: string) => blanks.flatMap((b, i) => (b.names[0] === name ? [i] : []));
    const once = (name: string) => at(name).length === 1;
    return {
      docId, revision, blanks, locked: this.formLocked,
      fills: pairs.flatMap(([n, value]) => (once(n) ? [{ blank: at(n)[0], value, sure: true }] : [])).sort((a, b) => a.blank - b.blank),
      unclear: pairs.flatMap(([n]) => (at(n).length > 1 ? [n] : [])),
      spare: pairs.flatMap(([n]) => (at(n).length === 0 ? [n] : [])),
      over: 0,
    };
  }

  async formRead(docId: DocId, text: string): Promise<FormSheet> {
    // 자료는 기록하지 않는다.
    return this.request('form_read', { docId }, docId, (_e, m) => {
      if (m.viewOnly) throw fail('NOT_EDITABLE');
      if (cpLen(text) > 20_000) throw new BackendError({ code: 'AI_TOO_LONG', message: '내부 오류입니다(코드: AI_TOO_LONG).' });
      return this.formSheet(docId, m.revision, text);
    });
  }

  async aiPrepareFill(docId: DocId, text: string): Promise<AiPrepared> {
    return this.request('ai_prepare', { docId, purpose: 'fill' }, docId, (_e, m) => {
      this.refuseOff(docId);
      const reject = this.prepareRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      const sheet = this.formSheet(docId, m.revision, text);
      const open = sheet.blanks.filter((_, i) => !sheet.fills.some((f) => f.blank === i));
      if (open.length === 0) return this.onPrepared({ state: 'miss', why: 'blank' });
      const parts = open.map((b): AiPart => ({ at: { section: b.at.section, para: b.at.para, cell: b.at.cell }, role: 'label', chars: 0, labels: [], faint: false, text: b.names.join(' / ') }));
      const request = text.trim().replace(/01[016-9]-\d{3,4}-\d{4}/g, '〔전화1〕');
      const ready: AiReady = {
        state: 'ready', prepId: `prep-${++this.aiSeq}`, revision: m.revision, kind: 'fill', parts, selection: '', request,
        chars: parts.reduce((n, p) => n + cpLen(p.text), cpLen(request)), masked: request.split('〔').length - 1, locked: 0, confirm: true, outside: 0,
      };
      this.ready.set(ready.prepId, ready);
      return this.onPrepared(ready);
    });
  }

  async aiFill(docId: DocId, prepId: string): Promise<FormFilled> {
    return this.request('ai_fill', { docId, prepId }, docId, (_e, m) => {
      this.refuseOff(docId);
      const ready = this.ready.get(prepId);
      this.ready.delete(prepId);
      if (!ready || ready.kind !== 'fill' || ready.revision !== m.revision) throw staleAi();
      const reject = this.aiRejects.shift();
      if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
      this.fillSent.push(ready);
      const sent = new Set(ready.parts.map((p) => p.text));
      const fills = (this.forms.get(docId) ?? []).flatMap((b, blank) => {
        const hit = this.fillAnswer[b.names.join(' / ')];
        return hit && sent.has(b.names.join(' / ')) ? [{ blank, ...hit }] : [];
      });
      return { docId, revision: ready.revision, fills, note: this.fillNote, dropped: 0 };
    });
  }

  async aiCancel(target?: AiCancelTarget): Promise<void> {
    this.record('ai_cancel', target === undefined ? null : { target });
  }

  // ---- 첫 바퀴 E3 녹음 요약: 핵심부 가짜 제공자의 기본 답과 같은 꼴(결정 하나, 할 일 하나, 근거 없는 할 일 하나). ----
  /** 다음 `ai_summarize`를 이 코드로 거절한다(시험 손잡이). */
  summaryRejects: ErrorCode[] = [];
  /** 멈춘 녹음의 받아 적은 줄. */
  private recTexts = new Map<string, RecLine[]>();

  async aiSummarize(recId: string, again?: boolean): Promise<RecSummary> {
    this.record('ai_summarize', { recId, again: again ?? false });
    const reject = this.summaryRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
    if (this.recNow?.recId === recId || this.recFinishing === recId) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    const lines = this.recTexts.get(recId) ?? [];
    if (lines.length === 0) throw fail('NO_TRANSCRIPT');
    if (again || !this.recSummed.has(recId)) this.refuseOff(this.recDone.find((r) => r.recId === recId)?.docId);
    this.recSummed.add(recId);
    const at = (n: number) => (n < lines.length ? [{ line: n, startMs: lines[n].startMs }] : []);
    return {
      recId,
      summary: '다음 주 발표를 어떻게 준비할지 이야기했습니다.',
      decisions: [{ text: '발표 자료는 한 사람이 모아서 정리한다', sources: at(0), grounded: true }],
      todos: [
        { text: '발표 자료 초안 만들기', owner: '총무', due: '금요일', sources: at(1), grounded: lines.length > 1 },
        { text: '회의실 다시 알아보기', sources: [], grounded: false },
      ],
    };
  }

  // ---- 첫 바퀴 A3 모두 제거: 가짜는 아무 파일도 지우지 않는다. 키 "있다/없다"만 지운다. ----
  async wipePlan(): Promise<WipePlan> {
    this.record('wipe_plan', null);
    const untitledDocs = this.entries.filter((x) => x.newDoc?.untitled).length;
    const keys = this.secretAvailable && this.secretSaved ? 1 : 0;
    const items: WipePlan['items'] = (['history', 'untitled', 'recordings', 'models', 'cache', 'logs', 'settings'] as const).map(
      (kind) => ({ kind, count: 0, bytes: 0 }),
    );
    items.push({ kind: 'keys', count: keys, bytes: 0 });
    return { items, untitledDocs, blocked: untitledDocs > 0, reason: untitledDocs > 0 ? 'untitled' : null };
  }

  async wipeRun(): Promise<WipeDone> {
    this.record('wipe_run', null);
    if (this.entries.some((x) => x.newDoc?.untitled)) {
      throw new BackendError({ code: 'WIPE_BLOCKED', message: '지금은 지울 수 없습니다. 열린 문서를 모두 닫고 다시 해 주세요.' });
    }
    const keysRemoved = this.secretAvailable;
    if (keysRemoved) this.secretSaved = false;
    return { removedBytes: 0, keysRemoved, leftover: 0 };
  }

  // ---- 앱이 쓰는 폴더 보기: 가짜는 아무것도 띄우지 않는다. ----
  async dataOpen(): Promise<DataOpened> {
    this.record('data_open', null);
    return { opened: true };
  }

  // ---- 기본 앱: 처음 상태는 "바꿀 수 없음"이라 알약이 뜨지 않는다. 시험이 `defaults`를 바꾼다. ----
  defaults: DefaultsStatus = { supported: false, isDefault: false, canUndo: false, ask: false, opens: [], manual: [] };
  async defaultsStatus(): Promise<DefaultsStatus> {
    this.record('defaults_status', null);
    return { ...this.defaults };
  }
  async defaultsAsked(): Promise<DefaultsStatus> {
    this.record('defaults_asked', null);
    this.defaults = { ...this.defaults, ask: false };
    return { ...this.defaults };
  }
  async defaultsSet(): Promise<DefaultsStatus> {
    this.record('defaults_set', null);
    this.defaults = { ...this.defaults, isDefault: true, canUndo: true, ask: false, opens: ['hwp', 'hwpx'] };
    return { ...this.defaults };
  }
  async defaultsUnset(): Promise<DefaultsStatus> {
    this.record('defaults_unset', null);
    this.defaults = { ...this.defaults, isDefault: false, canUndo: false, ask: false, opens: [] };
    return { ...this.defaults };
  }

  // ---- 자동 업데이트: 시험이 `update`(지금 상태)·`updateFound`(다음 확인의 결과)를 바꿔 상태를 만든다. ----
  update: UpdateStatus = {
    phase: 'idle', current: '0.1.0-demo.3', latest: null, notes: [], received: 0, bytes: 0, auto: true, checkedAt: null, error: null, arrived: null, misplaced: false,
  };
  updateFound: Partial<UpdateStatus> = { phase: 'idle', error: null };
  private updateInstallRejects: ErrorCode[] = [];
  private updateRelocateRejects: ErrorCode[] = [];

  failNextUpdateInstall(code: ErrorCode): void {
    this.updateInstallRejects.push(code);
  }

  failNextUpdateRelocate(code: ErrorCode): void {
    this.updateRelocateRejects.push(code);
  }

  async updateStatus(): Promise<UpdateStatus> {
    this.record('update_status', null);
    return { ...this.update };
  }

  async updateCheck(): Promise<UpdateStatus> {
    this.record('update_check', null);
    if (this.update.phase !== 'off') this.update = { ...this.update, checkedAt: this.clock(), ...this.updateFound };
    return { ...this.update };
  }

  async updateAuto(on: boolean): Promise<UpdateStatus> {
    this.record('update_auto', { on });
    this.update = { ...this.update, auto: on };
    return { ...this.update };
  }

  async updateInstall(): Promise<UpdateStatus> {
    this.record('update_install', null);
    const code = this.updateInstallRejects.shift();
    if (code) throw new BackendError({ code, message: `가짜 실패(${code})` });
    this.update = { ...this.update, phase: 'installed', error: null };
    return { ...this.update };
  }

  async updateRelocate(): Promise<UpdateStatus> {
    this.record('update_relocate', null);
    const code = this.updateRelocateRejects.shift();
    if (code) throw new BackendError({ code, message: `가짜 실패(${code})` });
    return { ...this.update };
  }

  // ---- 첫 바퀴 E2 음성 모델: 앱과 같이 받을 모델이 정해져 있고(약 550MB) 아직 없다. 시험은 `voiceModel`을 바꿔 다른 상태를 만든다. ----
  /** 시험 손잡이. `available`이 참이면 `modelDownload`가 곧바로 받은 것으로 친다. */
  voiceModel: ModelStatus = { present: false, bytes: 574_041_195, received: 0, kept: 0, downloading: false, available: true, error: null };

  /** 시험 손잡이: 참이면 받기가 곧바로 끝나지 않고 받는 중이 된다(시험이 `voiceModel`을 바꿔 나아가게 한다). */
  modelSlow = false;

  async modelStatus(): Promise<ModelStatus> {
    this.record('model_status', null);
    return { ...this.voiceModel };
  }

  async modelDownload(): Promise<ModelStatus> {
    this.record('model_download', null);
    if (!this.voiceModel.available) {
      throw new BackendError({ code: 'MODEL_UNAVAILABLE', message: '음성 모델 받기는 아직 준비 중입니다.' });
    }
    if (!this.voiceModel.present && !this.voiceModel.downloading) {
      const { kept } = this.voiceModel;
      this.voiceModel = { ...this.voiceModel, present: !this.modelSlow, downloading: this.modelSlow, received: kept, kept: 0, error: null };
    }
    return { ...this.voiceModel };
  }

  async modelCancel(): Promise<ModelStatus> {
    this.record('model_cancel', null);
    const { downloading, received, kept } = this.voiceModel;
    this.voiceModel = { ...this.voiceModel, downloading: false, received: 0, kept: downloading ? received : kept };
    return { ...this.voiceModel };
  }

  async modelDelete(): Promise<ModelStatus> {
    this.record('model_delete', null);
    this.voiceModel = { ...this.voiceModel, present: false, downloading: false, received: 0, kept: 0 };
    return { ...this.voiceModel };
  }

  // ---- 첫 바퀴 E3a 녹음: 녹음 중이면 `ms`가 시험 시계만큼 늘고, 시험이 줄을 밀어 넣는다. ----
  private recNow: { recId: string; docId: DocId; startedAt: number } | null = null;
  private recLinesList: RecLine[] = [];
  private recSeq = 0;
  private recDone: RecInfo[] = [];
  /** 녹음 시계(밀리초). 시험이 `recClock = () => …`로 바꾼다. */
  recClock: () => number = () => Date.now();
  /** 다음 `recStart` 하나를 이 코드로 거절한다(시험 손잡이). */
  recRejects: ErrorCode[] = [];

  /** 시험 손잡이: 참이면 멈춘 뒤에도 전사가 이어진다. `finishRecTranscript`가 끝낸다. */
  recLate = false;
  /** 멈췄지만 전사가 아직 도는 녹음. */
  private recFinishing: string | null = null;
  /** 멈춘 뒤 `rec_status`가 상태를 주는 녹음(방금 녹음, 또는 `rec_transcribe`로 다시 듣는 것). */
  private recShown: string | null = null;
  /** 시험 손잡이: 줄 목록이 통째로 바뀐 횟수. */
  recRev = 0;
  /** 시험 손잡이: 아직 확정되지 않은 글, 소리가 안 들어옴, 글로 바꾼 소리의 끝. */
  recTail: RecTail | null = null;
  recSilent = false;
  recHeardMs = 0;
  /** 시험 손잡이: 전사 단계를 못박는다. null이면 녹음과 모델의 상태로 정한다. */
  recStage: RecStage | null = null;
  /** 시험 손잡이: 참이면 둘째 판의 칸을 주지 않는다(옛 핵심부). */
  recOld = false;

  private stageNow(): RecStage {
    if (this.recStage) return this.recStage;
    const none = this.voiceModel.downloading ? 'waiting' : 'off';
    if (this.recNow) return this.voiceModel.present || this.recLinesList.length > 0 ? 'live' : none;
    if (this.recFinishing !== null) return this.recRefining ? 'refine' : 'catchup';
    return this.voiceModel.present || this.recLinesList.length > 0 ? 'done' : none;
  }
  private recRefining = false;

  /** 시험 손잡이: 늦은 전사가 끝났다(그때까지 민 줄이 받아 적은 글이 된다). `lines`를 주면 줄을 통째로 바꿔 놓고 끝낸다(정밀 전사). */
  finishRecTranscript(lines?: RecLine[]): void {
    const id = this.recFinishing;
    if (id === null) return;
    if (lines) this.replaceRecLines(lines);
    this.recFinishing = null;
    this.recRefining = false;
    this.recTexts.set(id, this.recLinesList.map((l) => ({ ...l })));
    this.recDone = this.recDone.map((r) => (r.recId === id ? { ...r, hasTranscript: this.recLinesList.length > 0 } : r));
  }

  /** 시험 손잡이: 줄 목록을 통째로 바꾼다. */
  replaceRecLines(lines: RecLine[]): void {
    this.recLinesList = lines.map((l) => ({ ...l }));
    this.recRev++;
  }

  async micSettings(): Promise<void> {
    this.record('mic_settings', null);
  }

  async recTranscribe(recId: string): Promise<RecInfo> {
    this.record('rec_transcribe', { recId });
    if (this.recNow || this.recFinishing !== null) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    if (!this.voiceModel.present) throw new BackendError({ code: 'MODEL_MISSING', message: '음성 모델이 없습니다.' });
    const info = this.recDone.find((r) => r.recId === recId);
    if (!info) throw fail('BAD_ARGS');
    if (this.recShown !== recId) this.recLinesList = (this.recTexts.get(recId) ?? []).map((l) => ({ ...l }));
    this.recShown = recId;
    this.recFinishing = recId;
    this.recRefining = true;
    this.recHeardMs = 0;
    return { ...info };
  }

  /** 시험 손잡이: 받아 적은 줄을 하나 더한다(전사기가 준 것처럼). */
  pushRecLine(line: RecLine): void {
    this.recLinesList.push({ ...line });
  }

  private recMs(): number {
    return this.recNow ? Math.max(0, this.recClock() - this.recNow.startedAt) : 0;
  }

  async recStart(docId: DocId): Promise<{ recId: string }> {
    this.record('rec_start', { docId });
    this.find(docId);
    const reject = this.recRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: MESSAGES[reject as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${reject}).` });
    if (this.recNow) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    const recId = `rec-${++this.recSeq}`;
    this.recNow = { recId, docId, startedAt: this.recClock() };
    this.recStarted.set(recId, this.recClock());
    this.recLinesList = [];
    this.recTail = null;
    this.recRefining = false;
    return { recId };
  }

  async recStop(): Promise<RecInfo> {
    this.record('rec_stop', {});
    const r = this.recNow;
    if (!r) throw fail('BAD_ARGS');
    const info: RecInfo = { recId: r.recId, docId: r.docId, ms: this.recMs(), hasTranscript: !this.recLate && this.recLinesList.length > 0 };
    this.recNow = null;
    if (this.recLate) this.recFinishing = r.recId;
    else this.recTexts.set(r.recId, this.recLinesList.map((l) => ({ ...l })));
    this.recDone.push(info);
    this.recShown = r.recId;
    this.recTail = null;
    return info;
  }

  async recStatus(since?: number): Promise<RecStatus> {
    this.record('rec_status', since === undefined ? {} : { since });
    // 멈춘 뒤에는 방금 녹음의 것을 다음 녹음이 시작될 때까지 준다(핵심부와 같다).
    const last = this.recNow ? null : this.recDone.find((r) => r.recId === this.recShown);
    const recId = this.recNow?.recId ?? last?.recId ?? null;
    const now: RecStatus = {
      recording: this.recNow !== null,
      recId,
      ms: last?.ms ?? this.recMs(),
      transcribing: recId !== null && this.recFinishing === recId,
      lines: this.recLinesList.slice(since ?? 0).map((l) => ({ ...l })),
    };
    if (this.recOld) return now;
    return { ...now, rev: this.recRev, tail: this.recTail, silent: this.recNow !== null && this.recSilent, stage: this.stageNow(), transcribedMs: this.recHeardMs };
  }

  /** 시험 손잡이: 녹음 중의 목소리 크기. */
  recVoice = 0;

  async recLevel(): Promise<{ level: number }> {
    this.record('rec_level', {});
    return { level: this.recNow ? this.recVoice : 0 };
  }

  private recStarted = new Map<string, number>();
  private recSummed = new Set<string>();
  private recItem(r: RecInfo, mine: boolean): RecItem {
    const firstText = Array.from(this.recTexts.get(r.recId)?.[0]?.text ?? '').slice(0, 40).join('');
    return { recId: r.recId, startedAtMs: this.recStarted.get(r.recId) ?? 0, ms: r.ms, hasTranscript: r.hasTranscript, hasSummary: this.recSummed.has(r.recId), firstText, mine };
  }

  async recList(docId?: DocId): Promise<RecItem[]> {
    this.record('rec_list', docId === undefined ? {} : { docId });
    // 옛 핵심부는 문서를 꼭 받고, 옛 칸만 오래된 것부터 준다.
    if (this.recOld && docId === undefined) throw fail('BAD_ARGS');
    const list = this.recDone.filter((r) => docId === undefined || r.docId === docId);
    return this.recOld ? list.map((r) => ({ ...r })) : list.map((r) => this.recItem(r, docId !== undefined)).reverse();
  }

  async recOpen(recId: string): Promise<RecOpened> {
    this.record('rec_open', { recId });
    if (this.recNow?.recId === recId) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    const r = this.recDone.find((x) => x.recId === recId);
    if (!r) throw new BackendError({ code: 'NOT_FOUND', message: '파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.' });
    return { item: this.recItem(r, false), lines: (this.recTexts.get(recId) ?? []).map((l) => ({ ...l })) };
  }

  async recDelete(recId: string): Promise<void> {
    this.record('rec_delete', { recId });
    if (this.recNow?.recId === recId || this.recFinishing === recId) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    if (!this.recDone.some((x) => x.recId === recId)) throw new BackendError({ code: 'NOT_FOUND', message: '파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.' });
    this.recDone = this.recDone.filter((x) => x.recId !== recId);
    this.recTexts.delete(recId);
    this.recSummed.delete(recId);
  }

  // ---- R3b 받아 적은 글 고치기: 낱말을 찾는 규칙은 핵심부에만 있다. 시험은 `recWord`로 무슨 낱말인지 알려 준다. ----
  /** 시험 손잡이: 고친 낱말. 있으면 다른 줄의 `from`도 바꾼다. */
  recWord: { from: string; to: string } | null = null;
  /** 시험 손잡이: 다음 `recEdit` 하나를 이 코드로 거절한다. */
  recEditRejects: ErrorCode[] = [];
  words: string[] = [];

  async recEdit(recId: string, edits: LineEdit[], spread: boolean): Promise<RecEdited> {
    this.record('rec_edit', { recId, edits, spread });
    const reject = this.recEditRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: `내부 오류입니다(코드: ${reject}).` });
    if (this.recNow?.recId === recId || this.recFinishing === recId) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    const lines = (this.recTexts.get(recId) ?? []).map((l) => ({ ...l }));
    const hit = edits.filter((e) => lines[e.line]?.text === e.was);
    if (hit.length === 0) throw fail('BAD_ARGS');
    for (const e of hit) lines[e.line].text = e.text;
    const word = spread ? this.recWord : null;
    const undo: LineEdit[] = [];
    let count = 1;
    for (const [line, l] of lines.entries()) {
      if (!word || !l.text.includes(word.from)) continue;
      count += l.text.split(word.from).length - 1;
      const text = l.text;
      l.text = text.replaceAll(word.from, word.to);
      undo.push({ line, was: l.text, text });
    }
    this.recTexts.set(recId, lines);
    if (this.recShown === recId) this.replaceRecLines(lines);
    return { recId, lines: lines.map((l) => ({ ...l })), word: word && { ...word, count }, undo };
  }

  async recWords(): Promise<string[]> {
    this.record('rec_words', {});
    return [...this.words];
  }

  async recWordsSet(words: string[]): Promise<string[]> {
    this.record('rec_words_set', { words });
    const next = [...new Set(words.map((w) => w.trim()).filter((w) => w !== ''))];
    if (next.length > 200 || next.some((w) => Array.from(w).length > 40)) throw fail('BAD_ARGS');
    this.words = next;
    return [...next];
  }

  /** 시험 손잡이: 다음 `recAudio`를 이 코드로 거절한다. */
  audioRejects: ErrorCode[] = [];
  /** 시험 손잡이: 녹음의 소리 길이(ms). 없으면 `rec_stop`이 알려 준 길이. */
  audioTotals = new Map<string, number>();

  /** 핵심부처럼 `fromMs`부터 `ms`(1~30000)만큼의 440Hz 사인파를 16kHz WAV로 준다. 쓰는 중이면 `REC_BUSY`, 없는 녹음이면 `NOT_FOUND`. */
  async recAudio(recId: string, fromMs: number, ms: number): Promise<RecAudio> {
    this.record('rec_audio', { recId, fromMs, ms });
    const reject = this.audioRejects.shift();
    if (reject) throw new BackendError({ code: reject, message: MESSAGES[reject as keyof typeof MESSAGES] ?? `내부 오류입니다(코드: ${reject}).` });
    // 바로잡는 중(refine)에는 소리가 다 쓰였으므로 들을 수 있다.
    if (this.recNow?.recId === recId || (this.recFinishing === recId && !this.recRefining)) throw new BackendError({ code: 'REC_BUSY', message: '이미 녹음 중입니다.' });
    const info = this.recDone.find((r) => r.recId === recId);
    if (!info) throw new BackendError({ code: 'NOT_FOUND', message: '파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.' });
    const totalMs = this.audioTotals.get(recId) ?? info.ms;
    const want = Math.min(Math.max(Math.trunc(ms), 1), 30_000);
    const got = Math.max(0, Math.min(want, totalMs - fromMs));
    const first = Math.floor((fromMs * 16_000) / 1000);
    const n = got * 16;
    const pcm = Int16Array.from({ length: n }, (_, i) => Math.round(Math.sin((2 * Math.PI * 440 * (first + i)) / 16_000) * 8000));
    return { wav: encodeWav(pcm), fromMs, ms: got, totalMs };
  }

  async devCopyFixture(src: string, dst: string): Promise<void> {
    this.refuse('dev_copy_fixture', { src, dst });
  }

  async devInspectFile(path: string): Promise<FileReport> {
    this.refuse('dev_inspect_file', { path });
  }

  async devAlterFile(path: string, op: AlterOp): Promise<void> {
    this.refuse('dev_alter_file', { path, op });
  }

  async devSaveAs(docId: DocId, path: string): Promise<DocSummary> {
    const probe = this.entries.find((x) => x.docId === docId);
    // 받은 문서는 지금처럼 거절한다. 이름 없는 새 문서만 이름을 정할 수 있다.
    if (!probe?.newDoc?.untitled || !probe.model) this.refuse('dev_save_as', { docId, path });
    this.record('dev_save_as', { docId, path });
    if (this.latencyMs > 0) await this.sleep();
    const e = this.find(docId);
    const base = path.split(/[\\/]/).pop() ?? '';
    if (base === '') throw fail('BAD_ARGS');
    e.doc.name = base;
    if (e.newDoc) {
      const ext = /\.(hwpx|hwp|md|odt)$/i.exec(base)?.[1]?.toLowerCase();
      if (ext === 'hwp' || ext === 'hwpx' || ext === 'md' || ext === 'odt') e.newDoc.format = ext;
      e.newDoc.untitled = false; // 이름 없는 파일을 지웠다: 번호가 돌아온다
    }
    if (e.model) e.model.save = { state: 'saved' };
    return this.summary(e, false);
  }
}

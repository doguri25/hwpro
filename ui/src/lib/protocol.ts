// 화면부와 핵심부(crates/bitgeul-core/src/protocol.rs)가 주고받는 규약 타입.
// Rust 쪽과 한 글자도 다르지 않게 유지한다.

export type DocId = string;
export type DocFormat = 'hwp' | 'hwpx' | 'hwp3' | 'hml' | 'md' | 'odt';
/** `doc_new`로 새로 만들 수 있는 형식. */
export type NewDocFormat = Extract<DocFormat, 'hwpx' | 'hwp' | 'md' | 'odt'>;
export type OpenStage = 'queued' | 'reading' | 'layout';
// 오류 코드 목록이 곧 타입이다(목록 하나만 고치면 된다). 핵심부 `ErrorCode::ALL`과 같은 순서이고,
// `error_codes.json` 계약 시험이 두 목록이 정확히 같은지 확인한다.
export const ERROR_CODES = [
  'NOT_FOUND', 'READ_FAILED', 'TOO_LARGE', 'EMPTY_FILE', 'UNSUPPORTED_FORMAT', 'ENCRYPTED',
  'DRM_PROTECTED', 'DISTRIBUTION', 'CORRUPT',
  'ENGINE_PANIC', 'RENDER_FAILED', 'PAGE_OUT_OF_RANGE', 'UNKNOWN_DOC', 'NOT_READY', 'ENGINE_GONE',
  'BAD_ARGS', 'UNKNOWN_COMMAND', 'FORBIDDEN',
  'NOT_EDITABLE', 'BAD_POSITION', 'EDIT_FAILED', 'NO_ORIGINAL', 'WRITE_FAILED',
  'PART_LOCKED',
  'PICTURE_FORMAT', 'PICTURE_TOO_LARGE', 'PICTURE_UNRENDERABLE',
  'FONT_NOT_FOUND', 'FONT_NOT_ALLOWED', 'NO_BULLET', 'NO_NUMBERING', 'STYLE_NOT_FOUND',
  'CELLS_NOT_RECT', 'LAST_ROW', 'LAST_COL', 'TABLE_SIZE', 'TABLE_TOO_NARROW', 'SIDE_EFFECT_LOCKED',
  'HISTORY_UNREADABLE', 'RESTORE_BLOCKED',
  // 첫 바퀴 P0: PDF·인쇄, 마크다운, ODT, AI, 키 보관, 녹음·음성 모델, 모두 제거.
  'PDF_FAILED', 'PAGE_RANGE', 'NO_PRINTER', 'PRINT_FAILED',
  'NOT_UTF8', 'MD_EDIT_UNSUPPORTED',
  'ODT_ENCRYPTED', 'ODT_EDIT_UNSUPPORTED',
  'AI_NO_KEY', 'AI_KEY_INVALID', 'AI_OFFLINE', 'AI_REFUSED', 'AI_NOT_FOUND', 'AI_TIMEOUT', 'KEY_STORE_UNAVAILABLE',
  'NO_MIC', 'REC_BUSY', 'MODEL_MISSING', 'MODEL_DOWNLOAD_FAILED', 'MODEL_HASH_MISMATCH',
  'WIPE_BLOCKED',
  // 첫 바퀴 D3: AI 요청 중 문서가 바뀜, 사용자가 그만둠.
  'AI_STALE', 'AI_CANCELLED',
  // 첫 바퀴 E2: 받을 음성 모델이 아직 정해지지 않음.
  'MODEL_UNAVAILABLE',
  // 첫 바퀴 E3: 요약할 받아 적은 글이 없음, 앞서 보낸 요약이 아직 돌고 있음.
  'NO_TRANSCRIPT', 'AI_BUSY',
  // 첫 바퀴 S2: 확장자를 붙인 이름이 이미 있어 쓰지 않음.
  'NAME_TAKEN',
  // 두 번째 바퀴 N5: 머리말·꼬리말·각주·미주 안에서는 아직 되지 않는 일.
  'ZONE_UNSUPPORTED',
  // 자동 업데이트: 닿지 못함, 서명·크기·SHA 다름, 암호 창을 닫음, 앱 자리 때문에 못 바꿈, 그 밖의 실패, 녹음 중.
  'UPDATE_OFFLINE', 'UPDATE_REJECTED', 'UPDATE_CANCELLED', 'UPDATE_MOVE_APP', 'UPDATE_FAILED', 'UPDATE_BUSY',
  // 녹음 둘째 판: 시스템이 마이크를 막아 둠.
  'MIC_DENIED',
  // 마크다운 문단 종류: 이 문단은 종류를 바꿀 수 없음(겹친 목록, 밑줄 제목, 딸린 글이 있는 항목).
  'MD_BLOCK_KIND',
  // 맥 앱 옮기기: 응용 프로그램 폴더에 쓸 권한이 없음(관리자가 아님).
  'UPDATE_MOVE_DENIED',
  // 글상자의 글: 줄 간격이 좁은 글상자라, 고치면 그 아래 글이 보이지 않게 돼 그대로 두었음.
  'BOX_TOO_TIGHT',
  // 사본으로 저장: 병합·검증이 거절해 파일을 만들지 않았음.
  'SAVE_REFUSED',
  // AI 사용 한도(요청이 많거나 월 한도)에 닿았거나 결제가 막힘.
  'AI_LIMIT',
  // 한 번에 AI에 맡길 수 있는 양을 넘어 보내지 않았음.
  'AI_TOO_LONG',
  // 인쇄의 시간 제한: 프린터 서비스가 답하지 않음(목록), `lp`가 답하지 않음(보냈는지 알 수 없음).
  'PRINTER_SILENT', 'PRINT_UNSURE',
  // 이 문서에서는 AI를 껐음. 아무것도 보내지 않았다.
  'AI_OFF',
  // AI를 끈 기록이 가득 찼거나 깨져서 모든 문서를 막았음.
  'AI_OFF_FULL', 'AI_OFF_UNREAD',
  // 다른 형식으로 저장: 바꾸지 못했음, 살펴본 뒤 문서를 고쳤음.
  'CONVERT_FAILED', 'CONVERT_STALE', 'MD_PICTURE_UNSAVED', 'NO_HEADINGS', 'NO_TOC', 'NO_FILE_PANEL',
] as const;
export type ErrorCode = (typeof ERROR_CODES)[number];
export interface CmdError { code: ErrorCode; message: string }
export interface AppInfo { name: string; version: string }
/** `app_power`의 답. 알 수 없으면 `unknown`(화면은 아무것도 바꾸지 않는다). */
export type Power = 'battery' | 'mains' | 'unknown';
export type DocStatus =
  | { state: 'opening'; elapsedMs: number; stage: OpenStage }
  | {
      state: 'ready'; pageCount: number; revision: number; editable: Editability; save: SaveState; originalKept: boolean;
      /** 기록 부채에 놓일 모습 수(받은 원본 포함). 없으면 0. */
      historyCount: number;
      /** 마지막 저장에서 지난 모습을 남기지 못했다(다음 성공에 false). */
      historyFailed: boolean;
      /** 이 문서의 AI를 껐다고 적지 못한 것이 있다: 앱을 다시 켜면 풀릴 수 있다(다음에 적으면 false). */
      aiOffLost: boolean;
    }
  | { state: 'failed'; error: CmdError };
/** 이 앱에서 만든 새 문서의 표시(M3f). */
export interface NewDocInfo { untitled: boolean; blank: boolean }
/** 사본 저장의 답. `copy`는 `docOpenCopy`에 줄 번호(경로는 오지 않는다). */
export interface SavedCopy {
  copy: number;
  name: string;
  /** 새 폴더에 함께 두지 못한 그림의 수(마크다운). 없으면 0이다. */
  picturesLeft?: number;
}

/** 다른 곳에 저장의 답: 새 요약에 `SavedCopy.picturesLeft`를 덧붙인다. */
export type SavedAs = DocSummary & Pick<SavedCopy, 'picturesLeft'>;

export function isSavedCopy(v: unknown): v is SavedCopy {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const { picturesLeft = 1, ...rest } = o;
  return Object.keys(rest).sort().join() === 'copy,name' && [o.copy, picturesLeft].every((n) => Number.isInteger(n) && (n as number) > 0) && typeof o.name === 'string';
}

/** `ConvertNote`가 말하는 것의 종류. `tracked`부터 `columns`까지는 `dropped`에만 온다. */
export const CONVERT_THINGS = [
  'table', 'picture', 'box', 'shape', 'equation', 'chart', 'ole', 'form', 'headFoot', 'masterPage', 'note', 'memo', 'slot', 'link',
  'bookmark', 'field', 'number', 'ruby', 'other', 'tracked', 'script', 'history', 'signature', 'font', 'page', 'columns', 'listing', 'raised', 'pageMark',
] as const;
export type ConvertThing = (typeof CONVERT_THINGS)[number];

/** 다른 형식으로 저장하면 달라지는 것 하나. 큰 것부터 온다. */
export type ConvertNote =
  | { kind: 'text'; count: number }
  | { kind: 'lost'; what: ConvertThing; count: number }
  | { kind: 'dropped'; what: ConvertThing }
  | { kind: 'moved'; what: ConvertThing; count: number }
  | { kind: 'looks'; count: number }
  | { kind: 'pages'; from: number; to: number }
  /** 쪽은 0부터다. */
  | { kind: 'drawn'; pages: number[] }
  /** 하던 일은 하지 않고 글로만 남는 것. */
  | { kind: 'flat'; what: ConvertThing; count: number }
  /** 나뉘는 합친 칸. */
  | { kind: 'unmerged'; count: number }
  /** 문서 옆 폴더에 따로 두는 그림. */
  | { kind: 'beside'; count: number }
  | { kind: 'uncut'; count: number }
  | { kind: 'outside'; count: number };

/** `doc_convert`의 답. 바꿔 두었을 뿐 파일은 아직 쓰지 않았다. `ticket`은 저장할 때 준다. */
export interface ConvertReport {
  ticket: number;
  to: DocFormat;
  name: string;
  notes: ConvertNote[];
}

const CONVERT_KEYS: Readonly<Record<string, string>> = { text: 'count,kind', lost: 'count,kind,what', dropped: 'kind,what', moved: 'count,kind,what', looks: 'count,kind', pages: 'from,kind,to', drawn: 'kind,pages', flat: 'count,kind,what', unmerged: 'count,kind', beside: 'count,kind', uncut: 'count,kind', outside: 'count,kind' };

function isConvertNote(v: unknown): v is ConvertNote {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const count = (x: unknown) => x === undefined || (Number.isInteger(x) && (x as number) >= 0);
  return (
    typeof o.kind === 'string' && CONVERT_KEYS[o.kind] === Object.keys(o).sort().join() &&
    [o.count, o.from, o.to].every(count) &&
    (o.what === undefined || (CONVERT_THINGS as readonly unknown[]).includes(o.what)) &&
    (o.pages === undefined || (Array.isArray(o.pages) && o.pages.every((p) => count(p) && p !== undefined)))
  );
}

export function isConvertReport(v: unknown): v is ConvertReport {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  return Object.keys(o).sort().join() === 'name,notes,ticket,to' && Number.isInteger(o.ticket) && (o.to === 'hwp' || o.to === 'hwpx') && typeof o.name === 'string' && Array.isArray(o.notes) && o.notes.every(isConvertNote);
}

/** 기본 앱을 다루는 파일 종류. */
export type DocKindName = 'hwp' | 'hwpx';

/** `defaults_*`의 답. 경로도 앱 이름도 없다. `opens`는 지금 빛글로 열리는 종류, `manual`은 방금 뺐는데 사람이 시스템에서 바꿔야 하는 종류. */
export interface DefaultsStatus {
  supported: boolean;
  isDefault: boolean;
  canUndo: boolean;
  ask: boolean;
  opens: DocKindName[];
  manual: DocKindName[];
}

export function isDefaultsStatus(v: unknown): v is DefaultsStatus {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const flags = ['supported', 'isDefault', 'canUndo', 'ask'];
  const kinds = (v: unknown) => Array.isArray(v) && v.every((k) => k === 'hwp' || k === 'hwpx');
  return Object.keys(o).length === 6 && flags.every((k) => typeof o[k] === 'boolean') && kinds(o.opens) && kinds(o.manual);
}

/** `data_open`의 답. 거짓이면 아직 데이터 폴더가 없다. */
export interface DataOpened {
  opened: boolean;
}

export function isDataOpened(v: unknown): v is DataOpened {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  return Object.keys(o).join() === 'opened' && typeof o.opened === 'boolean';
}

/** 최근 문서 한 줄. 경로는 오지 않는다. `openedAt`은 유닉스 밀리초. */
export interface RecentDoc {
  id: number;
  name: string;
  openedAt: number;
}

export interface RecentList {
  enabled: boolean;
  items: RecentDoc[];
  /** 적혀 있지만 지금 찾을 수 없어 뺀 수. */
  hidden: number;
}

export function isRecentList(v: unknown): v is RecentList {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const row = (r: unknown): boolean => {
    if (typeof r !== 'object' || r === null) return false;
    const x = r as Record<string, unknown>;
    return Object.keys(x).sort().join() === 'id,name,openedAt' && Number.isInteger(x.id) && typeof x.name === 'string' && Number.isInteger(x.openedAt);
  };
  return Object.keys(o).sort().join() === 'enabled,hidden,items' && typeof o.enabled === 'boolean' && Number.isInteger(o.hidden) && Array.isArray(o.items) && o.items.every(row);
}

/**
 * `docOutside`의 답: 다른 프로그램이 열어 둔 파일을 바꿨는가. `same`은 파일을 읽어 견주어 같을 때만이다. `edited`는 바뀌었고 저장하지
 * 않은 고침도 있다. `mark`는 바깥 내용에서 만든 번호(같은 것을 두 번 알리지 않게). `busy`는 저장이 도는 중이라 보지 못했고,
 * `unread`는 파일을 읽지 못했다(까닭).
 */
export type OutsideReport =
  | { change: 'same' }
  | { change: 'changed'; mark: number }
  | { change: 'edited'; mark: number }
  | { change: 'busy' }
  | { change: 'unread'; error: CmdError };

export function isOutsideReport(v: unknown): v is OutsideReport {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const keys = Object.keys(o).sort().join();
  if (o.change === 'same' || o.change === 'busy') return keys === 'change';
  if (o.change === 'changed' || o.change === 'edited') return keys === 'change,mark' && Number.isInteger(o.mark);
  return o.change === 'unread' && keys === 'change,error' && isCmdErrorStrict(o.error);
}

/** `sessionRemember`의 탭 하나. `page`는 보던 쪽(0부터). */
export interface TabRef {
  docId: DocId;
  page: number;
}

/** 지난번에 열어 둔 탭(경로는 오지 않는다). `active`는 보고 있던 문서. */
export interface SessionRestore {
  tabs: { doc: DocSummary; page: number }[];
  active: DocId | null;
  /** 지금 찾을 수 없어 열지 않고 다음에 다시 해 보는 문서 수. */
  waiting: number;
}

export function isSessionRestore(v: unknown): v is SessionRestore {
  if (typeof v !== 'object' || v === null) return false;
  const o = v as Record<string, unknown>;
  const tab = (t: unknown): boolean => {
    if (typeof t !== 'object' || t === null) return false;
    const x = t as Record<string, unknown>;
    return Object.keys(x).sort().join() === 'doc,page' && isDocSummary(x.doc) && Number.isInteger(x.page);
  };
  return Object.keys(o).sort().join() === 'active,tabs,waiting' && (o.active === null || typeof o.active === 'string') && Number.isInteger((v as SessionRestore).waiting) && Array.isArray(o.tabs) && o.tabs.every(tab);
}

export interface DocSummary {
  docId: DocId; name: string; format: DocFormat | null;
  status: DocStatus; existing: boolean; newDoc: NewDocInfo | null;
}
export interface PageBox { index: number; width: number; height: number; pageNumber: number;
  /** 아래 여백(꼬리말 자리)이 시작하는 y. 본문은 이 위에서 끝난다. 핵심부는 늘 보낸다(없으면 아래 여백을 모르는 쪽). */
  footerTop?: number;
  /** 위 여백(머리말 자리)이 끝나는 y. 본문은 이 아래에서 시작한다. 핵심부는 늘 보낸다(N5). */
  headerBottom?: number }
export interface PagesInfo { docId: DocId; pageCount: number; pages: PageBox[] }
export interface PageSvg { docId: DocId; page: number; rev: number; svg: string }

// ---- M2 편집·저장 ----
export interface CellStep { control: number; cell: number; para: number }
export interface TextPos { section: number; para: number; offset: number; cell: CellStep[] }
/** 마크다운 문단의 종류(W2). 제목 수준은 1~6. */
export type BlockKind = { kind: 'body' } | { kind: 'heading'; value: number } | { kind: 'bullet' } | { kind: 'number' };
export type EditCmd =
  | { kind: 'InsertText'; at: TextPos; text: string }
  | { kind: 'DeleteRange'; from: TextPos; to: TextPos }
  | { kind: 'SplitParagraph'; at: TextPos }
  | { kind: 'JoinWithPrevious'; at: TextPos }
  | { kind: 'ReplaceRange'; start: TextPos; end: TextPos; text: string; expect: string }
  /** 쪽 나누기: on = `at`에서 새 쪽을 시작(문단 맨 앞이면 표시만, 가운데면 문단을 나눈다), off = 그 문단의 쪽 나눔을 지운다. */
  | { kind: 'PageBreak'; at: TextPos; on: boolean }
  /** 차례. 혼자 보낸다. `depth`는 1~7(없으면 3), `refresh`면 있는 차례를 새로 고친다. */
  | { kind: 'MakeToc'; at: TextPos; depth?: number; refresh?: boolean }
  /** 쪽 번호(혼자 온다): `pos` 0 없애기, 1~3 위(왼쪽·가운데·오른쪽), 4~6 아래, 7~10 바깥·안쪽. `style` 번호 모양(0 = 1·2·3), `dash` 양옆 줄표. */
  | { kind: 'SetPageNumber'; section: number; pos: number; style: number; dash: boolean }
  /** 용지와 여백: 구역 하나의 값을 모두 준다(바꾸지 않을 값은 `docPageSetup`이 준 것 그대로). 값의 뜻은 `PageSetup`과 같다. */
  | { kind: 'SetPage'; section: number; width: number; height: number; landscape: boolean; margins: PageMargins }
  // ---- M3c 그림 넣기 (그림 명령은 `docEdit`의 cmds에 혼자 온다) ----
  | { kind: 'InsertPicture'; at: TextPos; name: string; width: number | null; height: number | null; placement: Placement }
  | { kind: 'SetPicture'; target: PicRef; width: number | null; height: number | null; natural: boolean; dx: number; dy: number; placement: Placement | null }
  | { kind: 'DeletePicture'; target: PicRef }
  /** 본문이나 표 칸의 `at`에 빈 글상자를 넣고 커서를 그 안에 둔다. 크기는 HU(칸보다 넓으면 칸에 맞춘다). 옮기고 지우는 것은 `SetPicture`·`DeletePicture`. */
  | { kind: 'InsertBox'; at: TextPos; width: number; height: number; placement: Placement }
  /** 글상자의 선과 배경. 없는 것은 그대로 두고, 안의 값이 null이면 없앤다. 선의 null인 값은 지금 선의 것이다. */
  | { kind: 'SetBox'; target: PicRef; edge?: BoxEdge; fill?: BoxFill }
  | { kind: 'ShapePicture'; target: PicRef; crop?: PicCrop; angle?: number; flip?: PicFlip }
  // ---- M3d 글자·문단 모양과 스타일 ----
  | { kind: 'FormatChars'; start: TextPos; end: TextPos; props: CharProps }
  | { kind: 'FormatParas'; start: TextPos; end: TextPos; props: ParaProps }
  | { kind: 'ApplyStyle'; start: TextPos; end: TextPos; style: number }
  /** `docCopyFormat`이 기억한 글자·문단 모양을 그대로. 글 없는 문단에는 이어 칠 글의 모양을. 칸 여럿은 칸마다 하나씩 한 묶음으로. */
  | { kind: 'PasteFormat'; start: TextPos; end: TextPos }
  /**
   * `docCopyRich`가 기억한 글을 `at`(`after`가 있으면 그 각주 번호의 뒤)에 글자·문단 모양까지 넣는다. 문단 모양은 붙인 글뿐인 문단에만
   * 입힌다. 마지막에 기억한 `clip`이 아니면 BAD_ARGS.
   */
  | { kind: 'PasteRich'; at: TextPos; after?: number; clip: number }
  /**
   * 마크다운과 ODT에서만: 범위에 걸친 문단을 모두 그 종류로. 바꿀 수 없는 문단이 끼면 마크다운은 MD_BLOCK_KIND, ODT는 PART_LOCKED나
   * ODT_EDIT_UNSUPPORTED다(묶음 전체가 거절된다). ODT는 제목으로 바꾸지 않는다.
   */
  | { kind: 'SetBlockKind'; start: TextPos; end: TextPos; block: BlockKind }
  // ---- M3e 표 고치기 (표 명령은 `docEdit`의 cmds에 혼자 온다) ----
  | { kind: 'TableInsertRow'; table: TableRef; row: number; below: boolean }
  | { kind: 'TableInsertCol'; table: TableRef; col: number; right: boolean }
  | { kind: 'TableDeleteRows'; table: TableRef; top: number; bottom: number }
  | { kind: 'TableDeleteCols'; table: TableRef; left: number; right: number }
  | { kind: 'TableMerge'; table: TableRef; range: CellRange }
  /** into null = 합침 풀기, [줄, 칸] = 그만큼 나누기. */
  | { kind: 'TableSplit'; table: TableRef; at: CellAt; into: [number, number] | null }
  /** line: 세로 금 순번(1..=cols), delta: HU(+ 오른쪽). */
  | { kind: 'TableMoveLine'; table: TableRef; line: number; delta: number }
  /** color: "#rrggbb" 또는 null(배경 없애기). */
  | { kind: 'TableFill'; table: TableRef; range: CellRange; color: string | null }
  /** 태그가 `kind`라서 이 명령의 테두리 종류 열쇠는 `border`다(핵심부 `TableBorder.kind`의 직렬화 이름). */
  | { kind: 'TableBorder'; table: TableRef; range: CellRange; border: BorderKind; line?: BorderLine }
  /** 칸 글을 칸 높이의 위·가운데·아래에 놓는다. */
  | { kind: 'TableAlign'; table: TableRef; range: CellRange; align: CellAlign }
  /** 칸의 안 여백. null인 변은 지금 보이는 값 그대로다. */
  | { kind: 'TablePad'; table: TableRef; range: CellRange; pad: CellPad }
  /** 표가 쪽을 넘을 때 쪽마다 되풀이할 맨 위 줄 수(0 = 없애기). */
  | { kind: 'TableTitle'; table: TableRef; rows: number }
  /** 줄 `top..=bottom`의 높이(HU, 안 여백까지). 글이 더 높으면 글에 맞춰 그려진다. */
  | { kind: 'TableRowHeight'; table: TableRef; top: number; bottom: number; height: number }
  /** 범위의 칸 너비(그 세로줄 전체)나 줄 높이를 같게 나눈다. */
  | { kind: 'TableEqualize'; table: TableRef; range: CellRange; axis: EqualAxis }
  /** `docCopyCells`가 뜬 칸들을 `range`에 모양째 붙인다. 뜬 것이 한 칸이면 고른 칸마다, 고른 줄·칸이 뜬 것의 몇 배면 되풀이해서, 아니면
   * 왼쪽 위부터 한 번 넣는다(`planFill`과 같은 규칙). 그 칸에 있던 것은 없어진다. 마지막에 뜬 것이 아니면 BAD_ARGS. */
  | { kind: 'TablePaste'; table: TableRef; range: CellRange; clip: number }
  /** 뜬 칸들만 한 새 표를 만든다. 놓일 자리보다 넓으면 줄인다. */
  | { kind: 'TablePasteNew'; at: TextPos; clip: number }
  /** 표의 크기(HU, 칸을 같은 비율로)와 자리, 놓는 법. 준 것만 바뀐다. 글이 넘치는 줄은 글보다 낮아지지 않는다. 글자처럼 놓인 표에는
   * `dx`·`dy`가 뜻이 없다. */
  | { kind: 'PictureCaption'; target: PicRef; caption: CaptionSet | null }
  | { kind: 'TableCaption'; table: TableRef; caption: CaptionSet | null }
  | { kind: 'TableSet'; table: TableRef; width?: number; height?: number; dx: number; dy: number; placement?: TablePlacement }
  /** 본문의 표를 문단 `para`의 앞(`after`면 뒤)으로 옮긴다. 답의 `cells`가 옮긴 표다. */
  | { kind: 'TableMove'; table: TableRef; para: number; after: boolean }
  | { kind: 'TableCreate'; at: TextPos; rows: number; cols: number }
  | { kind: 'TableDelete'; table: TableRef }
  | ZoneCmd
  // ---- N6 각주와 미주 (넣기·지우기는 `docEdit`의 cmds에 혼자 온다) ----
  /** 본문이나 표 칸의 커서 자리에 각주를 하나 넣는다. 답의 커서가 그 번호 바로 뒤다(`zone` 붙음). `after`는 `Caret.after`. */
  | { kind: 'MakeNote'; at: TextPos; after?: number }
  /** 본문의 커서 자리에 미주를 하나 넣는다. `MakeNote`와 같다. 표 칸에는 넣지 못한다. */
  | { kind: 'MakeEndnote'; at: TextPos; after?: number }
  /** 각주 하나를 통째로 지운다. `at`이 각주 안이면 그 각주, 본문이나 표 칸이면 거기 달린 각주 `control`. */
  | { kind: 'DropNote'; at: TextPos; control?: number }
  /** 미주 하나를 통째로 지운다. `DropNote`와 같고, 각주를 가리키면 BAD_POSITION이다(`DropNote`가 미주를 가리켜도 같다). */
  | { kind: 'DropEndnote'; at: TextPos; control?: number }
  /** `at`에 달린 각주나 미주 `control`의 번호 바로 뒤에 글을 넣는다(`InsertText`는 늘 번호 앞에 넣는다). */
  | { kind: 'InsertTextAfter'; at: TextPos; control: number; text: string }
  /** 한 문단 안 `[start, end)`의 글에 메모를 단다. 혼자 온다. `text`는 앞뒤 빈 줄을 떼고 1~4,000자, 줄은 `\n`. `author`는 비어도 된다. */
  | { kind: 'AddMemo'; start: TextPos; end: TextPos; text: string; author?: string }
  /** 단 메모의 글을 바꾸거나(걸린 글은 그대로) 메모를 지운다. `at`과 `number`는 `Memo`의 `start`와 `number`다. */
  | { kind: 'SetMemo'; at: TextPos; number: number; text: string }
  | { kind: 'DropMemo'; at: TextPos; number: number }
  /**
   * 한 문단 안 `[start, end)`의 글에 링크를 걸고 파란 글자와 밑줄로 꾸민다. 혼자 온다. `address`는 웹이나 메일 주소, 또는 문서에 있는 책갈피를
   * 가리키는 `#이름`이다. 범위(커서도 된다)가 링크 하나의 안이면 그 주소만 바꾸고, 통째로 품으면 새 링크로 바꾼다. 없으면 닿은 링크를 뗀다.
   * 마크다운에서 `#이름`은 문서의 제목이다.
   */
  | { kind: 'SetLink'; start: TextPos; end: TextPos; address?: string }
  /** 글 자리에 책갈피를 단다. 혼자 온다. 이름은 앞뒤 빈칸을 떼고 1~100자이고 문서에 하나뿐이어야 한다. */
  | { kind: 'AddBookmark'; at: TextPos; name: string }
  /** 책갈피 하나를 지운다. `at`과 `name`은 `BookmarkItem`의 것이다. 글과, 그리로 가는 링크는 남는다. */
  | { kind: 'DropBookmark'; at: TextPos; name: string };
/** 책갈피 이름의 길이(글자). 핵심부 `BOOKMARK_NAME_MAX`와 같다. */
export const BOOKMARK_NAME_MAX = 100;
/** 머리말·꼬리말 만들기와 정리(N5 ④). 저마다 `docEdit`의 cmds에 혼자 온다(`InsertZoneField`는 글 명령과 섞어도 된다). */
export type ZoneCmd =
  /** `page`쪽(0부터)이 든 구역에 빈 머리말(꼬리말)을 만든다. 답의 커서가 그 처음이고, 바로 이어 친 글은 되돌리기 한 번에 함께 사라진다.
   * 이미 있으면 BAD_ARGS, 놓을 열린 문단이 없으면 PART_LOCKED, 만들어도 그 쪽에 안 보이면 ZONE_UNSUPPORTED(문서는 그대로다). */
  | { kind: 'MakeZone'; page: number; which: MarginKind }
  /** `at`(머리말·꼬리말 안의 자리)이 든 것 하나를 통째로 지운다. */
  | { kind: 'DropZone'; at: TextPos }
  /** on = 홀수 쪽용과 짝수 쪽용 둘로 나눈다(글은 같다), off = `at`의 것을 양쪽용으로 바꾸고 나머지를 지운다. */
  | { kind: 'SplitOddEven'; at: TextPos; on: boolean }
  /** 구역 첫 쪽에서 감춘다·보인다. `section`은 `ZoneInfo.section`. `firstHidden`이 'fixed'면 ZONE_UNSUPPORTED. */
  | { kind: 'HideOnFirst'; section: number; which: MarginKind; on: boolean }
  /** 지금 쪽 번호('page')나 모두 몇 쪽('pages') 필드를 넣는다. 글자 하나로 센다. 태그가 `kind`라서 열쇠는 `field`다. */
  | { kind: 'InsertZoneField'; at: TextPos; field: 'page' | 'pages' };
export interface CaretRect { page: number; x: number; y: number; height: number }
/** 본문도 표 칸도 아닌 글 자리의 종류(N5). */
export type CaretZone = 'header' | 'footer' | 'footnote' | 'endnote' | 'textBox';
/** 누른 미주의 글을 고칠 수 없는 까닭: 칸·글상자에 달림, 구역이 여럿이거나 단 너비가 다른 문서, 개체가 든 문단, 원본 서식을 지키려고 잠김. */
export type EndnoteShut = 'place' | 'layout' | 'object' | 'locked';
export interface Caret { pos: TextPos; rect: CaretRect | null;
  /** 커서가 머리말·꼬리말·각주·미주·글상자(그 안의 표 칸도) 안이면 그 종류. 본문과 표 칸이면 없다. */
  zone?: CaretZone;
  /** 커서가 이 자리에 달린 각주나 미주 번호의 뒤에 섰으면 그것(컨트롤 순번). 번호는 글자로 세지 않아 `pos`는 앞뒤가 같다. 앞이면 없다. */
  after?: number;
  /** `docHit`의 답에만: 누른 미주의 글을 고칠 수 없는 까닭. `zone`이 없으면 들어가지 못해 `pos`는 본문의 그 번호 자리다. */
  shut?: EndnoteShut }
/** `docCaret`의 답: 네모에 자리의 종류를 붙인 것. 본문과 표 칸이면 `zone`이 없다. */
export interface CaretAt extends CaretRect { zone?: CaretZone;
  /** 여기에 치면 누름틀 안에 든다. */
  slot?: true;
  /** 물은 `after`의 번호가 미주의 것이다. */
  endnote?: true }
export type MarginKind = 'header' | 'footer';
/** `docZone`의 답(N5): 그 쪽의 머리말(꼬리말)과 들어갈 자리. 있으면 핵심부가 이 쪽을 기억해, 같은 머리말 자리를 다시 물으면 이 쪽의
 * 네모를 준다. 본문·표 칸의 자리를 물으면(누르기·커서·선택·이동) 잊는다. */
export interface ZoneInfo { docId: DocId; revision: number; page: number; which: MarginKind;
  /** 이 쪽에 걸린 것이 있다(감춘 것도 있음이다). */
  exists: boolean;
  /** 누른 글자 자리(누른 곳을 주지 않았거나 감춘 쪽이면 처음 자리). 감춘 쪽이면 네모는 보이는 가장 가까운 쪽의 것이고, 없으면 null.
   * `exists`인데 null이면 표 칸 안에 놓인 것이라 들어갈 수 없다. */
  caret: Caret | null;
  /** 이 쪽의 머리말(꼬리말) 상자(쪽 px). 꼬리말 상자는 본문 아래부터 아래 여백 끝까지. */
  rect: { x: number; y: number; width: number; height: number };
  /** 적용 쪽. `caret`이 없으면 null. */
  apply: 'both' | 'odd' | 'even' | null;
  /** 그것이 놓인 구역(없으면 이 쪽의 구역)과, 앞 구역의 것을 이어받았는지. */
  section: number; inherited: boolean;
  /** 이 쪽에서 감춰졌다. */
  hidden: boolean;
  /** 글을 고칠 수 없다. `exists`가 거짓이면 보기만 하는 문서인지만 말한다. */
  locked: boolean;
  /** 잠긴 까닭: 그 구역에 종류와 적용 쪽이 같은 것이 앞에 또 있어 아직 앞엣것만 고친다(`locked`도 참). */
  later: boolean;
  // 아래 넷(④)은 핵심부가 늘 보낸다. 없는 것은 시험용 대역뿐이다.
  /** 없는 쪽에 새로 만들 수 있어 보인다(`MakeZone`). 어림이다: 정말 보이는지는 명령이 확인한다. 있으면 false. */
  canMake?: boolean;
  /** `section`의 이 종류가 홀수·짝수 쪽용으로 나뉘었다. */
  oddEven?: boolean;
  /** `section`의 첫 쪽에서 감추는가. 'fixed' = 구역 정의가 감춰 바꾸지 못한다. */
  firstHidden?: 'on' | 'off' | 'fixed';
  /** 지우기·홀짝·첫 쪽 감추기를 할 만큼 열려 있다. 없거나 `caret`이 null이면 false. */
  canArrange?: boolean }
/** 다른 문서로 서식을 옮길 때 그 문서에 같은 것이 없어 뺀 것. */
export type LeftOut = { kind: 'font'; name: string } | { kind: 'head' | 'tabs' | 'border' | 'object' };
/** 서식까지 기억한 글. `text`는 `docText`와 같다. */
export interface RichCopy { clip: number; text: string; dropped: RichDropped }
/** 모양째 기억한 칸들(`docCopyCells`). `objects`면 안에 표나 그림, 도형이 들었다. */
export interface CellsCopy { clip: number; rows: number; cols: number; objects: boolean; dropped: RichDropped }
/** 고른 범위에 있지만 옮기지 않는 것의 수. `fields`(링크·누름틀 따위)는 보이는 글만 옮긴다. */
export interface RichDropped { tables: number; pictures: number; notes: number; fields: number; others: number }
export interface EditResult { docId: DocId; revision: number; caret: Caret; pageCount: number; picture: PicRef | null; skipped: number; cells: CellSel | null;
  /** 보던 자리를 지키는 답(용지, 표의 금·줄 높이·같게·제목 줄, 그리고 이것들과 쪽 번호의 되돌리기·다시 하기): 커서·선택의 글 자리와 화면을 그대로 둔다. */
  keepCaret?: true;
  /** 커서를 지키는 묶음(`docEdit`의 `caret`)이나 그 되돌리기·다시 하기의 답: `caret`은 보낸 커서가 있던 글 자리다. 선택은 풀고 보던 곳은 그대로 둔다. */
  heldCaret?: true;
  /** 이번에 되돌리기 기록에서 사라진 앞의 고침 수(되돌리기 몇 번인가). 문서 사본이 메모리 한도를 넘으면 오래된 것부터 버린다. */
  forgot?: number;
  /** 여러 줄을 넣다가 누름틀 안이라 나누지 않고 빈칸으로 이은 줄 수(틀의 값은 한 문단이다). */
  joined?: number;
  /** 핵심부가 정말 한 명령들(하나에 하나씩). 틀 안이라 나누지 않은 줄이 있어 보낸 것과 다를 때만 있다: 글 자리는 이것으로 센다. */
  ran?: EditCmd[];
  /** `PasteFormat`·`PasteRich`가 빼고 입힌 것. */
  leftOut?: LeftOut[];
  /** 쪽 번호·머리말·꼬리말·첫 쪽 감추기를 넣고 빼는 명령, 메모가 걸린 글을 빈 글로 바꾸는 명령과 그 되돌리기·다시 하기가 민 컨트롤
   * 순번. 차례대로 하나씩 맞춘다. `caret`은 이미 맞춘 자리다. */
  shifts?: ControlShift[] }
/** `at`에 컨트롤이 끼었거나(1. 그 순번부터 뒤가 밀린다) `at`의 것이 빠졌다(-1. 그 뒤가 당겨진다). */
export interface ControlShift { at: PicRef; delta: 1 | -1 }
/** 화면의 커서가 선 글 자리(`Caret`에서 네모를 뺀 것). */
export interface CaretSpot { pos: TextPos; after?: number }
export interface SelRect { page: number; x: number; y: number; width: number; height: number }
export interface Selection { anchor: TextPos; focus: TextPos; rects: SelRect[];
  /** `Caret.zone`과 같다. */
  zone?: CaretZone }
// ---- M3c 그림 넣기 ----
export const PICTURE_MAX_BYTES = 20 * 1024 * 1024;
export const PICTURES_PAGES_MAX = 8;
export const HU_PER_PX = 75;
export const PICTURE_MIN_PX = 8;
export const PICTURE_CROP_FULL = 10_000;
export type PicFormat = 'png' | 'jpeg' | 'gif' | 'bmp';
export type Placement = 'inline' | 'wrap' | 'front';
export interface PicInfo { name: string; format: PicFormat; widthPx: number; heightPx: number; bytes: number }
export interface PicRef { section: number; para: number; cell: CellStep[]; control: number }
export interface PicItem {
  at: PicRef; anchor: TextPos; page: number; x: number; y: number; width: number; height: number;
  placement: Placement; z: number; natural: [number, number] | null; locked: boolean;
  /** 이 그림 위에 그려진 글상자들의 네모 [x, y, width, height]. */
  over: [number, number, number, number][];
  /** 그림이 아니라 글상자다. 테두리를 눌러야 골라지고, 안을 누르면 글을 고친다. */
  box?: true;
  /** 글상자 안에 놓인 그림이다. 늘 글자처럼 놓이고 캡션을 달 수 없다. */
  inBox?: true;
  /** 글상자의 지금 선과 배경. 그림이면 없다. */
  look?: BoxLook;
  /** 그림이 잘리고 돌아간 모양. 글상자면 없다. */
  shape?: PicShape;
  /** 그림의 캡션(글상자에는 없다). */
  caption?: CaptionInfo;
}
/** 원래 그림의 네 변에서 잘라 낸 몫(만분율). 변은 그림을 바로 세웠을 때 보이는 대로다. */
export interface PicCrop { left: number; top: number; right: number; bottom: number }
/** `crop`이 null이면 어디까지가 원래 그림인지 몰라 자를 수 없다. `angle`은 시계 방향으로 돌아간 각도(0~359). 먼저 뒤집고(`flip`) 그다음 돌린 모습이다. */
export interface PicShape { crop: PicCrop | null; angle: number; flip: PicFlip }
/** 캡션의 글자 수 상한. */
export const CAPTION_MAX_CHARS = 500;
export type CaptionSide = 'left' | 'right' | 'top' | 'bottom';
/** 캡션에서 바꿀 것. `text`는 번호 뒤의 한 줄이다. */
export interface CaptionSet { text?: string; side?: CaptionSide }
/** 지금 캡션. `fixed`면 글과 자리를 고칠 수 없고 없애기만 된다. */
export interface CaptionInfo { text: string; side: CaptionSide; fixed: boolean }
/** 왼쪽과 오른쪽(`horz`), 위와 아래(`vert`)를 바꾸었는가. */
export interface PicFlip { horz: boolean; vert: boolean }
export interface BoxEdge { line: BorderLine | null }
export interface BoxFill { color: string | null }
/** `fancy`는 한 가지 색이 아니라 그러데이션이나 그림, 무늬로 칠한 것이다(그때 `fill`은 null). */
export interface BoxLook { line: BorderLine | null; fill: string | null; fancy: boolean }
export interface PagePictures { docId: DocId; revision: number; pages: { page: number; pictures: PicItem[] }[] }
// ---- M3e 표 고치기 ----
export type TableRef = PicRef;
export interface CellAt { row: number; col: number }
export interface CellRange { top: number; left: number; bottom: number; right: number }
export type BorderKind = 'all' | 'outside' | 'none';
export type LineStyle = 'solid' | 'dash' | 'dot' | 'dashDot' | 'dashDotDot' | 'longDash' | 'double' | 'triple';
/** 테두리 선. null인 값은 그 표에서 가장 많이 쓰인 선의 것이다. `width`는 `BORDER_WIDTHS_MM`의 순번, `color`는 `#rrggbb`. */
export interface BorderLine { style: LineStyle | null; width: number | null; color: string | null }
/** 한글이 쓰는 테두리 굵기(mm). */
export const BORDER_WIDTHS_MM: readonly number[] = [0.1, 0.12, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.7, 1, 1.5, 2, 3, 4, 5];
export type CellAlign = 'top' | 'middle' | 'bottom';
/** 칸의 안 여백(HU, 0~`CELL_PAD_MAX_HU`). 하나는 null이 아니어야 한다. */
export interface CellPad { left: number | null; right: number | null; top: number | null; bottom: number | null }
export interface CellSel { table: TableRef; range: CellRange }
export interface TableCellBox { row: number; col: number; rowSpan: number; colSpan: number;
  x: number; y: number; w: number; h: number; minW: number; align: CellAlign; start: TextPos; end: TextPos }
/** 표를 글과 어울리는 방식: 글자처럼, 글 사이에(자리 차지), 글이 옆으로 흐르게(둘러싸기). */
export type TablePlacement = 'inline' | 'block' | 'wrap';
export interface TableItem { at: TableRef; anchor: TextPos; page: number; x: number; y: number; w: number; h: number;
  rows: number; cols: number; depth: number; placeW: number; locked: boolean;
  /** 글상자 안의 표다. 표의 자리와 크기, 제목 줄, 캡션은 바꿀 수 없다. */
  inBox?: true;
  /** 쪽을 넘으면 되풀이할 맨 위 줄 수. */
  titleRows: number;
  /** 쪽을 넘으면 나뉘는가. 거짓이면 제목 줄이 있어도 되풀이될 일이 없다. */
  splits: boolean; placement: TablePlacement; cells: TableCellBox[];
  caption?: CaptionInfo;
  /** 이 표 위에 그려진 글상자의 네모(쪽 px). 이 안을 누르면 글상자다. */
  over: [number, number, number, number][] }
export interface DocTables { docId: string; revision: number; pages: { page: number; tables: TableItem[] }[] }
export const TABLE_MAX_ROWS = 200, TABLE_MAX_COLS = 20, SPLIT_MAX = 10;
/** 칸 안 여백 한 변의 상한(20mm). */
export const CELL_PAD_MAX_HU = 5669;
/** 표 전체의 너비·높이로 받는 값(HU). */
export const TABLE_SIDE_HU = { min: 400, max: 600_000 } as const;
export const TITLE_ROWS_MAX = 10;
export type EqualAxis = 'width' | 'height';
/** 줄 높이로 정할 수 있는 값(HU). */
export const ROW_HEIGHT_MIN_HU = 200;
export const ROW_HEIGHT_MAX_HU = 56693;
export const TABLES_PAGES_MAX = 8;
/** 앱이 들고 있는 그림 파일 묶음(끌어 놓기·고르기 창). 경로는 오지 않는다. `bytes`는 파일 크기(바이트). */
export interface PickedPictures { pick: number; files: { name: string; bytes: number }[] }
// ---- M3b 찾기·바꾸기 ----
export const FIND_MAX_MATCHES = 2000;
export const FIND_RECTS_MAX = 64;
export const FIND_QUERY_MAX_CHARS = 256;
/** AI에 부탁하는 글의 길이 한도(글자 수, 핵심부 `PROMPT_MAX_CHARS`). */
export const AI_PROMPT_MAX_CHARS = 2000;
/** AI 제안을 한 번에 살피고 보이는 수(핵심부 `validate::MAX_CHANGES`). */
export const AI_CHANGES_MAX = 50;
/** 문단이 있는 자리(핵심부 `ai::ParaRef`). */
export interface ParaRef { section: number; para: number; cell: CellStep[] }
/** AI에 보내는 문단 하나. `text`는 가린 뒤의, 곧 실제로 나가는 글이다. `chars`는 가리기 전 글의 글자 수(종이에 칠할 범위의 끝). */
export interface AiPart { at: ParaRef;
  /** 고칠 문단, 고른 글의 앞뒤 문단, 표의 이름표 칸. */
  role: 'target' | 'around' | 'label';
  chars: number;
  /** 표의 값이면 그 이름표들(`parts`의 차례). `이름표: 값`으로 적는다. */
  labels: number[];
  /** 종이에서 잘 보이지 않는 글(바탕과 거의 같은 색, 읽을 수 없이 작은 글)이 들었다. */
  faint: boolean;
  text: string }
/** 짜 두고 아직 보내지 않은 것. `ai_suggest`(`brief`면 `ai_brief`)에 `prepId`를 주면 여기 적힌 글만 그대로 나간다. */
export interface AiReady { state: 'ready'; prepId: string; revision: number;
  /** 고른 글, 고른 칸들, 문서 전체, 날짜 같은 갈래, 적은 말, 커서 문단. `review`는 맞춤법과 문장 검토, `brief`는 고치지 않고 읽기만 할 문서 전체(받은 공문 정리),
   *  `fill`은 양식 채우기(`parts`는 빈칸의 이름, `request`는 붙여 넣은 자료). */
  kind: 'selection' | 'cells' | 'whole' | 'sort' | 'word' | 'caret' | 'review' | 'brief' | 'fill';
  parts: AiPart[];
  /** 고른 글(가린 뒤). `parts`에 든 글을 다시 적은 것이다. 고르지 않았으면 빈 글. */
  selection: string;
  /** 부탁하는 글(가린 뒤). */
  request: string;
  /** `parts`의 글자 수와 가린 곳의 수. */
  chars: number; masked: number;
  /** 고칠 곳이지만 잠겨서 싣지 않은 문단의 수. */
  locked: number;
  /** 양이 많다: 내용을 보이고 다시 물은 뒤에만 보낸다. */
  confirm: boolean;
  /** 문서 전체를 보내지만 살피지 않은 글(글상자, 머리말, 각주 따위)의 문단 수. `brief`가 아니면 0. */
  outside: number;
  /** 문서가 길어 이번에 싣지 않은 뒤쪽: 남은 문단의 수와 이어서 볼 자리(검토만). */
  rest?: AiRest }
export interface AiRest { count: number; at: TextPos }
/** 고칠 곳을 추리지 못했다. `word`는 부탁하는 글에서 읽은 찾을 말. */
export interface AiMiss { state: 'miss'; why: 'none' | 'zoneOnly' | 'many' | 'tooMany' | 'noTarget' | 'locked' | 'masked' | 'blank'; word?: string; count?: number }
/** `ai_prepare`의 답. */
export type AiPrepared = AiReady | AiMiss;
/** 찾는 법. 묶음 빈칸·고정폭 빈칸은 늘 보통 빈칸과 같게 본다. 없는 것은 끈 것이다. */
export interface FindOptions {
  /** 빈칸을 빼고 견준다. */
  ignoreSpace?: boolean;
  /** 대소문자를 가린다. */
  matchCase?: boolean;
  /** 끝이 숫자나 로마자면 거기 이어진 숫자·로마자가 없어야 한다. 한글에는 뜻이 없다. */
  wholeWord?: boolean }
/** 찾은 곳이 든 그릇. 캡션은 늘 잠긴 곳이다. */
export type FindZone = 'header' | 'footer' | 'footnote' | 'endnote' | 'textBox' | 'caption';
export interface FindMatch { start: TextPos; end: TextPos; text: string;
  /** 길잡이(찾은 것이 든 최상위 문단의 처음과 끝). 머리말·꼬리말이면 그것이 처음(끝으로) 보이는 쪽이고, 모르면 null. */
  page: number | null; lastPage: number | null; locked: boolean;
  /** 본문과 표 칸이면 없다. */
  zone?: FindZone;
  /** 어느 쪽에도 그려지지 않는 머리말·꼬리말이다. */
  hidden?: true }
export interface FindResult { docId: DocId; revision: number; total: number; truncated: boolean; matches: FindMatch[] }
export interface FindRange { start: TextPos; end: TextPos }
export interface FindRects { docId: DocId; revision: number; rects: SelRect[][] }
// ---- K1 공문 표기 검사 ----
export type CheckRule = 'date' | 'weekday' | 'time' | 'item' | 'attach' | 'end';
/** 찾은 곳 하나. `fix`가 null이면 알리기만 한다. `sure`면 "모두 고치기"에 든다. */
export interface CheckFinding {
  id: number; rule: CheckRule; start: TextPos; end: TextPos; text: string; message: string; fix: string | null;
  sure: boolean; page: number | null; lastPage: number | null; locked: boolean;
}
export interface CheckResult { docId: DocId; revision: number; total: number; findings: CheckFinding[] }
/** 양식의 채울 곳 하나(핵심부 `form::FormBlank`): 이름이 있는 빈 칸, 빈 누름틀, 쌍점으로 끝난 글의 뒤. 값은 `at`에 넣는다(`pad`면 앞에 빈칸 하나를 붙여). */
export interface FormBlank { at: TextPos; kind: 'cell' | 'slot' | 'tail'; names: string[]; pad: boolean }
/** 찾은 값. `blank`는 `FormSheet.blanks`의 차례. `sure`가 거짓이면 자료에 적힌 그대로가 아니다. */
export interface FormFill { blank: number; value: string; sure: boolean }
/** 양식의 빈칸과 자료에서 규칙이 찾은 값(`form_read`). `unclear`는 같은 이름이 여러 곳이라 고르지 못한 이름, `spare`는 문서에 없는 이름,
 *  `over`는 붙여 넣은 표의 값 가운데 목록의 줄이 모자라 넣지 못한 수. */
export interface FormSheet { docId: DocId; revision: number; blanks: FormBlank[]; locked: number; fills: FormFill[]; unclear: string[]; spare: string[]; over: number }
/** AI가 찾은 값(`ai_fill`). `blank`는 같은 `revision`의 `form_read`의 차례다. */
export interface FormFilled { docId: DocId; revision: number; fills: FormFill[]; note: string; dropped: number }
/** 받은 문서의 메모 하나. `quote`는 메모가 걸린 글(앞부분만). 커서가 갈 수 없는 자리면 `start`·`end`·`page`가 null이다. */
export interface Memo { author: string; text: string; quote: string; start: TextPos | null; end: TextPos | null; page: number | null; number: number; noEdit?: MemoFixed; noDrop?: MemoFixed }
/** 메모를 고치거나 지울 수 없는 까닭: 자리(본문과 본문 표의 칸이 아니거나 여러 문단에 걸침), 잠긴 문단, 글 말고 다른 것이 든 메모, 댓글로 이어진 메모. */
export type MemoFixed = 'place' | 'locked' | 'rich' | 'reply';
/** 문서 차례의 메모. 너무 많으면 앞의 것만 담고 `total`이 더 크다. */
export interface DocMemos { docId: DocId; revision: number; total: number; memos: Memo[] }
/** 책갈피 하나. 커서를 둘 수 없는 자리면 `at`이, 재지 못하면 `page`(0부터)가 null이다. `fixed`면 지울 수 없다. */
export interface BookmarkItem { name: string; at: TextPos | null; page: number | null; fixed?: true }
/** 문서 차례의 책갈피. 너무 많으면 앞의 것만 담고 `total`이 더 크다. */
export interface DocBookmarks { docId: DocId; revision: number; total: number; bookmarks: BookmarkItem[] }
/** 마크다운 원문 한 줄. `para`는 그 줄이 든 본문 문단(빈 줄처럼 문단에 들지 않으면 없다), `changed`는 연 때의 파일과 달라진 문단의 줄인가. */
export interface SourceLine { text: string; para?: number; changed: boolean }
/** 마크다운 원문 보기(`doc_source`): 지금 저장하면 파일에 적힐 글. `more`는 너무 길어 싣지 않은 줄 수. */
export interface DocSource { docId: DocId; revision: number; lines: SourceLine[]; more: number }
/** 받은 문서에서 규칙으로 찾은 기한(`doc_dues`) 하나. `text`는 적힌 날짜 글 그대로, `label`은 둘레의 글(칸이면 이름표 칸의 글), `span`이면 기간. */
export interface DocDue { start: TextPos; end: TextPos; text: string; label: string; span: boolean; sure: boolean }
/** 문서 차례. `total`은 실제 수, `sureTotal`은 그 가운데 기한(`sure`)의 수, `outside`는 글상자·머리말·꼬리말·각주처럼 살피지 않은 글 문단 수. */
export interface DocDues { docId: DocId; revision: number; total: number; sureTotal: number; dues: DocDue[]; outside: number }
/** 문서에서 잘라 낸 글과 그 자리(핵심부 `ai::digest::Quote`). */
export interface BriefQuote { start: TextPos; end: TextPos; text: string }
/** AI가 정리한 할 일 하나. `what`만 AI가 적은 글이고 나머지는 문서에서 잘라 낸 글이다. */
export interface BriefAsk {
  what: string;
  /** 그 일을 하라고 적은 곳. */
  quote?: BriefQuote;
  who?: BriefQuote;
  due?: DocDue;
  /** 낼 곳이나 방법. */
  where?: BriefQuote;
  /** `due`가 규칙이 찾은 날짜 그대로인가. 거짓이면 AI가 문서에서 고른 글이다. */
  ruled: boolean;
  /** 근거를 문서에서 찾았다. 거짓이면 기한, 담당, 낼 곳이 없다. */
  grounded: boolean }
/** 공문 정리(`ai_brief`)의 답. 자리는 모두 `revision`의 것이다. `gist`(요지)는 AI가 적은 글이고 없으면 빈 글, `others`는 규칙이 찾은 기한 가운데
 *  할 일이 붙지 않은 것, `more`는 한도를 넘어 살피지 않은 할 일의 수. */
export interface DocBrief { docId: DocId; revision: number; from?: BriefQuote; title?: BriefQuote; gist: string; asks: BriefAsk[]; others: DocDue[]; more: number; outside: number }
/** 채울 곳(누름틀) 하나. `start`와 `end`가 같으면 비었고, 다르면 그 사이가 값이다. `moved`가 거짓이면 그쪽으로 더 갈 곳이 없어 물은 자리의
 *  채울 곳을 준 것이다. `index`는 문서 차례(1부터), `left`는 빈 곳의 수, `ready`는 그 가운데 지금 칠 수 있는 것의 수(이번에 채운 틀에 맞붙은 빈
 *  틀은 저장하고 다시 열어야 칠 수 있다). `skips`면 여러 칸짜리 표에서 물었는데 이곳이 칸의 차례를 어긴다: 그 표에 다음 칸이
 *  있는데 표 밖이거나, 물은 쪽에 없어 처음부터 다시 찾은 빈 곳이다. 채울 곳이 각주나 미주 번호의 바로 뒤에서 시작하면 `after`가 그 번호다
 *  (`Caret.after`). 거기에 커서를 둘 때 함께 말해야 친 글이 틀 안에 든다. */
export interface SlotAt { start: TextPos; end: TextPos; moved: boolean; guide: string; filled: boolean; index: number; total: number; left: number; ready: number; skips: boolean; after?: number }
/** 누른 자리의 링크. `url`은 브라우저(메일 프로그램)에 넘길 주소이고, 열지 않을 주소(파일·책갈피·다른 프로그램)면 null이다.
 *  `host`는 웹 주소를 열 때 실제로 가는 곳(호스트와 포트), `odd`는 웹·메일 주소이지만 가는 곳을 헷갈리게 적혀 열지 않는 것. */
export interface LinkAt { address: string; url: string | null; host: string | null; odd: boolean;
  /** 책갈피로 가는 링크(`#이름`)의 책갈피 자리. 문서에 없으면 없다. */
  to?: TextPos }
export type Motion = 'left' | 'right' | 'up' | 'down' | 'lineStart' | 'lineEnd' | 'docStart' | 'docEnd' | 'wordLeft' | 'wordRight';
export interface Moved { pos: TextPos; rect: CaretRect | null; preferredX: number | null;
  /** `Caret.zone`·`Caret.after`와 같다. */
  zone?: CaretZone; after?: number }
/** 각주를 넣거나 지울 수 없는 까닭: 자리(칸 안의 표·글상자·머리말 따위, 각주를 적지 않는 형식), 잠긴 문단, 번호를 다르게 매긴 문서. */
export type NoNote = 'place' | 'locked' | 'numbers';
/** 미주를 넣거나 지울 수 없는 까닭. `layout`은 미주의 글도 고칠 수 없는 문서다(구역이 여럿이거나 단 너비가 서로 다르다). */
export type NoEndnote = NoNote | 'layout';
/** 고른 글에 메모를 달 수 없는 까닭: 자리(칸 안의 표·글상자·각주·머리말 따위), 잠긴 문단, 여러 문단, 이미 메모가 있는 글, 링크나 누름틀에 반만 걸친 글(hwp), 달지 못하는 형식. */
export type NoMemo = 'place' | 'locked' | 'many' | 'taken' | 'crossed' | 'format';
export type NotEditableReason = 'DISTRIBUTION' | 'OLD_FORMAT' | 'HWPX_NOT_READY' | 'NOT_PRESERVABLE';
export interface Editability { editable: boolean; reason: NotEditableReason | null }
export type SaveReason = 'READ_ONLY' | 'CHANGED_ON_DISK' | 'TEMP_FOLDER' | 'MISSING' | 'NO_LOCATION'
  | 'VERIFY_FAILED' | 'MERGE_FAILED' | 'WRITE_FAILED' | 'ARCHIVE_FAILED';
export type SaveState =
  | { state: 'saved' } | { state: 'pending' } | { state: 'saving' }
  | { state: 'needsLocation'; reason: SaveReason } | { state: 'problem'; reason: SaveReason };
export interface FileReport { size: number; sha256: string; pageCount: number; paragraphs: string[] }
export type AlterOp = 'makeReadOnly' | 'appendByte' | 'remove';

/** 고칠 수 없는 이유의 문구. 핵심부 `protocol::not_editable_message`와 같은 표. */
export const NOT_EDITABLE_TEXT: Record<NotEditableReason, string> = {
  DISTRIBUTION: '배포용 문서라 고칠 수 없습니다.',
  OLD_FORMAT: '옛 형식(hwp 3.0·hml)은 보기만 됩니다. /hwpx로 저장하면 고칠 수 있는 파일이 생깁니다.',
  HWPX_NOT_READY: 'hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다.',
  NOT_PRESERVABLE: '이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다.',
};

/** 저장 이유의 문구. 핵심부 `protocol::save_reason_message`와 같은 표. */
export const SAVE_REASON_TEXT: Record<SaveReason, string> = {
  READ_ONLY: '읽기 전용이라 그 자리에 저장할 수 없습니다. 다른 곳에 저장해 주세요.',
  CHANGED_ON_DISK: '다른 프로그램이 이 파일을 바꿨습니다. 덮어쓰지 않았습니다. 다른 곳에 저장해 주세요.',
  TEMP_FOLDER: '메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요.',
  MISSING: '파일이 옮겨졌거나 지워졌습니다. 다른 곳에 저장해 주세요.',
  NO_LOCATION: '저장할 곳이 정해지지 않은 문서입니다. 다른 곳에 저장해 주세요.',
  VERIFY_FAILED: '저장본을 확인하다 차이를 찾아 저장하지 않았습니다. 받은 파일은 그대로입니다.',
  MERGE_FAILED: '원본을 보존하며 저장할 수 없는 변경입니다. 받은 파일은 그대로입니다.',
  WRITE_FAILED: '파일을 쓰지 못했습니다. 받은 파일은 그대로입니다.',
  ARCHIVE_FAILED: '받은 원본을 보관하지 못해 저장하지 않았습니다.',
};

// ---- M3d 글자·문단 모양과 스타일 ----
export const SIZE_MIN_HU = 100, SIZE_MAX_HU = 409_600, SPACING_MIN = -50, SPACING_MAX = 50,
  RATIO_MIN = 50, RATIO_MAX = 200, LINE_PCT_MAX = 500, INDENT_MAX_HU = 20_000, MARGIN_MAX_HU = 20_000, LEVEL_MAX = 7;
export const USED_COLORS_MAX = 4;
export const FIXED_FONTS = ['함초롬바탕', '함초롬돋움', '맑은 고딕', '바탕', '돋움', '굴림', '궁서', '나눔고딕', '나눔명조', '고운바탕', '고운돋움',
  'Pretendard', '휴먼명조', 'HY헤드라인M', 'HY견고딕'] as const;
export interface CharProps { font?: string | null; size?: number | null; bold?: boolean | null; italic?: boolean | null;
  underline?: boolean | null; color?: string | null; spacing?: number | null; ratio?: number | null;
  /** 취소선. 마크다운에서는 표시(`~~`), 한글 문서에서는 글자 모양이다. */
  strike?: boolean | null;
  /** 형광펜(글자의 음영 색, 한글 문서만): `#rrggbb` 또는 지우기 `none`. 검정과 흰색은 BAD_ARGS. */
  shade?: string | null;
  /** 줄 안 코드(마크다운만. 다른 형식은 BAD_ARGS). */
  code?: boolean | null }
export type Align = 'left' | 'center' | 'right' | 'justify' | 'distribute' | 'split';
export type LineSpacing = { kind: 'percent'; value: number } | { kind: 'fixed'; value: number };
export type HeadSet = { kind: 'off' } | { kind: 'bullet'; value: number } | { kind: 'number'; value: number } | { kind: 'level'; value: number };
export interface ParaProps { align?: Align | null; lineSpacing?: LineSpacing | null; indent?: number | null;
  marginLeft?: number | null; marginRight?: number | null; spaceBefore?: number | null; spaceAfter?: number | null; head?: HeadSet | null }
export type LineSpacingVal = LineSpacing | { kind: 'other' };
export type HeadKind = 'none' | 'bullet' | 'number' | 'outline';
/** 형광펜이 없음(`CharProps.shade`·`CharVals.shade`). null은 "여러 값"이다. */
export const NO_SHADE = 'none';
export interface CharVals { font: string; size: number; bold: boolean; italic: boolean; underline: boolean; color: string; spacing: number; ratio: number;
  strike: boolean;
  /** 형광펜(음영) 색. 없으면 `none`. 화면에 보이지 않는 검정과 흰색도 `none`이다. */
  shade: string }
export type CharMix = { [K in keyof CharVals]: CharVals[K] | null };
export interface ParaVals { align: Align; lineSpacing: LineSpacingVal; indent: number; marginLeft: number; marginRight: number;
  spaceBefore: number; spaceAfter: number; head: HeadKind; level: number }
export type ParaMix = { [K in keyof ParaVals]: ParaVals[K] | null };
export interface FormatState { docId: DocId; revision: number; chars: CharMix; charsFirst: CharVals;
  paras: ParaMix; parasFirst: ParaVals; style: number | null; locked: boolean;
  /** 범위의 첫 문단이 쪽 나누기로 새 쪽에서 시작한다. */
  pageBreak: boolean;
  /** 마크다운과 ODT: 범위 문단들의 종류. 바꿀 수 없는 문단이 끼거나 서로 다르면, 그리고 다른 형식에서는 없다. */
  block?: BlockKind;
  /** 마크다운: 범위(커서면 앞 글자)의 글이 모두 취소선(줄 안 코드)인가. 다른 형식에서는 없다. */
  strike?: boolean; code?: boolean;
  /** 범위의 첫 자리에 각주를 넣을 수 없는 까닭. 넣을 수 있으면 없다. */
  noNote?: NoNote;
  /** 범위의 첫 자리에 미주를 넣을 수 없는 까닭. 넣을 수 있으면 없다. */
  noEndnote?: NoEndnote;
  /** 고른 글에 메모를 달 수 없는 까닭. 달 수 있으면 없다. 커서뿐이면 그 자리만 보고 답한다. */
  noMemo?: NoMemo;
  /** 커서가 형광펜을 칠한 글의 안(가장자리는 아니다)에 있으면 그 문단에서 같은 색으로 이어진 글자 `[처음, 끝)`. */
  shadeRun?: [number, number];
  /** 범위(커서면 그 앞뒤 글자)에 한컴에서 칠한 형광펜이 있다. 지키기만 하고 지우지 못한다. */
  penMark?: true;
  /** 스타일을 입힐 수 있는 문단이 범위에 하나도 없다: 글만 고칠 수 있는 표의 칸, 표 안의 표, 머리말·꼬리말·각주·글상자, `locked`. */
  noStyle?: true;
  /** 범위(커서면 그 자리)에 닿은 링크가 하나뿐이면 그 주소(책갈피면 `#이름`). `SetLink`가 바꾸거나 떼는 것이다. */
  link?: string }
/** 물은 쪽이 든 구역의 쪽 번호(N2). `pos` 0이면 없다. `locked`: 바꿀 수 없다. */
export interface PageNumberState { docId: DocId; revision: number; section: number; pos: number; style: number; dash: boolean; locked: boolean }
/** 용지 여백(HWPUNIT). `gutter`는 제본 여백. */
export interface PageMargins { left: number; right: number; top: number; bottom: number; header: number; footer: number; gutter: number }
/** 물은 쪽이 든 구역의 지금 용지와 여백(HWPUNIT). 폭·높이는 세로로 놓았을 때의 크기이고 가로면 서로 바꿔 쓴다. */
export interface PageSetup { docId: DocId; revision: number; section: number;
  /** 문서의 구역 수. */
  sections: number;
  width: number; height: number; landscape: boolean;
  margins: PageMargins;
  /** 물은 쪽에서 본문이 실제로 놓인 자리(쪽 px, `PageBox`와 같다). */
  body: { x: number; y: number; width: number; height: number };
  /** 맞쪽 제본의 짝수 쪽이라 왼쪽·오른쪽 여백이 서로 바뀌어 놓였다. */
  mirrored: boolean;
  /** 이 구역 본문에서 본문 폭보다 넓은 표의 수. */
  wide: number;
  /** 바꿀 수 없다(보기만 하는 문서이거나, 원본에 용지 값을 심거나 본문 줄을 새 폭에 맞출 수 없는 구역). */
  locked: boolean }
/** 용지 폭·높이의 최대(5m)와 본문 폭·높이의 최소(30mm). 벗어나면 `BAD_ARGS`. */
export const PAGE_MAX_HU = 1417323;
export const BODY_MIN_HU = 8504;
export interface DocFont { name: string; drawn: string }
export interface DocCatalog { docId: DocId; revision: number; styles: { id: number; name: string }[]; fonts: string[];
  /** 글에 쓰인 한글 글꼴만(고정 후보와, 글꼴 표에만 있는 것은 없다). `drawn`은 그 글꼴로 그린 쪽 SVG에 적히는 첫 이름. */
  docFonts: DocFont[]; colors: string[]; bullet: number | null; numbering: number | null; fontAddable: boolean }
/** 알약의 저장 상태 글. */
export const SAVE_STATE_LABEL: Record<SaveState['state'], string> = {
  saved: '저장됨',
  pending: '고치는 중',
  saving: '저장 중',
  needsLocation: '저장할 곳 필요',
  problem: '문제',
};

// ---- M3g 지난 모습과 기록 부채 ----
export type HistorySource = 'typed' | 'replace' | 'restore' | 'revert' | 'ai' | 'check';
export interface HistoryEntry { version: number; atMs: number; size: number; sources: HistorySource[]; original: boolean; readable: boolean; current: boolean }
export interface HistoryList { docId: DocId; entries: HistoryEntry[] }
export interface HistorySvg { docId: DocId; version: number; page: number; pageCount: number; svg: string }
/** `rec_audio`의 답(두 번째 바퀴 H1): 16kHz 한 채널 16비트 WAV 조각(base64). `ms`는 실제로 담긴 길이(끝을 넘은 자리면 0). */
export interface RecAudio { wav: string; fromMs: number; ms: number; totalMs: number }

/** `rec_edit`가 받는 고침 한 줄(R3b). `was`는 화면이 보던 글이다(그사이 달라졌으면 고치지 않는다). */
export interface LineEdit { line: number; was: string; text: string }
/** `rec_edit`의 답. `word`는 고친 낱말과 바뀐 곳의 수(손수 고친 곳까지), `undo`는 함께 바뀐 곳만 되돌리는 고침이다. */
export interface RecEdited {
  recId: string;
  lines: { startMs: number; endMs: number; text: string }[];
  word: { from: string; to: string; count: number } | null;
  undo: LineEdit[];
}
export type DiffKind = 'added' | 'changed' | 'removed';
export interface DiffMark { kind: DiffKind; at: TextPos; page: number; y: number; height: number }
/** 저장 알약의 "글 바뀐 곳"(`history_count`). `count`는 `/바뀐 곳`의 수의 합, 셀 수 없으면 null. `same`은 파일이 받은 원본과 바이트까지 같다. */
export interface HistoryCount { docId: DocId; revision: number; same: boolean; count: number | null }
export interface HistoryDiff { docId: DocId; version: number; revision: number; tooMany: boolean; added: number; changed: number; removed: number; marks: DiffMark[] }
export interface HistoryRestored { summary: DocSummary; before: number; targetAtMs: number }

export interface Backend {
  appInfo(): Promise<AppInfo>;
  appPower(): Promise<{ power: Power }>;
  docList(): Promise<DocSummary[]>;
  docStatus(docId: DocId): Promise<DocSummary>;
  docPages(docId: DocId): Promise<PagesInfo>;
  pageSvg(docId: DocId, page: number): Promise<PageSvg>;
  docClose(docId: DocId): Promise<void>;
  openDialog(): Promise<DocSummary[]>; // 브라우저에서는 []
  devOpenPath(path: string): Promise<DocSummary>; // Tauri에서는 FORBIDDEN
  onDocsAdded(cb: (docs: DocSummary[]) => void): () => void; // 브라우저에서는 아무 일도 안 하는 해제 함수
  // ---- M2 편집·저장 ----
  /** `caret`(지금 커서)을 주면 커서를 지키는 묶음이다(모두 바꾸기): 결과 커서가 고친 곳이 아니라 그 자리다(`heldCaret`). */
  docEdit(docId: DocId, cmds: EditCmd[], caret?: CaretSpot): Promise<EditResult>;
  /** `caret`은 지금 커서다. 커서를 지키는 묶음을 되돌릴 때만 쓰인다. */
  docUndo(docId: DocId, caret?: CaretSpot): Promise<EditResult | null>;
  docRedo(docId: DocId, caret?: CaretSpot): Promise<EditResult | null>;
  docCompose(docId: DocId, at: TextPos, text: string, after?: number): Promise<EditResult>;
  docHit(docId: DocId, page: number, x: number, y: number): Promise<Caret | null>;
  docCaret(docId: DocId, pos: TextPos, after?: number): Promise<CaretAt | null>;
  docSelect(docId: DocId, anchor: TextPos, focus: TextPos): Promise<Selection>;
  /** `extend`는 선택을 넓히는 이동이다. 위아래가 `pos`의 목록(본문의 구역이나 칸)을 떠나지 않고 거기 놓인 표를 통째로 지난다. */
  docMove(docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null, after?: number, extend?: boolean): Promise<Moved>;
  docText(docId: DocId, from: TextPos, to: TextPos): Promise<string>;
  docRevertOriginal(docId: DocId): Promise<DocSummary>;
  // ---- M3g 지난 모습(모습 번호 0 = 받은 원본) ----
  historyList(docId: DocId): Promise<HistoryList>;
  historyPageSvg(docId: DocId, version: number, page: number): Promise<HistorySvg>;
  historyDiff(docId: DocId, version: number): Promise<HistoryDiff>;
  historyCount(docId: DocId): Promise<HistoryCount>;
  historyClose(docId: DocId): Promise<void>;
  historyRestore(docId: DocId, version: number): Promise<HistoryRestored>;
  // ---- M3b 찾기·바꾸기 ----
  /** `skip`: 앞에서부터 이만큼은 세기만 하고 그 뒤의 것을 준다(받은 것이 전부가 아닐 때 이어 받는다). */
  docFind(docId: DocId, query: string, options?: FindOptions, skip?: number): Promise<FindResult>;
  /** `pages`(처음과 끝)는 보고 있는 쪽이다: 머리말·꼬리말은 그 쪽마다의 네모를 준다. */
  docFindRects(docId: DocId, ranges: FindRange[], pages?: [number, number]): Promise<FindRects>;
  // ---- K1 공문 표기 검사 ----
  docCheck(docId: DocId): Promise<CheckResult>;
  /** 문서의 메모(읽기만). */
  docMemos(docId: DocId): Promise<DocMemos>;
  /** 문서의 책갈피. */
  docBookmarks(docId: DocId): Promise<DocBookmarks>;
  docDues(docId: DocId): Promise<DocDues>;
  /** 마크다운 문서의 원문(읽기만). 다른 형식이면 `BAD_ARGS`. */
  docSource(docId: DocId): Promise<DocSource>;
  /**
   * `from`(없으면 문서의 처음)에서 다음(1)·앞(-1) 채울 곳. `empty`면 빈 곳만 찾고(끝까지 없으면 처음부터 다시), 아니면 `from`이 채울 곳의
   * 안일 때만 답한다. 없으면 null. 문서를 바꾸지 않는다. `enter`면 답한 곳(`moved`)으로 커서를 옮긴다는 뜻이다: 틀에 맞붙은 글을 덮어쓰던
   * 자리를 잊어, 이어 친 글이 그 틀에 든다. 묻기만 하면(남은 수 세기) 거짓이다. `start`는 고른 글의 시작이고 그때 `from`은 끝이다: 채울 곳의 값을
   * 통째로 골랐으면 거기에서부터 찾는다(값의 끝은 맞붙은 뒤 틀의 자리이기도 하다).
   */
  docSlot(docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean, enter: boolean, start?: TextPos): Promise<SlotAt | null>;
  /** 쪽 `page`의 `x`,`y`(쪽 px)에 보이는 링크. 없으면 null. */
  docLinkAt(docId: DocId, page: number, x: number, y: number): Promise<LinkAt | null>;
  // ---- M3c 그림 넣기 ----
  picPut(docId: DocId, bytes: Uint8Array): Promise<PicInfo>; // base64로 바꿔 pic_put
  docPictures(docId: DocId, pages: number[]): Promise<PagePictures>;
  // ---- M3e 표 고치기 ----
  tables(docId: DocId, pages: number[]): Promise<DocTables>;
  // ---- M3d 글자·문단 모양과 스타일 ----
  docFormat(docId: DocId, start: TextPos, end: TextPos): Promise<FormatState>;
  /** 이 자리의 글자·문단 모양을 핵심부에 기억시킨다(`PasteFormat`이 쓴다). 앱에 하나만 기억한다. */
  docCopyFormat(docId: DocId, start: TextPos, end: TextPos): Promise<void>;
  /**
   * 고른 글을 글자·문단 모양까지 핵심부에 기억시킨다(`PasteRich`가 쓴다). 앱에 하나만 기억한다. `revision`이 지금 문서의 것이 아니거나,
   * 너무 길거나, 모양을 옮길 수 없는 형식이면 null.
   */
  docCopyRich(docId: DocId, revision: number, from: TextPos, to: TextPos): Promise<RichCopy | null>;
  /** 고른 칸들을 모양째 핵심부에 기억시킨다(`TablePaste`·`TablePasteNew`가 쓴다). 앱에 하나만 기억한다. 기억할 수 없으면 null(`docCopyRich`와 같다). */
  docCopyCells(docId: DocId, revision: number, table: TableRef, range: CellRange): Promise<CellsCopy | null>;
  docCatalog(docId: DocId): Promise<DocCatalog>;
  docPageNumber(docId: DocId, page: number): Promise<PageNumberState>;
  docPageSetup(docId: DocId, page: number): Promise<PageSetup>;
  /** `at`은 누른 곳(쪽 px). 없으면 처음 자리를 준다. */
  docZone(docId: DocId, page: number, which: MarginKind, at?: { x: number; y: number }): Promise<ZoneInfo>;
  saveAsDialog(docId: DocId): Promise<SavedAs | null>; // 브라우저에서는 null
  /** 사본으로 저장(원본 문서는 그대로). 취소했거나 브라우저면 null. */
  saveCopyDialog(docId: DocId): Promise<SavedCopy | null>;
  /** 다른 형식(hwp와 hwpx 사이)으로 바꿔 두고 달라지는 것을 알린다. 파일은 쓰지 않는다. */
  docConvert(docId: DocId, to: DocFormat): Promise<ConvertReport>;
  /** 바꿔 둔 것을 저장할 곳을 묻고 쓴다. 취소했거나 브라우저면 null. 그사이 고쳤으면 `CONVERT_STALE`. */
  saveConvertDialog(docId: DocId, ticket: number): Promise<SavedCopy | null>;
  /** 저장한 사본을 연다. 파일이 없어졌으면 NOT_FOUND. */
  docOpenCopy(copy: number): Promise<DocSummary>;
  /** 열어 둔 탭 목록을 핵심부가 적어 둔다(탭이 바뀔 때마다). */
  sessionRemember(tabs: TabRef[], active: DocId | null, settled: boolean): Promise<void>;
  /** 지난번에 열어 둔 탭을 연다(실행마다 한 번). */
  sessionRestore(): Promise<SessionRestore>;
  /** 문서의 파일이 바깥에서 바뀌었는가. */
  docOutside(docId: DocId): Promise<OutsideReport>;
  /** 바뀐 파일을 다시 읽는다. 저장하지 않은 고침이 있으면 RESTORE_BLOCKED. */
  docReload(docId: DocId): Promise<DocSummary>;
  /** 최근 문서 목록(새 것 먼저). 파일을 보지 않고 바로 온다. */
  recentList(): Promise<RecentList>;
  /** 파일이 있는지 확인한 목록(없는 것이 빠짐). 늦을 수 있다. */
  recentCheck(): Promise<RecentList>;
  /** 목록의 문서를 연다. 파일이 없어졌으면 NOT_FOUND. */
  recentOpen(id: number): Promise<DocSummary>;
  /** 목록에서만 뺀다(파일은 그대로). 아래 셋은 바뀐 목록을 준다. */
  recentRemove(id: number): Promise<RecentList>;
  recentClear(): Promise<RecentList>;
  /** 끄면 적어 둔 것도 지운다. */
  recentSetEnabled(enabled: boolean): Promise<RecentList>;
  devCopyFixture(src: string, dst: string): Promise<void>; // Tauri에서는 FORBIDDEN
  devInspectFile(path: string): Promise<FileReport>;
  devAlterFile(path: string, op: AlterOp): Promise<void>;
  devSaveAs(docId: DocId, path: string): Promise<DocSummary>;
}

// ---- 타입 가드 ----
//
// 엄격(strict): 키 집합이 정확히 같아야 한다(여분 필드도 거절). 계약 시험이 Rust 쪽 직렬화와 한 글자도
// 다르지 않은지 가리는 데 쓴다. `isDocSummary` 등은 모두 엄격하다.
// 관대(lenient): 필요한 필드만 본다. 실행 중 화면(`backend.ts`)이 핵심부 오류를 알아볼 때 쓰는
// `isCmdError`뿐이다. 핵심부가 오류 객체에 필드를 더해도 화면이 오류를 "내부 오류"로 잘못 읽지 않게 한다.

const FORMATS: readonly string[] = ['hwp', 'hwpx', 'hwp3', 'hml', 'md', 'odt'];
const STAGES: readonly string[] = ['queued', 'reading', 'layout'];
const PIC_FORMATS: readonly string[] = ['png', 'jpeg', 'gif', 'bmp'];
const PLACEMENTS: readonly string[] = ['inline', 'wrap', 'front'];
const ALIGNS: readonly string[] = ['left', 'center', 'right', 'justify', 'distribute', 'split'];
const NO_NOTES: readonly string[] = ['place', 'locked', 'numbers'] satisfies NoNote[];
const NO_ENDNOTES: readonly string[] = [...NO_NOTES, 'layout'];
const NO_MEMOS: readonly string[] = ['place', 'locked', 'many', 'taken', 'crossed', 'format'] satisfies NoMemo[];
const MEMO_FIXED: readonly string[] = ['place', 'locked', 'rich', 'reply'] satisfies MemoFixed[];
const CARET_ZONES: readonly string[] = ['header', 'footer', 'footnote', 'endnote', 'textBox'] satisfies CaretZone[];
const ENDNOTE_SHUTS: readonly string[] = ['place', 'layout', 'object', 'locked'] satisfies EndnoteShut[];
const MARGIN_KINDS: readonly unknown[] = ['header', 'footer'] satisfies MarginKind[];
const APPLY_PAGES: readonly unknown[] = ['both', 'odd', 'even', null] satisfies ZoneInfo['apply'][];
const FIRST_HIDDEN: readonly unknown[] = [undefined, 'on', 'off', 'fixed'] satisfies ZoneInfo['firstHidden'][];
const HEAD_KINDS: readonly string[] = ['none', 'bullet', 'number', 'outline'];

type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const isStr = (v: unknown): v is string => typeof v === 'string';
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const isUint = (v: unknown): v is number => isNum(v) && Number.isInteger(v) && v >= 0;
const isInt = (v: unknown): v is number => isNum(v) && Number.isInteger(v);

/** 키 집합이 `keys`와 정확히 같은가. */
function hasExactKeys(v: Rec, keys: readonly string[]): boolean {
  const own = Object.keys(v);
  return own.length === keys.length && keys.every((k) => Object.prototype.hasOwnProperty.call(v, k));
}

/** 선택 칸 가운데 값이 있는 것(`hasExactKeys`에 더한다). */
const given = (v: Rec, keys: readonly string[]): string[] => keys.filter((k) => v[k] !== undefined);

function checkCmdError(v: unknown, strict: boolean): v is CmdError {
  return (
    isRec(v) &&
    (!strict || hasExactKeys(v, ['code', 'message'])) &&
    isStr(v.code) &&
    (ERROR_CODES as readonly string[]).includes(v.code) &&
    isStr(v.message)
  );
}

/** 관대한 확인(여분 필드 허용). 실행 중 화면이 쓴다. */
export function isCmdError(v: unknown): v is CmdError {
  return checkCmdError(v, false);
}

/** 엄격한 확인(키 집합이 정확히 같아야 한다). 계약 시험이 쓴다. */
export function isCmdErrorStrict(v: unknown): v is CmdError {
  return checkCmdError(v, true);
}

function isDocStatus(v: unknown): v is DocStatus {
  if (!isRec(v)) return false;
  switch (v.state) {
    case 'opening':
      return (
        hasExactKeys(v, ['state', 'elapsedMs', 'stage']) &&
        isUint(v.elapsedMs) &&
        isStr(v.stage) &&
        STAGES.includes(v.stage)
      );
    case 'ready':
      return (
        hasExactKeys(v, ['state', 'pageCount', 'revision', 'editable', 'save', 'originalKept', 'historyCount', 'historyFailed', 'aiOffLost']) &&
        isUint(v.pageCount) &&
        isUint(v.revision) &&
        isEditability(v.editable) &&
        isSaveState(v.save) &&
        typeof v.originalKept === 'boolean' &&
        isUint(v.historyCount) &&
        typeof v.historyFailed === 'boolean' &&
        typeof v.aiOffLost === 'boolean'
      );
    case 'failed':
      return hasExactKeys(v, ['state', 'error']) && isCmdErrorStrict(v.error);
    default:
      return false;
  }
}

export function isNewDocInfo(v: unknown): v is NewDocInfo {
  return (
    isRec(v) &&
    hasExactKeys(v, ['untitled', 'blank']) &&
    typeof v.untitled === 'boolean' &&
    typeof v.blank === 'boolean'
  );
}

export function isDocSummary(v: unknown): v is DocSummary {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'name', 'format', 'status', 'existing', 'newDoc']) &&
    isStr(v.docId) &&
    isStr(v.name) &&
    (v.format === null || (isStr(v.format) && FORMATS.includes(v.format))) &&
    isDocStatus(v.status) &&
    typeof v.existing === 'boolean' &&
    (v.newDoc === null || isNewDocInfo(v.newDoc))
  );
}

export function isDocList(v: unknown): v is DocSummary[] {
  return Array.isArray(v) && v.every(isDocSummary);
}

export function isAppInfo(v: unknown): v is AppInfo {
  return isRec(v) && hasExactKeys(v, ['name', 'version']) && isStr(v.name) && isStr(v.version);
}

function isPageBox(v: unknown): v is PageBox {
  return (
    isRec(v) &&
    hasExactKeys(v, ['index', 'width', 'height', 'pageNumber', ...given(v, ['footerTop', 'headerBottom'])]) &&
    (v.footerTop === undefined || isNum(v.footerTop)) &&
    (v.headerBottom === undefined || isNum(v.headerBottom)) &&
    isUint(v.index) &&
    isNum(v.width) &&
    isNum(v.height) &&
    isUint(v.pageNumber)
  );
}

export function isPagesInfo(v: unknown): v is PagesInfo {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'pageCount', 'pages']) &&
    isStr(v.docId) &&
    isUint(v.pageCount) &&
    Array.isArray(v.pages) &&
    v.pages.every(isPageBox)
  );
}

export function isPageSvg(v: unknown): v is PageSvg {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'page', 'rev', 'svg']) &&
    isUint(v.page) &&
    isStr(v.docId) &&
    isUint(v.rev) &&
    isStr(v.svg)
  );
}

/** 오류 코드 계약 파일(`error_codes.json`): 선언 순서대로 모든 코드와 문구. 목록이 TS의 `ERROR_CODES`와 정확히 같아야 한다. */
export function isErrorCodeContract(v: unknown): v is CmdError[] {
  return (
    Array.isArray(v) &&
    v.every(isCmdErrorStrict) &&
    v.length === ERROR_CODES.length &&
    v.every((e, i) => e.code === ERROR_CODES[i])
  );
}

// ---- M2 편집·저장 가드(모두 엄격) ----

const NOT_EDITABLE_REASONS: readonly string[] = ['DISTRIBUTION', 'OLD_FORMAT', 'HWPX_NOT_READY', 'NOT_PRESERVABLE'];
const SAVE_REASONS: readonly string[] = [
  'READ_ONLY', 'CHANGED_ON_DISK', 'TEMP_FOLDER', 'MISSING', 'NO_LOCATION',
  'VERIFY_FAILED', 'MERGE_FAILED', 'WRITE_FAILED', 'ARCHIVE_FAILED',
];

function isCellStep(v: unknown): v is CellStep {
  return (
    isRec(v) &&
    hasExactKeys(v, ['control', 'cell', 'para']) &&
    isUint(v.control) &&
    isUint(v.cell) &&
    isUint(v.para)
  );
}

export function isTextPos(v: unknown): v is TextPos {
  return (
    isRec(v) &&
    hasExactKeys(v, ['section', 'para', 'offset', 'cell']) &&
    isUint(v.section) &&
    isUint(v.para) &&
    isUint(v.offset) &&
    Array.isArray(v.cell) &&
    v.cell.every(isCellStep)
  );
}

const isCellAt = (v: unknown): v is CellAt => isRec(v) && hasExactKeys(v, ['row', 'col']) && isUint(v.row) && isUint(v.col);
const isCellRange = (v: unknown): v is CellRange =>
  isRec(v) && hasExactKeys(v, ['top', 'left', 'bottom', 'right']) && isUint(v.top) && isUint(v.left) && isUint(v.bottom) && isUint(v.right);
const isCellAlign = (v: unknown): v is CellAlign => v === 'top' || v === 'middle' || v === 'bottom';
const LINE_STYLES: readonly string[] = ['solid', 'dash', 'dot', 'dashDot', 'dashDotDot', 'longDash', 'double', 'triple'] satisfies LineStyle[];
const isBorderLine = (v: unknown): v is BorderLine =>
  isRec(v) && hasExactKeys(v, ['style', 'width', 'color']) &&
  (v.style === null || (isStr(v.style) && LINE_STYLES.includes(v.style))) &&
  (v.width === null || (isUint(v.width) && v.width < BORDER_WIDTHS_MM.length)) &&
  (v.color === null || isStr(v.color));
const isBoxEdge = (v: unknown): v is BoxEdge => isRec(v) && hasExactKeys(v, ['line']) && (v.line === null || isBorderLine(v.line));
const isBoxFill = (v: unknown): v is BoxFill => isRec(v) && hasExactKeys(v, ['color']) && (v.color === null || isStr(v.color));
const isBoxLook = (v: unknown): v is BoxLook =>
  isRec(v) && hasExactKeys(v, ['line', 'fill', 'fancy']) && (v.line === null || isBorderLine(v.line)) && (v.fill === null || isStr(v.fill)) && typeof v.fancy === 'boolean';
const isPicCrop = (v: unknown): v is PicCrop =>
  isRec(v) && hasExactKeys(v, ['left', 'top', 'right', 'bottom']) && [v.left, v.top, v.right, v.bottom].every(isUint);
const isAngle = (v: unknown): v is number => isUint(v) && v < 360;
const isCaptionSide = (v: unknown): v is CaptionSide => v === 'left' || v === 'right' || v === 'top' || v === 'bottom';
const isCaptionInfo = (v: unknown): v is CaptionInfo => isRec(v) && hasExactKeys(v, ['text', 'side', 'fixed']) && isStr(v.text) && isCaptionSide(v.side) && typeof v.fixed === 'boolean';
const isCaptionSet = (v: unknown): v is CaptionSet | null =>
  v === null || (isRec(v) && hasExactKeys(v, given(v, ['text', 'side'])) && (v.text === undefined || isStr(v.text)) && (v.side === undefined || isCaptionSide(v.side)));
const isPicFlip = (v: unknown): v is PicFlip => isRec(v) && hasExactKeys(v, ['horz', 'vert']) && typeof v.horz === 'boolean' && typeof v.vert === 'boolean';
const isPicShape = (v: unknown): v is PicShape => isRec(v) && hasExactKeys(v, ['crop', 'angle', 'flip']) && (v.crop === null || isPicCrop(v.crop)) && isAngle(v.angle) && isPicFlip(v.flip);
const isCellPad = (v: unknown): v is CellPad =>
  isRec(v) && hasExactKeys(v, ['left', 'right', 'top', 'bottom']) && [v.left, v.right, v.top, v.bottom].every((n) => n === null || isUint(n));
const isBorderKind = (v: unknown): v is BorderKind => v === 'all' || v === 'outside' || v === 'none';
const isCellSel = (v: unknown): v is CellSel => isRec(v) && hasExactKeys(v, ['table', 'range']) && isPicRef(v.table) && isCellRange(v.range);

function isPlacement(v: unknown): v is Placement {
  return isStr(v) && PLACEMENTS.includes(v);
}

export function isPicRef(v: unknown): v is PicRef {
  return (
    isRec(v) &&
    hasExactKeys(v, ['section', 'para', 'cell', 'control']) &&
    isUint(v.section) &&
    isUint(v.para) &&
    Array.isArray(v.cell) &&
    v.cell.every(isCellStep) &&
    isUint(v.control)
  );
}

const isSizeHu = (v: unknown): v is number | null => v === null || isUint(v);

// ---- M3d 모양 값 가드 ----

const isBool = (v: unknown): v is boolean => typeof v === 'boolean';
const isAlign = (v: unknown): v is Align => isStr(v) && ALIGNS.includes(v);
/** 키는 `allowed` 안에서 빠져도 되고, 있으면 null이거나 `check`를 통과해야 한다(Rust는 빠진 키를 None으로 읽는다). */
function isPartial(v: unknown, checks: Record<string, (x: unknown) => boolean>): boolean {
  if (!isRec(v)) return false;
  return Object.keys(v).every((k) => {
    const check = checks[k];
    return check !== undefined && (v[k] === null || v[k] === undefined || check(v[k]));
  });
}
function isLineSpacing(v: unknown): v is LineSpacing {
  return isRec(v) && hasExactKeys(v, ['kind', 'value']) && (v.kind === 'percent' || v.kind === 'fixed') && isUint(v.value);
}
function isHeadSet(v: unknown): v is HeadSet {
  if (!isRec(v)) return false;
  if (v.kind === 'off') return hasExactKeys(v, ['kind']);
  return hasExactKeys(v, ['kind', 'value']) && (v.kind === 'bullet' || v.kind === 'number' || v.kind === 'level') && isUint(v.value);
}
function isCharProps(v: unknown): v is CharProps {
  return isPartial(v, {
    font: isStr, size: isUint, bold: isBool, italic: isBool, underline: isBool, color: isStr, spacing: isInt, ratio: isUint,
    strike: isBool, shade: isStr, code: isBool,
  });
}
function isParaProps(v: unknown): v is ParaProps {
  return isPartial(v, {
    align: isAlign, lineSpacing: isLineSpacing, indent: isInt, marginLeft: isInt, marginRight: isInt,
    spaceBefore: isInt, spaceAfter: isInt, head: isHeadSet,
  });
}
function isLineSpacingVal(v: unknown): v is LineSpacingVal {
  return isLineSpacing(v) || (isRec(v) && hasExactKeys(v, ['kind']) && v.kind === 'other');
}
/** 키 집합이 정확히 `checks`의 키이고, 값은 null(섞임)이거나 `check`를 통과한다. */
function isMixOf(v: unknown, checks: Record<string, (x: unknown) => boolean>, nullable: boolean): boolean {
  return (
    isRec(v) &&
    hasExactKeys(v, Object.keys(checks)) &&
    Object.entries(checks).every(([k, check]) => (nullable && v[k] === null) || check(v[k]))
  );
}
const CHAR_CHECKS: Record<string, (x: unknown) => boolean> = {
  font: isStr, size: isUint, bold: isBool, italic: isBool, underline: isBool, color: isStr, spacing: isInt, ratio: isUint,
  strike: isBool, shade: isStr,
};
const PARA_CHECKS: Record<string, (x: unknown) => boolean> = {
  align: isAlign, lineSpacing: isLineSpacingVal, indent: isInt, marginLeft: isInt, marginRight: isInt,
  spaceBefore: isInt, spaceAfter: isInt, head: (x) => isStr(x) && HEAD_KINDS.includes(x), level: isUint,
};

function isBlockKind(v: unknown): v is BlockKind {
  if (!isRec(v)) return false;
  if (v.kind === 'heading') return hasExactKeys(v, ['kind', 'value']) && isUint(v.value) && v.value >= 1 && v.value <= 6;
  return hasExactKeys(v, ['kind']) && (v.kind === 'body' || v.kind === 'bullet' || v.kind === 'number');
}

export function isFormatState(v: unknown): v is FormatState {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'chars', 'charsFirst', 'paras', 'parasFirst', 'style', 'locked', 'pageBreak', ...['block', 'strike', 'code', 'noNote', 'noEndnote', 'noMemo', 'shadeRun', 'penMark', 'noStyle', 'link'].filter((k) => k in v)]) &&
    (!('block' in v) || isBlockKind(v.block)) &&
    (!('strike' in v) || isBool(v.strike)) &&
    (!('code' in v) || isBool(v.code)) &&
    (v.noNote === undefined || NO_NOTES.includes(v.noNote as string)) &&
    (v.noEndnote === undefined || NO_ENDNOTES.includes(v.noEndnote as string)) &&
    (v.noMemo === undefined || NO_MEMOS.includes(v.noMemo as string)) &&
    (!('shadeRun' in v) || (Array.isArray(v.shadeRun) && v.shadeRun.length === 2 && v.shadeRun.every(isUint))) &&
    (!('penMark' in v) || v.penMark === true) &&
    (!('noStyle' in v) || v.noStyle === true) &&
    (!('link' in v) || isStr(v.link)) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isMixOf(v.chars, CHAR_CHECKS, true) &&
    isMixOf(v.charsFirst, CHAR_CHECKS, false) &&
    isMixOf(v.paras, PARA_CHECKS, true) &&
    isMixOf(v.parasFirst, PARA_CHECKS, false) &&
    (v.style === null || isUint(v.style)) &&
    isBool(v.locked) &&
    isBool(v.pageBreak)
  );
}

function isPageMargins(v: unknown): v is PageMargins {
  const keys = ['left', 'right', 'top', 'bottom', 'header', 'footer', 'gutter'];
  return isRec(v) && hasExactKeys(v, keys) && keys.every((k) => isInt(v[k]));
}

function isBodyBox(v: unknown): v is PageSetup['body'] {
  const keys = ['x', 'y', 'width', 'height'];
  return isRec(v) && hasExactKeys(v, keys) && keys.every((k) => typeof v[k] === 'number' && Number.isFinite(v[k]));
}

export function isPageSetup(v: unknown): v is PageSetup {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'section', 'sections', 'width', 'height', 'landscape', 'margins', 'body', 'mirrored', 'wide', 'locked']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.section) &&
    isUint(v.width) &&
    isUint(v.height) &&
    isBool(v.landscape) &&
    isPageMargins(v.margins) &&
    isUint(v.sections) &&
    isBodyBox(v.body) &&
    isBool(v.mirrored) &&
    isUint(v.wide) &&
    isBool(v.locked)
  );
}

export function isDocCatalog(v: unknown): v is DocCatalog {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'styles', 'fonts', 'docFonts', 'colors', 'bullet', 'numbering', 'fontAddable']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    Array.isArray(v.styles) &&
    v.styles.every((s) => isRec(s) && hasExactKeys(s, ['id', 'name']) && isUint(s.id) && isStr(s.name)) &&
    Array.isArray(v.fonts) &&
    v.fonts.every(isStr) &&
    Array.isArray(v.docFonts) &&
    v.docFonts.every((f) => isRec(f) && hasExactKeys(f, ['name', 'drawn']) && isStr(f.name) && isStr(f.drawn)) &&
    Array.isArray(v.colors) &&
    v.colors.every(isStr) &&
    (v.bullet === null || isUint(v.bullet)) &&
    (v.numbering === null || isUint(v.numbering)) &&
    isBool(v.fontAddable)
  );
}

const isPageNumberPos = (v: unknown): v is number => isUint(v) && v <= 10;
/** 128·129는 기호 모양: 새로 고르지는 않지만 이미 그런 것의 자리를 옮길 때 그대로 보낸다. */
const isPageNumberStyle = (v: unknown): v is number => isUint(v) && (v <= 16 || v === 128 || v === 129);

export function isPageNumberState(v: unknown): v is PageNumberState {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'section', 'pos', 'style', 'dash', 'locked']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.section) &&
    isPageNumberPos(v.pos) &&
    isPageNumberStyle(v.style) &&
    isBool(v.dash) &&
    isBool(v.locked)
  );
}

export function isEditCmd(v: unknown): v is EditCmd {
  if (!isRec(v)) return false;
  switch (v.kind) {
    case 'InsertText':
      return hasExactKeys(v, ['kind', 'at', 'text']) && isTextPos(v.at) && isStr(v.text);
    case 'DeleteRange':
      return hasExactKeys(v, ['kind', 'from', 'to']) && isTextPos(v.from) && isTextPos(v.to);
    case 'SplitParagraph':
    case 'JoinWithPrevious':
    case 'DropZone':
      return hasExactKeys(v, ['kind', 'at']) && isTextPos(v.at);
    case 'MakeToc':
      return hasExactKeys(v, ['kind', 'at', ...given(v, ['depth', 'refresh'])]) && isTextPos(v.at) && (v.depth === undefined || (isUint(v.depth) && v.depth >= 1 && v.depth <= 7)) && (v.refresh === undefined || isBool(v.refresh));
    case 'PageBreak':
    case 'SplitOddEven':
      return hasExactKeys(v, ['kind', 'at', 'on']) && isTextPos(v.at) && isBool(v.on);
    case 'MakeZone':
      return hasExactKeys(v, ['kind', 'page', 'which']) && isUint(v.page) && MARGIN_KINDS.includes(v.which);
    case 'HideOnFirst':
      return hasExactKeys(v, ['kind', 'section', 'which', 'on']) && isUint(v.section) && MARGIN_KINDS.includes(v.which) && isBool(v.on);
    case 'InsertZoneField':
      return hasExactKeys(v, ['kind', 'at', 'field']) && isTextPos(v.at) && (v.field === 'page' || v.field === 'pages');
    case 'MakeNote':
    case 'MakeEndnote':
      return hasExactKeys(v, ['kind', 'at', ...given(v, ['after'])]) && isTextPos(v.at) && isAfterKey(v);
    case 'DropNote':
    case 'DropEndnote':
      return hasExactKeys(v, ['kind', 'at', ...given(v, ['control'])]) && isTextPos(v.at) && (v.control === undefined || isUint(v.control));
    case 'InsertTextAfter':
      return hasExactKeys(v, ['kind', 'at', 'control', 'text']) && isTextPos(v.at) && isUint(v.control) && isStr(v.text);
    case 'AddMemo':
      return (
        hasExactKeys(v, ['kind', 'start', 'end', 'text', ...given(v, ['author'])]) &&
        isTextPos(v.start) &&
        isTextPos(v.end) &&
        isStr(v.text) &&
        (v.author === undefined || isStr(v.author))
      );
    case 'SetMemo':
      return hasExactKeys(v, ['kind', 'at', 'number', 'text']) && isTextPos(v.at) && isUint(v.number) && isStr(v.text);
    case 'DropMemo':
      return hasExactKeys(v, ['kind', 'at', 'number']) && isTextPos(v.at) && isUint(v.number);
    case 'SetLink':
      return hasExactKeys(v, ['kind', 'start', 'end', ...given(v, ['address'])]) && isTextPos(v.start) && isTextPos(v.end) && (v.address === undefined || isStr(v.address));
    case 'AddBookmark':
    case 'DropBookmark':
      return hasExactKeys(v, ['kind', 'at', 'name']) && isTextPos(v.at) && isStr(v.name);
    case 'SetPageNumber':
      return (
        hasExactKeys(v, ['kind', 'section', 'pos', 'style', 'dash']) &&
        isUint(v.section) &&
        isPageNumberPos(v.pos) &&
        isPageNumberStyle(v.style) &&
        isBool(v.dash)
      );
    case 'SetPage':
      return (
        hasExactKeys(v, ['kind', 'section', 'width', 'height', 'landscape', 'margins']) &&
        isUint(v.section) &&
        isInt(v.width) &&
        isInt(v.height) &&
        isBool(v.landscape) &&
        isPageMargins(v.margins)
      );
    case 'ReplaceRange':
      return (
        hasExactKeys(v, ['kind', 'start', 'end', 'text', 'expect']) &&
        isTextPos(v.start) &&
        isTextPos(v.end) &&
        isStr(v.text) &&
        isStr(v.expect)
      );
    case 'InsertPicture':
      return (
        hasExactKeys(v, ['kind', 'at', 'name', 'width', 'height', 'placement']) &&
        isTextPos(v.at) &&
        isStr(v.name) &&
        isSizeHu(v.width) &&
        isSizeHu(v.height) &&
        isPlacement(v.placement)
      );
    case 'SetPicture':
      return (
        hasExactKeys(v, ['kind', 'target', 'width', 'height', 'natural', 'dx', 'dy', 'placement']) &&
        isPicRef(v.target) &&
        isSizeHu(v.width) &&
        isSizeHu(v.height) &&
        typeof v.natural === 'boolean' &&
        isInt(v.dx) &&
        isInt(v.dy) &&
        (v.placement === null || isPlacement(v.placement))
      );
    case 'DeletePicture':
      return hasExactKeys(v, ['kind', 'target']) && isPicRef(v.target);
    case 'InsertBox':
      return hasExactKeys(v, ['kind', 'at', 'width', 'height', 'placement']) && isTextPos(v.at) && isUint(v.width) && isUint(v.height) && isPlacement(v.placement);
    case 'SetBox':
      return hasExactKeys(v, ['kind', 'target', ...given(v, ['edge', 'fill'])]) && isPicRef(v.target) && (v.edge === undefined || isBoxEdge(v.edge)) && (v.fill === undefined || isBoxFill(v.fill));
    case 'ShapePicture':
      return hasExactKeys(v, ['kind', 'target', ...given(v, ['crop', 'angle', 'flip'])]) && isPicRef(v.target) && (v.crop === undefined || isPicCrop(v.crop)) && (v.angle === undefined || isAngle(v.angle)) && (v.flip === undefined || isPicFlip(v.flip));
    case 'PictureCaption':
      return hasExactKeys(v, ['kind', 'target', 'caption']) && isPicRef(v.target) && isCaptionSet(v.caption);
    case 'TableCaption':
      return hasExactKeys(v, ['kind', 'table', 'caption']) && isPicRef(v.table) && isCaptionSet(v.caption);
    case 'FormatChars':
      return hasExactKeys(v, ['kind', 'start', 'end', 'props']) && isTextPos(v.start) && isTextPos(v.end) && isCharProps(v.props);
    case 'FormatParas':
      return hasExactKeys(v, ['kind', 'start', 'end', 'props']) && isTextPos(v.start) && isTextPos(v.end) && isParaProps(v.props);
    case 'ApplyStyle':
      return hasExactKeys(v, ['kind', 'start', 'end', 'style']) && isTextPos(v.start) && isTextPos(v.end) && isUint(v.style);
    case 'PasteFormat':
      return hasExactKeys(v, ['kind', 'start', 'end']) && isTextPos(v.start) && isTextPos(v.end);
    case 'PasteRich':
      return hasExactKeys(v, ['kind', 'at', 'clip', ...given(v, ['after'])]) && isTextPos(v.at) && isUint(v.clip) && isAfterKey(v);
    case 'SetBlockKind':
      return hasExactKeys(v, ['kind', 'start', 'end', 'block']) && isTextPos(v.start) && isTextPos(v.end) && isBlockKind(v.block);
    case 'TableInsertRow':
      return hasExactKeys(v, ['kind', 'table', 'row', 'below']) && isPicRef(v.table) && isUint(v.row) && isBool(v.below);
    case 'TableInsertCol':
      return hasExactKeys(v, ['kind', 'table', 'col', 'right']) && isPicRef(v.table) && isUint(v.col) && isBool(v.right);
    case 'TableDeleteRows':
      return hasExactKeys(v, ['kind', 'table', 'top', 'bottom']) && isPicRef(v.table) && isUint(v.top) && isUint(v.bottom);
    case 'TableDeleteCols':
      return hasExactKeys(v, ['kind', 'table', 'left', 'right']) && isPicRef(v.table) && isUint(v.left) && isUint(v.right);
    case 'TableMerge':
      return hasExactKeys(v, ['kind', 'table', 'range']) && isPicRef(v.table) && isCellRange(v.range);
    case 'TableSplit':
      return (
        hasExactKeys(v, ['kind', 'table', 'at', 'into']) &&
        isPicRef(v.table) &&
        isCellAt(v.at) &&
        (v.into === null || (Array.isArray(v.into) && v.into.length === 2 && isUint(v.into[0]) && isUint(v.into[1])))
      );
    case 'TableMoveLine':
      return hasExactKeys(v, ['kind', 'table', 'line', 'delta']) && isPicRef(v.table) && isUint(v.line) && isInt(v.delta);
    case 'TableFill':
      return hasExactKeys(v, ['kind', 'table', 'range', 'color']) && isPicRef(v.table) && isCellRange(v.range) && (v.color === null || isStr(v.color));
    case 'TableBorder':
      return hasExactKeys(v, ['kind', 'table', 'range', 'border', ...given(v, ['line'])]) && isPicRef(v.table) && isCellRange(v.range) &&
        isBorderKind(v.border) && (v.line === undefined || isBorderLine(v.line));
    case 'TableAlign':
      return hasExactKeys(v, ['kind', 'table', 'range', 'align']) && isPicRef(v.table) && isCellRange(v.range) && isCellAlign(v.align);
    case 'TablePad':
      return hasExactKeys(v, ['kind', 'table', 'range', 'pad']) && isPicRef(v.table) && isCellRange(v.range) && isCellPad(v.pad);
    case 'TableTitle':
      return hasExactKeys(v, ['kind', 'table', 'rows']) && isPicRef(v.table) && isUint(v.rows);
    case 'TableRowHeight':
      return hasExactKeys(v, ['kind', 'table', 'top', 'bottom', 'height']) && isPicRef(v.table) && isUint(v.top) && isUint(v.bottom) && isUint(v.height);
    case 'TableEqualize':
      return hasExactKeys(v, ['kind', 'table', 'range', 'axis']) && isPicRef(v.table) && isCellRange(v.range) && (v.axis === 'width' || v.axis === 'height');
    case 'TableCreate':
      return hasExactKeys(v, ['kind', 'at', 'rows', 'cols']) && isTextPos(v.at) && isUint(v.rows) && isUint(v.cols);
    case 'TableDelete':
      return hasExactKeys(v, ['kind', 'table']) && isPicRef(v.table);
    case 'TablePaste':
      return hasExactKeys(v, ['kind', 'table', 'range', 'clip']) && isPicRef(v.table) && isCellRange(v.range) && isUint(v.clip);
    case 'TablePasteNew':
      return hasExactKeys(v, ['kind', 'at', 'clip']) && isTextPos(v.at) && isUint(v.clip);
    case 'TableSet':
      return hasExactKeys(v, ['kind', 'table', 'dx', 'dy', ...given(v, ['width', 'height', 'placement'])]) && isPicRef(v.table) && isInt(v.dx) && isInt(v.dy) &&
        [v.width, v.height].every((x) => x === undefined || isUint(x)) && (v.placement === undefined || isTablePlacement(v.placement));
    case 'TableMove':
      return hasExactKeys(v, ['kind', 'table', 'para', 'after']) && isPicRef(v.table) && isUint(v.para) && isBool(v.after);
    default:
      return false;
  }
}

const isRectVals = (v: Rec): boolean => isUint(v.page) && isNum(v.x) && isNum(v.y) && isNum(v.height);

function isCaretRect(v: unknown): v is CaretRect {
  return isRec(v) && hasExactKeys(v, ['page', 'x', 'y', 'height']) && isRectVals(v);
}

/** 붙어 있으면 순번이어야 하는 `after`. */
const isAfterKey = (v: Rec): boolean => v.after === undefined || isUint(v.after);
/** 붙어 있으면 아는 종류여야 하는 `zone`. */
const isZoneKey = (v: Rec): boolean => v.zone === undefined || CARET_ZONES.includes(v.zone as string);

export function isCaretAt(v: unknown): v is CaretAt {
  return isRec(v) && hasExactKeys(v, ['page', 'x', 'y', 'height', ...given(v, ['zone', 'slot', 'endnote'])]) && isRectVals(v) && isZoneKey(v) && [v.slot, v.endnote].every((k) => k === undefined || k === true);
}

export function isCaret(v: unknown): v is Caret {
  return (
    isRec(v) &&
    hasExactKeys(v, ['pos', 'rect', ...given(v, ['zone', 'after', 'shut'])]) &&
    isTextPos(v.pos) &&
    (v.rect === null || isCaretRect(v.rect)) &&
    (v.shut === undefined || ENDNOTE_SHUTS.includes(v.shut as string)) &&
    isAfterKey(v) &&
    isZoneKey(v)
  );
}

export function isZoneInfo(v: unknown): v is ZoneInfo {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'page', 'which', 'exists', 'caret', 'rect', 'apply', 'section', 'inherited', 'hidden', 'locked', 'later', ...given(v, ['canMake', 'oddEven', 'firstHidden', 'canArrange'])]) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.page) &&
    MARGIN_KINDS.includes(v.which) &&
    isBool(v.exists) &&
    (v.caret === null || isCaret(v.caret)) &&
    isBodyBox(v.rect) &&
    APPLY_PAGES.includes(v.apply) &&
    isUint(v.section) &&
    isBool(v.inherited) &&
    isBool(v.hidden) &&
    isBool(v.locked) &&
    isBool(v.later) &&
    [v.canMake, v.oddEven, v.canArrange].every((x) => x === undefined || isBool(x)) &&
    FIRST_HIDDEN.includes(v.firstHidden)
  );
}

const isLeftOut = (v: unknown): v is LeftOut =>
  isRec(v) &&
  (v.kind === 'font' ? hasExactKeys(v, ['kind', 'name']) && isStr(v.name) : hasExactKeys(v, ['kind']) && ['head', 'tabs', 'border', 'object'].includes(v.kind as string));

const DROPPED = ['tables', 'pictures', 'notes', 'fields', 'others'] as const;
const isDropped = (v: unknown): v is RichDropped => isRec(v) && hasExactKeys(v, [...DROPPED]) && Object.values(v).every(isUint);
export const isRichCopy = (v: unknown): v is RichCopy =>
  isRec(v) && hasExactKeys(v, ['clip', 'text', 'dropped']) && isUint(v.clip) && isStr(v.text) && isDropped(v.dropped);
export const isCellsCopy = (v: unknown): v is CellsCopy =>
  isRec(v) && hasExactKeys(v, ['clip', 'rows', 'cols', 'objects', 'dropped']) && isUint(v.clip) && isUint(v.rows) && isUint(v.cols) && isBool(v.objects) && isDropped(v.dropped);

const isControlShift = (v: unknown): v is ControlShift => isRec(v) && hasExactKeys(v, ['at', 'delta']) && isPicRef(v.at) && (v.delta === 1 || v.delta === -1);

export function isEditResult(v: unknown): v is EditResult {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'caret', 'pageCount', 'picture', 'skipped', 'cells', ...given(v, ['keepCaret', 'heldCaret', 'forgot', 'joined', 'ran', 'leftOut', 'shifts'])]) &&
    (v.keepCaret === undefined || v.keepCaret === true) &&
    (v.heldCaret === undefined || v.heldCaret === true) &&
    (v.forgot === undefined || (isUint(v.forgot) && v.forgot > 0)) &&
    (v.joined === undefined || (isUint(v.joined) && v.joined > 0)) &&
    (v.ran === undefined || (Array.isArray(v.ran) && v.ran.length > 0 && v.ran.every(isEditCmd))) &&
    (v.leftOut === undefined || (Array.isArray(v.leftOut) && v.leftOut.length > 0 && v.leftOut.every(isLeftOut))) &&
    (v.shifts === undefined || (Array.isArray(v.shifts) && v.shifts.length > 0 && v.shifts.every(isControlShift))) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isCaret(v.caret) &&
    isUint(v.pageCount) &&
    (v.picture === null || isPicRef(v.picture)) &&
    isUint(v.skipped) &&
    (v.cells === null || isCellSel(v.cells))
  );
}

function isSelRect(v: unknown): v is SelRect {
  return (
    isRec(v) &&
    hasExactKeys(v, ['page', 'x', 'y', 'width', 'height']) &&
    isUint(v.page) &&
    isNum(v.x) &&
    isNum(v.y) &&
    isNum(v.width) &&
    isNum(v.height)
  );
}

export function isSelection(v: unknown): v is Selection {
  return (
    isRec(v) &&
    hasExactKeys(v, ['anchor', 'focus', 'rects', ...given(v, ['zone'])]) &&
    isZoneKey(v) &&
    isTextPos(v.anchor) &&
    isTextPos(v.focus) &&
    Array.isArray(v.rects) &&
    v.rects.every(isSelRect)
  );
}

function isPageHint(v: unknown): v is number | null {
  return v === null || isUint(v);
}

const FIND_ZONES: readonly unknown[] = ['header', 'footer', 'footnote', 'endnote', 'textBox', 'caption'] satisfies FindZone[];

function isFindMatch(v: unknown): v is FindMatch {
  return (
    isRec(v) &&
    hasExactKeys(v, ['start', 'end', 'text', 'page', 'lastPage', 'locked', ...given(v, ['zone', 'hidden'])]) &&
    (v.zone === undefined || FIND_ZONES.includes(v.zone)) &&
    (v.hidden === undefined || v.hidden === true) &&
    isTextPos(v.start) &&
    isTextPos(v.end) &&
    isStr(v.text) &&
    isPageHint(v.page) &&
    isPageHint(v.lastPage) &&
    typeof v.locked === 'boolean'
  );
}

export function isFindResult(v: unknown): v is FindResult {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'total', 'truncated', 'matches']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.total) &&
    typeof v.truncated === 'boolean' &&
    Array.isArray(v.matches) &&
    v.matches.every(isFindMatch)
  );
}

const CHECK_RULES: readonly unknown[] = ['date', 'weekday', 'time', 'item', 'attach', 'end'] satisfies CheckRule[];

function isCheckFinding(v: unknown): v is CheckFinding {
  return (
    isRec(v) &&
    hasExactKeys(v, ['id', 'rule', 'start', 'end', 'text', 'message', 'fix', 'sure', 'page', 'lastPage', 'locked']) &&
    isUint(v.id) &&
    CHECK_RULES.includes(v.rule) &&
    isTextPos(v.start) &&
    isTextPos(v.end) &&
    isStr(v.text) &&
    isStr(v.message) &&
    (v.fix === null || isStr(v.fix)) &&
    typeof v.sure === 'boolean' &&
    isPageHint(v.page) &&
    isPageHint(v.lastPage) &&
    typeof v.locked === 'boolean'
  );
}

export function isCheckResult(v: unknown): v is CheckResult {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'total', 'findings']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.total) &&
    Array.isArray(v.findings) &&
    v.findings.every(isCheckFinding)
  );
}

function isMemo(v: unknown): v is Memo {
  return (
    isRec(v) &&
    hasExactKeys(v, ['author', 'text', 'quote', 'start', 'end', 'page', 'number', ...given(v, ['noEdit', 'noDrop'])]) &&
    isUint(v.number) &&
    [v.noEdit, v.noDrop].every((why) => why === undefined || MEMO_FIXED.includes(why as string)) &&
    isStr(v.author) &&
    isStr(v.text) &&
    isStr(v.quote) &&
    (v.start === null ? v.end === null && v.page === null : isTextPos(v.start) && isTextPos(v.end) && (v.page === null || isUint(v.page)))
  );
}

export function isDocMemos(v: unknown): v is DocMemos {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'total', 'memos']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.total) &&
    Array.isArray(v.memos) &&
    v.memos.every(isMemo)
  );
}

function isBookmarkItem(v: unknown): v is BookmarkItem {
  return (
    isRec(v) &&
    hasExactKeys(v, ['name', 'at', 'page', ...('fixed' in v ? ['fixed'] : [])]) &&
    isStr(v.name) &&
    (v.at === null || isTextPos(v.at)) &&
    (v.page === null || isUint(v.page)) &&
    (!('fixed' in v) || v.fixed === true)
  );
}

export function isDocBookmarks(v: unknown): v is DocBookmarks {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'total', 'bookmarks']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.total) &&
    Array.isArray(v.bookmarks) &&
    v.bookmarks.every(isBookmarkItem)
  );
}

function isDocDue(v: unknown): v is DocDue {
  return (
    isRec(v) && hasExactKeys(v, ['start', 'end', 'text', 'label', 'span', 'sure']) && isTextPos(v.start) && isTextPos(v.end) && isStr(v.text) && isStr(v.label) && isBool(v.span) && isBool(v.sure)
  );
}

export function isDocSource(v: unknown): v is DocSource {
  const line = (l: unknown) => isRec(l) && hasExactKeys(l, 'para' in l ? ['text', 'para', 'changed'] : ['text', 'changed']) && isStr(l.text) && (!('para' in l) || isUint(l.para)) && isBool(l.changed);
  return isRec(v) && hasExactKeys(v, ['docId', 'revision', 'lines', 'more']) && isStr(v.docId) && isUint(v.revision) && isUint(v.more) && Array.isArray(v.lines) && v.lines.every(line);
}

export function isDocDues(v: unknown): v is DocDues {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'total', 'sureTotal', 'dues', 'outside']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.total) &&
    isUint(v.sureTotal) &&
    isUint(v.outside) &&
    Array.isArray(v.dues) &&
    v.dues.every(isDocDue)
  );
}

const isBriefQuote = (v: unknown): v is BriefQuote => isRec(v) && hasExactKeys(v, ['start', 'end', 'text']) && isTextPos(v.start) && isTextPos(v.end) && isStr(v.text);

function isBriefAsk(v: unknown): v is BriefAsk {
  if (!isRec(v) || !hasExactKeys(v, ['what', 'ruled', 'grounded', ...given(v, ['quote', 'who', 'due', 'where'])])) return false;
  const quotes = [v.quote, v.who, v.where].every((q) => q === undefined || isBriefQuote(q));
  return quotes && (v.due === undefined || isDocDue(v.due)) && isStr(v.what) && isBool(v.ruled) && isBool(v.grounded);
}

export function isDocBrief(v: unknown): v is DocBrief {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'gist', 'asks', 'others', 'more', 'outside', ...given(v, ['from', 'title'])]) &&
    isStr(v.docId) &&
    isStr(v.gist) &&
    [v.revision, v.more, v.outside].every(isUint) &&
    [v.from, v.title].every((q) => q === undefined || isBriefQuote(q)) &&
    Array.isArray(v.asks) &&
    v.asks.every(isBriefAsk) &&
    Array.isArray(v.others) &&
    v.others.every(isDocDue)
  );
}

const isFormFill = (v: unknown): v is FormFill => isRec(v) && hasExactKeys(v, ['blank', 'value', 'sure']) && isUint(v.blank) && isStr(v.value) && isBool(v.sure);
const areStrs = (v: unknown): v is string[] => Array.isArray(v) && v.every(isStr);

export function isFormSheet(v: unknown): v is FormSheet {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'blanks', 'locked', 'fills', 'unclear', 'spare', 'over']) &&
    isUint(v.over) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    isUint(v.locked) &&
    Array.isArray(v.blanks) &&
    v.blanks.every(
      (b) => isRec(b) && hasExactKeys(b, ['at', 'kind', 'names', 'pad']) && isTextPos(b.at) && ['cell', 'slot', 'tail'].includes(b.kind as string) && areStrs(b.names) && b.names.length > 0 && isBool(b.pad),
    ) &&
    Array.isArray(v.fills) &&
    v.fills.every((f) => isFormFill(f) && f.blank < (v.blanks as unknown[]).length) &&
    areStrs(v.unclear) &&
    areStrs(v.spare)
  );
}

export function isFormFilled(v: unknown): v is FormFilled {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'fills', 'note', 'dropped']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    Array.isArray(v.fills) &&
    v.fills.every(isFormFill) &&
    isStr(v.note) &&
    isUint(v.dropped)
  );
}

export function isSlotAt(v: unknown): v is SlotAt {
  return (
    isRec(v) &&
    hasExactKeys(v, ['start', 'end', 'moved', 'guide', 'filled', 'index', 'total', 'left', 'ready', 'skips', ...given(v, ['after'])]) &&
    isAfterKey(v) &&
    isTextPos(v.start) &&
    isTextPos(v.end) &&
    isBool(v.moved) &&
    isStr(v.guide) &&
    [v.filled, v.skips].every(isBool) &&
    [v.index, v.total, v.left, v.ready].every(isUint)
  );
}

const isAiPart = (v: unknown): v is AiPart =>
  isRec(v) &&
  hasExactKeys(v, ['at', 'role', 'chars', 'labels', 'faint', 'text']) &&
  isRec(v.at) &&
  hasExactKeys(v.at, ['section', 'para', 'cell']) &&
  isUint(v.at.section) &&
  isUint(v.at.para) &&
  Array.isArray(v.at.cell) &&
  v.at.cell.every(isCellStep) &&
  ['target', 'around', 'label'].includes(v.role as string) &&
  isUint(v.chars) &&
  Array.isArray(v.labels) &&
  v.labels.every(isUint) &&
  isBool(v.faint) &&
  isStr(v.text);

export function isAiPrepared(v: unknown): v is AiPrepared {
  if (!isRec(v)) return false;
  if (v.state === 'miss') {
    return (
      hasExactKeys(v, ['state', 'why', ...given(v, ['word', 'count'])]) &&
      ['none', 'zoneOnly', 'many', 'tooMany', 'noTarget', 'locked', 'masked', 'blank'].includes(v.why as string) &&
      (v.word === undefined || isStr(v.word)) &&
      (v.count === undefined || isUint(v.count))
    );
  }
  return (
    v.state === 'ready' &&
    hasExactKeys(v, ['state', 'prepId', 'revision', 'kind', 'parts', 'selection', 'request', 'chars', 'masked', 'locked', 'confirm', 'outside', ...given(v, ['rest'])]) &&
    isStr(v.prepId) &&
    isUint(v.revision) &&
    ['selection', 'cells', 'whole', 'sort', 'word', 'caret', 'review', 'brief', 'fill'].includes(v.kind as string) &&
    (v.rest === undefined || (isRec(v.rest) && hasExactKeys(v.rest, ['count', 'at']) && isUint(v.rest.count) && isTextPos(v.rest.at))) &&
    Array.isArray(v.parts) &&
    v.parts.length > 0 &&
    v.parts.every((p, _, all) => isAiPart(p) && p.labels.every((k) => k < all.length)) &&
    isStr(v.selection) &&
    isStr(v.request) &&
    isUint(v.chars) &&
    isUint(v.masked) &&
    isUint(v.locked) &&
    isUint(v.outside) &&
    isBool(v.confirm)
  );
}

export function isLinkAt(v: unknown): v is LinkAt {
  return (
    isRec(v) &&
    hasExactKeys(v, ['address', 'url', 'host', 'odd', ...('to' in v ? ['to'] : [])]) &&
    (!('to' in v) || isTextPos(v.to)) &&
    isStr(v.address) &&
    (v.url === null || isStr(v.url)) &&
    (v.host === null || (isStr(v.host) && v.url !== null)) &&
    isBool(v.odd) &&
    !(v.odd && v.url !== null)
  );
}

export function isFindRects(v: unknown): v is FindRects {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'rects']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    Array.isArray(v.rects) &&
    v.rects.every((r) => Array.isArray(r) && r.every(isSelRect))
  );
}

export function isMoved(v: unknown): v is Moved {
  return (
    isRec(v) &&
    hasExactKeys(v, ['pos', 'rect', 'preferredX', ...given(v, ['zone', 'after'])]) &&
    isZoneKey(v) &&
    isAfterKey(v) &&
    isTextPos(v.pos) &&
    (v.rect === null || isCaretRect(v.rect)) &&
    (v.preferredX === null || isNum(v.preferredX))
  );
}

function isEditability(v: unknown): v is Editability {
  return (
    isRec(v) &&
    hasExactKeys(v, ['editable', 'reason']) &&
    typeof v.editable === 'boolean' &&
    (v.reason === null || (isStr(v.reason) && NOT_EDITABLE_REASONS.includes(v.reason)))
  );
}

export function isSaveState(v: unknown): v is SaveState {
  if (!isRec(v)) return false;
  switch (v.state) {
    case 'saved':
    case 'pending':
    case 'saving':
      return hasExactKeys(v, ['state']);
    case 'needsLocation':
    case 'problem':
      return hasExactKeys(v, ['state', 'reason']) && isStr(v.reason) && SAVE_REASONS.includes(v.reason);
    default:
      return false;
  }
}

export function isFileReport(v: unknown): v is FileReport {
  return (
    isRec(v) &&
    hasExactKeys(v, ['size', 'sha256', 'pageCount', 'paragraphs']) &&
    isUint(v.size) &&
    isStr(v.sha256) &&
    isUint(v.pageCount) &&
    Array.isArray(v.paragraphs) &&
    v.paragraphs.every(isStr)
  );
}

// ---- M3c 그림 가드(모두 엄격) ----

export function isPicInfo(v: unknown): v is PicInfo {
  return (
    isRec(v) &&
    hasExactKeys(v, ['name', 'format', 'widthPx', 'heightPx', 'bytes']) &&
    isStr(v.name) &&
    isStr(v.format) &&
    PIC_FORMATS.includes(v.format) &&
    isUint(v.widthPx) &&
    isUint(v.heightPx) &&
    isUint(v.bytes)
  );
}

const isBoxes = (v: unknown): v is [number, number, number, number][] => Array.isArray(v) && v.every((b) => Array.isArray(b) && b.length === 4 && b.every(isNum));

function isPicItem(v: unknown): v is PicItem {
  return (
    isRec(v) &&
    hasExactKeys(v, ['at', 'anchor', 'page', 'x', 'y', 'width', 'height', 'placement', 'z', 'natural', 'locked', 'over', ...given(v, ['box', 'look', 'shape', 'caption'])]) &&
    (v.box === undefined || v.box === true) &&
    (v.look === undefined || isBoxLook(v.look)) &&
    (v.shape === undefined || isPicShape(v.shape)) &&
    (v.caption === undefined || isCaptionInfo(v.caption)) &&
    isPicRef(v.at) &&
    isTextPos(v.anchor) &&
    isUint(v.page) &&
    isNum(v.x) &&
    isNum(v.y) &&
    isNum(v.width) &&
    isNum(v.height) &&
    isPlacement(v.placement) &&
    isInt(v.z) &&
    (v.natural === null || (Array.isArray(v.natural) && v.natural.length === 2 && v.natural.every(isUint))) &&
    typeof v.locked === 'boolean' &&
    isBoxes(v.over)
  );
}

export function isPagePictures(v: unknown): v is PagePictures {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'pages']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    Array.isArray(v.pages) &&
    v.pages.every(
      (p) => isRec(p) && hasExactKeys(p, ['page', 'pictures']) && isUint(p.page) && Array.isArray(p.pictures) && p.pictures.every(isPicItem),
    )
  );
}

function isTableCellBox(v: unknown): v is TableCellBox {
  return (
    isRec(v) &&
    hasExactKeys(v, ['row', 'col', 'rowSpan', 'colSpan', 'x', 'y', 'w', 'h', 'minW', 'align', 'start', 'end']) &&
    isUint(v.row) && isUint(v.col) && isUint(v.rowSpan) && isUint(v.colSpan) &&
    isNum(v.x) && isNum(v.y) && isNum(v.w) && isNum(v.h) && isNum(v.minW) && isCellAlign(v.align) &&
    isTextPos(v.start) && isTextPos(v.end)
  );
}

const isTablePlacement = (v: unknown): v is TablePlacement => v === 'inline' || v === 'block' || v === 'wrap';

function isTableItem(v: unknown): v is TableItem {
  return (
    isRec(v) &&
    hasExactKeys(v, ['at', 'anchor', 'page', 'x', 'y', 'w', 'h', 'rows', 'cols', 'depth', 'placeW', 'locked', 'titleRows', 'splits', 'placement', 'cells', 'over', ...given(v, ['caption'])]) &&
    (v.caption === undefined || isCaptionInfo(v.caption)) &&
    isPicRef(v.at) && isTextPos(v.anchor) && isUint(v.page) &&
    isNum(v.x) && isNum(v.y) && isNum(v.w) && isNum(v.h) &&
    isUint(v.rows) && isUint(v.cols) && isUint(v.depth) && isNum(v.placeW) && isBool(v.locked) && isUint(v.titleRows) && isBool(v.splits) &&
    isTablePlacement(v.placement) && Array.isArray(v.cells) && v.cells.every(isTableCellBox) && isBoxes(v.over)
  );
}

export function isDocTables(v: unknown): v is DocTables {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'pages']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    Array.isArray(v.pages) &&
    v.pages.every((p) => isRec(p) && hasExactKeys(p, ['page', 'tables']) && isUint(p.page) && Array.isArray(p.tables) && p.tables.every(isTableItem))
  );
}

export function isPickedPictures(v: unknown): v is PickedPictures {
  return (
    isRec(v) &&
    hasExactKeys(v, ['pick', 'files']) &&
    isUint(v.pick) &&
    Array.isArray(v.files) &&
    v.files.every((f) => isRec(f) && hasExactKeys(f, ['name', 'bytes']) && isStr(f.name) && isUint(f.bytes))
  );
}

// ---- M3g 가드(모두 엄격) ----

const HISTORY_SOURCES: readonly string[] = ['typed', 'replace', 'restore', 'revert', 'ai', 'check'];
const DIFF_KINDS: readonly string[] = ['added', 'changed', 'removed'];

function isHistoryEntry(v: unknown): v is HistoryEntry {
  return (
    isRec(v) &&
    hasExactKeys(v, ['version', 'atMs', 'size', 'sources', 'original', 'readable', 'current']) &&
    isUint(v.version) &&
    isUint(v.atMs) &&
    isUint(v.size) &&
    Array.isArray(v.sources) &&
    v.sources.every((s) => isStr(s) && HISTORY_SOURCES.includes(s)) &&
    typeof v.original === 'boolean' &&
    typeof v.readable === 'boolean' &&
    typeof v.current === 'boolean'
  );
}

export function isHistoryList(v: unknown): v is HistoryList {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'entries']) &&
    isStr(v.docId) &&
    Array.isArray(v.entries) &&
    v.entries.every(isHistoryEntry)
  );
}

export function isHistorySvg(v: unknown): v is HistorySvg {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'version', 'page', 'pageCount', 'svg']) &&
    isStr(v.docId) &&
    isUint(v.version) &&
    isUint(v.page) &&
    isUint(v.pageCount) &&
    isStr(v.svg)
  );
}

export function isRecAudio(v: unknown): v is RecAudio {
  return isRec(v) && hasExactKeys(v, ['wav', 'fromMs', 'ms', 'totalMs']) && isStr(v.wav) && isUint(v.fromMs) && isUint(v.ms) && isUint(v.totalMs);
}

export function isRecEdited(v: unknown): v is RecEdited {
  const line = (l: unknown) => isRec(l) && hasExactKeys(l, ['startMs', 'endMs', 'text']) && isUint(l.startMs) && isUint(l.endMs) && isStr(l.text);
  const edit = (e: unknown) => isRec(e) && hasExactKeys(e, ['line', 'was', 'text']) && isUint(e.line) && isStr(e.was) && isStr(e.text);
  const word = (w: unknown) => w === null || (isRec(w) && hasExactKeys(w, ['from', 'to', 'count']) && isStr(w.from) && isStr(w.to) && isUint(w.count));
  return (
    isRec(v) &&
    hasExactKeys(v, ['recId', 'lines', 'word', 'undo']) &&
    isStr(v.recId) &&
    Array.isArray(v.lines) &&
    v.lines.every(line) &&
    word(v.word) &&
    Array.isArray(v.undo) &&
    v.undo.every(edit)
  );
}

function isDiffMark(v: unknown): v is DiffMark {
  return (
    isRec(v) &&
    hasExactKeys(v, ['kind', 'at', 'page', 'y', 'height']) &&
    isStr(v.kind) &&
    DIFF_KINDS.includes(v.kind) &&
    isTextPos(v.at) &&
    isUint(v.page) &&
    isNum(v.y) &&
    isNum(v.height)
  );
}

export function isHistoryCount(v: unknown): v is HistoryCount {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'revision', 'same', 'count']) &&
    isStr(v.docId) &&
    isUint(v.revision) &&
    typeof v.same === 'boolean' &&
    (v.count === null || isUint(v.count))
  );
}

export function isHistoryDiff(v: unknown): v is HistoryDiff {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'version', 'revision', 'tooMany', 'added', 'changed', 'removed', 'marks']) &&
    isStr(v.docId) &&
    isUint(v.version) &&
    isUint(v.revision) &&
    typeof v.tooMany === 'boolean' &&
    isUint(v.added) &&
    isUint(v.changed) &&
    isUint(v.removed) &&
    Array.isArray(v.marks) &&
    v.marks.every(isDiffMark)
  );
}

export function isHistoryRestored(v: unknown): v is HistoryRestored {
  return (
    isRec(v) &&
    hasExactKeys(v, ['summary', 'before', 'targetAtMs']) &&
    isDocSummary(v.summary) &&
    isUint(v.before) &&
    isUint(v.targetAtMs)
  );
}

// ---- 자동 업데이트 (`update_status`·`update_check`·`update_auto`·`update_install`·`update_relocate`, 이벤트 `bitgeul://update`) ----
/** `off`: 이 판은 업데이트를 받지 못한다(개발 빌드, 공개 열쇠 없음). */
export type UpdatePhase = 'off' | 'idle' | 'checking' | 'downloading' | 'ready' | 'installing' | 'installed';
export interface UpdateStatus {
  phase: UpdatePhase;
  current: string;
  latest: string | null;
  notes: string[];
  received: number;
  bytes: number;
  /** 자동 업데이트 켬. */
  auto: boolean;
  /** 마지막으로 확인을 마친 때(ms). 이번에 켠 뒤로만. */
  checkedAt: number | null;
  /** 마지막 확인·받기·설치의 실패. */
  error: ErrorCode | null;
  /** 이번에 켜면서 새 판으로 바뀌었으면 바뀐 것(버전은 `current`). */
  arrived: { notes: string[] } | null;
  /** 맥에서 새 버전을 깔 수 없는 자리의 앱이다(dmg 안, 내려받은 뒤 옮기지 않고 연 것). 이 실행 동안 바뀌지 않는다. */
  misplaced: boolean;
}

// 화면부와 핵심부(crates/bitgeul-core/src/protocol.rs)가 주고받는 규약 타입.
// Rust 쪽과 한 글자도 다르지 않게 유지한다.

export type DocId = string;
export type DocFormat = 'hwp' | 'hwpx' | 'hwp3' | 'hml';
export type OpenStage = 'queued' | 'reading' | 'layout';
export type ErrorCode =
  | 'NOT_FOUND' | 'READ_FAILED' | 'TOO_LARGE' | 'EMPTY_FILE' | 'UNSUPPORTED_FORMAT' | 'ENCRYPTED'
  | 'DRM_PROTECTED' | 'DISTRIBUTION' | 'CORRUPT'
  | 'ENGINE_PANIC' | 'RENDER_FAILED' | 'PAGE_OUT_OF_RANGE' | 'UNKNOWN_DOC' | 'NOT_READY' | 'ENGINE_GONE'
  | 'BAD_ARGS' | 'UNKNOWN_COMMAND' | 'FORBIDDEN';
export interface CmdError { code: ErrorCode; message: string }
export interface AppInfo { name: string; version: string }
export type DocStatus =
  | { state: 'opening'; elapsedMs: number; stage: OpenStage }
  | { state: 'ready'; pageCount: number }
  | { state: 'failed'; error: CmdError };
export interface DocSummary { docId: DocId; name: string; format: DocFormat | null; status: DocStatus; existing: boolean }
export interface PageBox { index: number; width: number; height: number; pageNumber: number }
export interface PagesInfo { docId: DocId; pageCount: number; pages: PageBox[] }
export interface PageSvg { docId: DocId; page: number; rev: number; svg: string }

export interface Backend {
  appInfo(): Promise<AppInfo>;
  docList(): Promise<DocSummary[]>;
  docStatus(docId: DocId): Promise<DocSummary>;
  docPages(docId: DocId): Promise<PagesInfo>;
  pageSvg(docId: DocId, page: number): Promise<PageSvg>;
  docClose(docId: DocId): Promise<void>;
  openDialog(): Promise<DocSummary[]>; // 브라우저에서는 []
  devOpenPath(path: string): Promise<DocSummary>; // Tauri에서는 FORBIDDEN
  onDocsAdded(cb: (docs: DocSummary[]) => void): () => void; // 브라우저에서는 아무 일도 안 하는 해제 함수
}

// ---- 타입 가드 ----

const ERROR_CODES: readonly string[] = [
  'NOT_FOUND', 'READ_FAILED', 'TOO_LARGE', 'EMPTY_FILE', 'UNSUPPORTED_FORMAT', 'ENCRYPTED',
  'DRM_PROTECTED', 'DISTRIBUTION', 'CORRUPT',
  'ENGINE_PANIC', 'RENDER_FAILED', 'PAGE_OUT_OF_RANGE', 'UNKNOWN_DOC', 'NOT_READY', 'ENGINE_GONE',
  'BAD_ARGS', 'UNKNOWN_COMMAND', 'FORBIDDEN',
];
const FORMATS: readonly string[] = ['hwp', 'hwpx', 'hwp3', 'hml'];
const STAGES: readonly string[] = ['queued', 'reading', 'layout'];

type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const isStr = (v: unknown): v is string => typeof v === 'string';
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const isUint = (v: unknown): v is number => isNum(v) && Number.isInteger(v) && v >= 0;

export function isCmdError(v: unknown): v is CmdError {
  return isRec(v) && isStr(v.code) && ERROR_CODES.includes(v.code) && isStr(v.message);
}

function isDocStatus(v: unknown): v is DocStatus {
  if (!isRec(v)) return false;
  switch (v.state) {
    case 'opening':
      return isUint(v.elapsedMs) && isStr(v.stage) && STAGES.includes(v.stage);
    case 'ready':
      return isUint(v.pageCount);
    case 'failed':
      return isCmdError(v.error);
    default:
      return false;
  }
}

export function isDocSummary(v: unknown): v is DocSummary {
  return (
    isRec(v) &&
    isStr(v.docId) &&
    isStr(v.name) &&
    (v.format === null || (isStr(v.format) && FORMATS.includes(v.format))) &&
    isDocStatus(v.status) &&
    typeof v.existing === 'boolean'
  );
}

function isPageBox(v: unknown): v is PageBox {
  return isRec(v) && isUint(v.index) && isNum(v.width) && isNum(v.height) && isUint(v.pageNumber);
}

export function isPagesInfo(v: unknown): v is PagesInfo {
  return (
    isRec(v) && isStr(v.docId) && isUint(v.pageCount) && Array.isArray(v.pages) && v.pages.every(isPageBox)
  );
}

export function isPageSvg(v: unknown): v is PageSvg {
  return isRec(v) && isStr(v.docId) && isUint(v.page) && isUint(v.rev) && isStr(v.svg);
}

// 화면부와 핵심부(crates/bitgeul-core/src/protocol.rs)가 주고받는 규약 타입.
// Rust 쪽과 한 글자도 다르지 않게 유지한다.

export type DocId = string;
export type DocFormat = 'hwp' | 'hwpx' | 'hwp3' | 'hml';
export type OpenStage = 'queued' | 'reading' | 'layout';
// 오류 코드 목록이 곧 타입이다(목록 하나만 고치면 된다). 핵심부 `ErrorCode::ALL`과 같은 순서이고,
// `error_codes.json` 계약 시험이 두 목록이 정확히 같은지 확인한다.
export const ERROR_CODES = [
  'NOT_FOUND', 'READ_FAILED', 'TOO_LARGE', 'EMPTY_FILE', 'UNSUPPORTED_FORMAT', 'ENCRYPTED',
  'DRM_PROTECTED', 'DISTRIBUTION', 'CORRUPT',
  'ENGINE_PANIC', 'RENDER_FAILED', 'PAGE_OUT_OF_RANGE', 'UNKNOWN_DOC', 'NOT_READY', 'ENGINE_GONE',
  'BAD_ARGS', 'UNKNOWN_COMMAND', 'FORBIDDEN',
] as const;
export type ErrorCode = (typeof ERROR_CODES)[number];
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
//
// 엄격(strict): 키 집합이 정확히 같아야 한다(여분 필드도 거절). 계약 시험이 Rust 쪽 직렬화와 한 글자도
// 다르지 않은지 가리는 데 쓴다. `isDocSummary` 등은 모두 엄격하다.
// 관대(lenient): 필요한 필드만 본다. 실행 중 화면(`backend.ts`)이 핵심부 오류를 알아볼 때 쓰는
// `isCmdError`뿐이다. 핵심부가 오류 객체에 필드를 더해도 화면이 오류를 "내부 오류"로 잘못 읽지 않게 한다.

const FORMATS: readonly string[] = ['hwp', 'hwpx', 'hwp3', 'hml'];
const STAGES: readonly string[] = ['queued', 'reading', 'layout'];

type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const isStr = (v: unknown): v is string => typeof v === 'string';
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const isUint = (v: unknown): v is number => isNum(v) && Number.isInteger(v) && v >= 0;

/** 키 집합이 `keys`와 정확히 같은가. */
function hasExactKeys(v: Rec, keys: readonly string[]): boolean {
  const own = Object.keys(v);
  return own.length === keys.length && keys.every((k) => Object.prototype.hasOwnProperty.call(v, k));
}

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
      return hasExactKeys(v, ['state', 'pageCount']) && isUint(v.pageCount);
    case 'failed':
      return hasExactKeys(v, ['state', 'error']) && isCmdErrorStrict(v.error);
    default:
      return false;
  }
}

export function isDocSummary(v: unknown): v is DocSummary {
  return (
    isRec(v) &&
    hasExactKeys(v, ['docId', 'name', 'format', 'status', 'existing']) &&
    isStr(v.docId) &&
    isStr(v.name) &&
    (v.format === null || (isStr(v.format) && FORMATS.includes(v.format))) &&
    isDocStatus(v.status) &&
    typeof v.existing === 'boolean'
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
    hasExactKeys(v, ['index', 'width', 'height', 'pageNumber']) &&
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

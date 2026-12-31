// 백엔드와 말하는 유일한 곳. Tauri 안에서는 invoke, 일반 브라우저에서는 개발 서버(HTTP).
import { invoke, isTauri } from '@tauri-apps/api/core';
import { onDocsAdded } from './native';
import type { PdfExported, PrintOptions, PrintSent, PrinterDuplex, Printers } from './export/types';
import {
  isCmdError,
  type AiPrepared,
  type AlterOp,
  type AppInfo,
  type Power,
  type Backend,
  type Caret,
  type CaretAt,
  type CaretSpot,
  type CellSel,
  type CheckResult,
  type CmdError,
  type DocCatalog,
  type DocBrief,
  type FormFilled,
  type FormSheet,
  type DocDues,
  type DocSource,
  type DocBookmarks,
  type DocMemos,
  type PageNumberState,
  type DocId,
  type DocSummary,
  type SavedAs,
  type SavedCopy,
  type ConvertReport,
  type SessionRestore,
  type OutsideReport,
  type TabRef,
  type RecentList,
  type RichCopy,
  type TableRef,
  type CellRange,
  type CellsCopy,
  type EditCmd,
  type EditResult,
  type ErrorCode,
  type FileReport,
  type FindOptions,
  type FindRange,
  type FindRects,
  type FindResult,
  type FormatState,
  type HistoryCount,
  type HistoryDiff,
  type HistoryList,
  type HistoryRestored,
  type HistorySvg,
  type LinkAt,
  type MarginKind,
  type Motion,
  type Moved,
  type DocTables,
  type PagePictures,
  type PageSetup,
  type PageSvg,
  type PagesInfo,
  type PicInfo,
  type PickedPictures,
  type RecAudio,
  type LineEdit,
  type RecEdited,
  type Selection,
  type SlotAt,
  type TextPos,
  type UpdateStatus,
  type ZoneInfo,
  type DocFormat, type NewDocFormat,
  type DataOpened,
  type DefaultsStatus,
} from './protocol';

export type { AppInfo } from './protocol';

/**
 * 화면이 쓰는 백엔드: 규약의 `Backend`에 T18a의 명령을 더한 것.
 * (`protocol.ts`는 다른 작업이 고치는 중이라 여기 둔다. 합칠 때 `Backend`로 옮긴다.)
 */
export interface AppBackend extends Backend {
  /** 지금 저장하고 저장 상태가 가라앉을 때까지(핵심부 한도 15초) 기다린 요약. */
  docFlush(docId: DocId): Promise<DocSummary>;
  // ---- M3f 새 문서 ----
  /** 빈 문서를 새 탭으로 만든다(`doc_new`, 형식이 없으면 hwpx). 핵심부는 `opening` 요약을 주고 뒤에 ready가 된다. */
  docNew(format?: NewDocFormat): Promise<DocSummary>;
  /** 이름 없는 문서를 저장하지 않고 닫고 그 파일을 지운다(`doc_discard`). 되살리다 열지 못한 것도 받는다. */
  docDiscard(docId: DocId): Promise<void>;
  // ---- M3c 그림 넣기 (경로를 다루는 Tauri 전용 명령) ----
  /** 그림 고르기 창을 열어 고른 파일의 묶음을 받는다. 취소하거나 브라우저면 빈 묶음(브라우저는 화면이 input 길을 쓴다). */
  pictureDialog(docId: DocId): Promise<PickedPictures>;
  /** Rust가 들고 있는 끌어 놓은 그림 묶음(`dropId`)을 꺼낸다(한 번만). 없거나 지났거나 브라우저면 빈 묶음. */
  picturesFromDrop(dropId: number): Promise<PickedPictures>;
  /** 묶음의 `index`번째 파일의 바이트. `head`가 있으면 앞의 그만큼만. 놓았거나 지난 묶음이면 `NOT_FOUND`. */
  pictureRead(pick: number, index: number, head: number | null): Promise<Uint8Array>;
  /** 다 쓴 묶음을 놓는다. */
  picturesDone(pick: number): Promise<void>;
  // ---- 첫 바퀴 D1 키 보관 (키는 넘기기만 하고 돌려받지 않는다) ----
  // ---- 첫 바퀴 B4 PDF·인쇄 (경로는 어디에도 없다) ----
  /** PDF를 원본 옆에 만든다(`pdf_export`). 둘 곳이 없으면(이름 없는 문서 등) 만들지 않고 `needsPlace: true`. 쪽 범위가 틀리면 `PAGE_RANGE`. */
  pdfExport(docId: DocId, range?: string): Promise<PdfExported>;
  /** 저장 대화 상자(Rust)로 고른 자리에 PDF를 쓴다(`pdf_save_dialog`). 취소하면 null. 브라우저는 대화 상자가 없어 null. */
  pdfSaveDialog(docId: DocId, range?: string): Promise<PdfExported | null>;
  /** 프린터 목록(`print_list`). 하나도 없으면 오류 `NO_PRINTER`. */
  printList(): Promise<Printers>;
  /** 고른 프린터 하나의 양면 지원(`print_duplex`). 목록에 있던 이름만. */
  printDuplex(printer: string): Promise<PrinterDuplex>;
  /** 고른 프린터로 보낸다(`doc_print`). */
  docPrint(docId: DocId, printer: string, opts: PrintOptions): Promise<PrintSent>;
  /** 키가 저장돼 있는지와 보안 저장소를 쓸 수 있는지(`secret_status`). 값·길이는 오지 않는다. `retry`면 읽지 못한 답을 다시 읽는다. */
  secretStatus(provider: SecretProvider, retry?: boolean): Promise<SecretStatus>;
  /** 키를 보안 저장소에 넣는다(`secret_set`). 실패해도 오류에 키가 실리지 않는다. */
  secretSet(provider: SecretProvider, key: string): Promise<void>;
  /** 저장된 키를 지운다(`secret_delete`). */
  secretDelete(provider: SecretProvider): Promise<void>;
  /** 저장된 키가 맞는지 묻는다(`secret_test`). 문서 글을 보내지 않고 토큰을 쓰지 않는다. 키가 없으면 `AI_NO_KEY`. */
  secretTest(provider: SecretProvider): Promise<SecretTest>;
  // ---- 첫 바퀴 D3 말로 고치기 (문서 글은 화면이 모으지 않는다: 핵심부가 읽어 가리고, 보낼 글을 그대로 보여 준다) ----
  /** 보낼 것을 짜 두고 보여 준다(`ai_prepare`, 통신 없음). 키가 없으면 `AI_NO_KEY`. */
  aiPrepare(docId: DocId, prompt: string, at: AiAt): Promise<AiPrepared>;
  /** 짜 둔 것을 그대로 보내고 제안을 받는다(`ai_suggest`). 짠 뒤나 기다리는 동안 문서가 바뀌면 `AI_STALE`. */
  aiSuggest(docId: DocId, prepId: string): Promise<AiSuggestion>;
  /** 받은 공문 정리에 보낼 문서 글 전체를 짜 두고 보여 준다(`ai_prepare`의 `brief`, 통신 없음). 보기만 되는 문서에서도 된다. 너무 길면 `AI_TOO_LONG`. */
  aiPrepareBrief(docId: DocId): Promise<AiPrepared>;
  /** 짜 둔 문서 글을 그대로 보내고 할 일을 받는다(`ai_brief`). 짠 뒤 문서가 바뀌었으면 보내지 않고 `AI_STALE`. 기다리는 동안은 고쳐도 된다. */
  aiBrief(docId: DocId, prepId: string): Promise<DocBrief>;
  /** 양식의 빈칸 모두와, 붙여 넣은 자료(비어도 된다)에서 이름이 맞는 값(`form_read`, 통신 없음). 고칠 수 없는 문서면 `NOT_EDITABLE`. */
  formRead(docId: DocId, text: string): Promise<FormSheet>;
  /** 규칙이 채우지 못한 빈칸의 이름과 자료를 짜 두고 보여 준다(`ai_prepare`의 `fill`, 통신 없음). 남은 빈칸이 없으면 `miss`의 `blank`. */
  aiPrepareFill(docId: DocId, text: string): Promise<AiPrepared>;
  /** 짜 둔 것을 그대로 보내고 빈칸의 값을 받는다(`ai_fill`). 문서를 고치지 않는다. */
  aiFill(docId: DocId, prepId: string): Promise<FormFilled>;
  /** 이 문서의 AI를 끄거나(`off: true`) 켠다. `off`가 없으면 지금 값만 준다(`ai_doc`). 막혔으면 `why`가 그 까닭이다. */
  aiDoc(docId: DocId, off?: boolean): Promise<AiDoc>;
  /** AI를 끈 기록을 비운다(`ai_off_clear`). 앞서 끈 문서도 모두 풀린다. */
  aiOffClear(): Promise<void>;
  /** 진행 중인 AI 요청을 그만둔다(`ai_cancel`). 답이 와도 버린다. `target`이 없으면 고치기만, `'summary'`면 녹음 요약만, `'brief'`면 공문 정리만, `'fill'`이면 양식 채우기만. */
  aiCancel(target?: AiCancelTarget): Promise<void>;
  // ---- 첫 바퀴 E3 녹음 요약 (화면은 녹음 번호만 보낸다: 핵심부가 받아 적은 글을 읽어 가려서 보낸다. 소리는 보내지 않는다) ----
  /** 녹음을 요약한다(`ai_summarize`). 만들어 둔 것이 있으면 보내지 않고 그것을 준다(`again`이면 새로). 받아 적은 글이 없으면 `NO_TRANSCRIPT`. */
  aiSummarize(recId: string, again?: boolean): Promise<RecSummary>;
  // ---- 첫 바퀴 A3 모두 제거 (경로는 오지 않는다: 종류·개수·크기만) ----
  /** 지울 것의 목록과 크기(`wipe_plan`). 아무것도 지우지 않는다. */
  wipePlan(): Promise<WipePlan>;
  /** 빛글 데이터를 지운다(`wipe_run`). 지금 지울 수 없으면 `WIPE_BLOCKED`. 문서 파일은 지우지 않는다. */
  wipeRun(): Promise<WipeDone>;
  /** 앱 데이터 폴더를 파일 관리자로 연다(`data_open`). 폴더가 없으면 `opened: false`. 경로는 주고받지 않는다. */
  dataOpen(): Promise<DataOpened>;
  /** hwp·hwpx의 기본 앱: 상태, 물음을 보였다, 빛글로, 되돌리기. */
  defaultsStatus(): Promise<DefaultsStatus>;
  defaultsAsked(): Promise<DefaultsStatus>;
  defaultsSet(): Promise<DefaultsStatus>;
  defaultsUnset(): Promise<DefaultsStatus>;
  // ---- 첫 바퀴 E2 음성 모델 (경로는 오지 않는다: 있음·크기·받은 바이트만) ----
  /** 음성 모델 상태(`model_status`). */
  modelStatus(): Promise<ModelStatus>;
  /** 뒤에서 받기 시작하고 바로 돌아온다(`model_download`). 모델이 아직 정해지지 않았으면 `MODEL_UNAVAILABLE`. */
  modelDownload(): Promise<ModelStatus>;
  /** 받는 중이면 멈춘다. 받은 만큼은 남아 다음 `modelDownload`가 잇는다(`model_cancel`). */
  modelCancel(): Promise<ModelStatus>;
  /** 받는 중이면 그만두고, 받다 만 것과 받아 둔 모델을 지운다(`model_delete`). */
  modelDelete(): Promise<ModelStatus>;
  // ---- 첫 바퀴 E3a 녹음 (경로는 오지 않는다. 소리는 화면으로 오지 않고 글만 온다) ----
  /** 문서에 딸린 녹음을 시작한다(`rec_start`). 이미 녹음 중이면 `REC_BUSY`, 마이크가 없으면 `NO_MIC`, 운영체제가 막았으면 `MIC_DENIED`. */
  recStart(docId: DocId): Promise<{ recId: string }>;
  /** 녹음을 멈춘다(`rec_stop`). 녹음 중이 아니면 `BAD_ARGS`. */
  recStop(): Promise<RecInfo>;
  /** 지금 녹음 상태와 `since`번째 줄부터의 받아 적은 줄(`rec_status`). */
  recStatus(since?: number): Promise<RecStatus>;
  /** 녹음을 처음부터 다시 듣고 글로 바꾼다(`rec_transcribe`). 바로 돌아오고 그 뒤 `rec_status`가 그 녹음의 상태를 준다. 바쁘면 `REC_BUSY`, 모델이 없으면 `MODEL_MISSING`. */
  recTranscribe(recId: string): Promise<RecInfo>;
  /** 운영체제의 마이크 권한 화면을 연다(앱 명령 `mic_settings`, 맥에서만 단추가 보인다). */
  micSettings(): Promise<void>;
  /** 최근 100ms의 목소리 크기(`rec_level`, 0~1). 녹음 중이 아니면 0. 빛 무대와 막대의 파형이 녹음 중에만 함께 초당 10번 묻는다(`rec/voice`). */
  recLevel(): Promise<{ level: number }>;
  /** 문서에 딸린 녹음 목록(`rec_list`). */
  recList(docId?: DocId): Promise<RecItem[]>;
  /** 지난 녹음 하나와 받아 적은 줄(`rec_open`). 녹음 중인 것은 `REC_BUSY`. */
  recOpen(recId: string): Promise<RecOpened>;
  /** 녹음을 소리·글·요약과 함께 지운다(`rec_delete`). 되돌릴 수 없다. 녹음하거나 받아 적는 중이면 `REC_BUSY`. */
  recDelete(recId: string): Promise<void>;
  /** 녹음의 `fromMs`부터 `ms`(1~30000)만큼의 소리(`rec_audio`, 두 번째 바퀴 H1). 쓰는 중이면 `REC_BUSY`, 없으면 `NOT_FOUND`. */
  recAudio(recId: string, fromMs: number, ms: number): Promise<RecAudio>;
  // ---- R3b 받아 적은 글 고치기와 낱말 목록 ----
  /** 받아 적은 줄을 고쳐 저장한다(`rec_edit`). `spread`면 고친 낱말을 다른 줄에서도 바꾼다. 받아 적는 중이면 `REC_BUSY`, 그사이 달라졌으면 `BAD_ARGS`. */
  recEdit(recId: string, edits: LineEdit[], spread: boolean): Promise<RecEdited>;
  /** 낱말 목록(`rec_words`). 다음 받아 적기부터 쓴다. */
  recWords(): Promise<string[]>;
  /** 낱말 목록을 통째로 바꾼다(`rec_words_set`). 다듬은 목록을 준다. 200개나 한 낱말 40자를 넘으면 `BAD_ARGS`. */
  recWordsSet(words: string[]): Promise<string[]>;
  // ---- 자동 업데이트 (파일 주소·경로는 오지 않는다) ----
  updateStatus(): Promise<UpdateStatus>;
  /** 사람이 누른 확인. 뒤에서 돌고 곧바로 답한다(새것이 있으면 받기까지). */
  updateCheck(): Promise<UpdateStatus>;
  updateAuto(on: boolean): Promise<UpdateStatus>;
  /** 받은 파일을 다시 확인하고 깐다. 끝나면 `installed`. */
  updateInstall(): Promise<UpdateStatus>;
  /** `misplaced`인 맥 앱을 응용 프로그램 폴더로 옮긴다. 성공한 뒤 다시 켜면 옮긴 자리의 앱이 열린다. */
  updateRelocate(): Promise<UpdateStatus>;
}

/** `ai_cancel`이 그만둘 것. */
export type AiCancelTarget = 'suggest' | 'summary' | 'brief' | 'fill';

/** 요약 항목의 근거: 받아 적은 글의 줄 번호(0부터)와 그 줄의 시작 시각. */
export interface SummarySource {
  line: number;
  startMs: number;
}

/** 결정 사항 하나. `grounded`가 거짓이면 근거 줄을 찾지 못한 것(문서에 넣지 않는다). */
export interface SummaryItem {
  text: string;
  sources: SummarySource[];
  grounded: boolean;
}

/** 할 일 하나. 담당·기한은 말한 것이 있을 때만 온다. */
export interface SummaryTodo extends SummaryItem {
  owner?: string;
  due?: string;
}

/** `ai_summarize`의 답(첫 바퀴 E3). */
export interface RecSummary {
  recId: string;
  summary: string;
  decisions: SummaryItem[];
  todos: SummaryTodo[];
  /** 이 요약을 만든 뒤 받아 적은 글을 고쳤다. */
  stale?: boolean;
}

/** `model_status`의 답(첫 바퀴 E2). */
export interface ModelStatus {
  /** 해시가 맞은 모델 파일이 있다. */
  present: boolean;
  /** 있으면 그 크기, 없으면 받을 크기(모델이 정해지지 않았으면 0). */
  bytes: number;
  /** 받는 중이면 지금까지 받은 바이트. */
  received: number;
  /** 받는 중이 아닐 때, 받아 두어 이어 받을 바이트. */
  kept: number;
  downloading: boolean;
  /** 받을 모델이 정해져 있다(거짓이면 "아직 준비 중"). */
  available: boolean;
  /** 마지막 받기가 실패한 까닭. */
  error: ErrorCode | null;
}

/** 녹음 하나의 요약. */
export interface RecInfo {
  recId: string;
  docId: DocId;
  ms: number;
  hasTranscript: boolean;
}

/** 받아 적은 한 줄. */
export interface RecLine {
  startMs: number;
  endMs: number;
  text: string;
}

/** `rec_list`의 한 줄. `startedAtMs`부터의 칸은 둘째 판의 것이라 옛 핵심부는 주지 않는다(그때는 차례도 오래된 것부터다, `newestFirst`). */
export interface RecItem {
  recId: string;
  ms: number;
  hasTranscript: boolean;
  startedAtMs?: number;
  hasSummary?: boolean;
  /** 받아 적은 첫 글(40자까지). 없으면 빈 글. */
  firstText?: string;
  /** `docId`를 줬을 때 그 문서의 것인가. */
  mine?: boolean;
}

/** `rec_open`의 답. */
export interface RecOpened {
  item: RecItem;
  lines: RecLine[];
}

/**
 * 전사가 어디까지 왔는가. off: 전사기 없음(모델이 없고 받는 중도 아님), waiting: 모델을 받는 중이라 기다림, live: 따라가며 받아 적음,
 * catchup: 밀린 소리를 따라잡는 중, refine: 멈춘 뒤 처음부터 다시 듣고 바로잡는 중, done: 끝, failed: 전사기가 망가짐.
 */
export type RecStage = 'off' | 'waiting' | 'live' | 'catchup' | 'refine' | 'done' | 'failed';

/** 아직 확정되지 않은 글(옅게 보인다). */
export interface RecTail {
  startMs: number;
  text: string;
}

/**
 * `rec_status`의 답. `lines`는 전사가 없는 핵심부에서는 없을 수 있다(없으면 빈 목록으로 본다).
 * 멈춘 뒤에는 `recording: false`이고 나머지는 방금 녹음의 것이다(다음 녹음이 시작될 때까지).
 */
export interface RecStatus {
  recording: boolean;
  recId?: string | null;
  ms: number;
  /** 그 녹음의 전사가 아직 도는가. 멈춘 뒤에도 참이면 줄이 더 온다. 거짓이면 이 답의 `lines`가 마지막이다. */
  transcribing?: boolean;
  lines?: RecLine[];
  // 녹음·전사 둘째 판의 칸. 옛 핵심부는 주지 않는다(없으면 `RecSession`이 옛 뜻으로 읽는다).
  /** 줄 목록이 통째로 바뀐 횟수. 앞서 받은 값과 다르면 처음부터 다시 받는다. */
  rev?: number;
  tail?: RecTail | null;
  /** 3초 넘게 들어온 소리가 모두 0이다: 마이크가 막혔거나 꺼졌다. */
  silent?: boolean;
  stage?: RecStage;
  /** 글로 바꾼 소리의 끝(ms). 따라잡기·바로잡기의 진행(전체는 `ms`). */
  transcribedMs?: number;
}

/** 첫 출시가 받는 키 제공자. */
export type SecretProvider = 'anthropic';

/** AI 제안의 바뀔 곳 하나. `start`·`end`는 한 문단 안 범위이고 그 범위의 지금 글이 `find`다. */
export interface AiChange {
  start: TextPos;
  end: TextPos;
  find: string;
  replace: string;
  reason: string;
  /** 문서에 넣을 것: 정말 바뀌는 글자만(문서 차례, 서로 겹치지 않음). 하나도 빼지 않고 함께 넣는다. */
  edits: AiEdit[];
}

/** `ReplaceRange` 하나와 같은 값: `start`~`end`의 지금 글 `expect`를 `text`로. */
export interface AiEdit {
  start: TextPos;
  end: TextPos;
  text: string;
  expect: string;
}

/**
 * `ai_prepare`에 주는 자리: 커서나 고른 글의 한쪽 끝(`from`)과 다른 끝(`to`). `bare`: 고른 글에 앞뒤 문단을 붙이지 않는다. `typing`: 글을
 * 치는 동안 저절로 묻는다.
 */
export interface AiAt {
  from?: TextPos;
  to?: TextPos;
  /** 고른 칸들. 있으면 핵심부는 `from`과 `to`를 보지 않는다. */
  cells?: CellSel;
  bare?: boolean;
  typing?: boolean;
  /** 맞춤법과 문장 검토. 고른 글이나 칸이 없으면 문서 전체, `from`만 있으면 그 문단부터다. 부탁하는 말은 덧붙일 말이고 비어도 된다. */
  purpose?: 'review';
  /** 나눠 보던 검토를 `from`부터 이어 볼 때, 그때 남아 있던 문단의 수. */
  left?: number;
}

/** `ai_suggest`의 답. */
/** `ai_doc`의 답. */
export interface AiDoc { off: boolean; why: ErrorCode | null }
export interface AiSuggestion {
  id: string;
  changes: AiChange[];
  note: string;
  /** 문서와 맞지 않거나 잠긴 곳을 건드려 뺀 제안의 수. `changes`에 있는 것은 모두 넣을 수 있다. */
  dropped: number;
  /** 한 번에 보일 수 있는 수(`AI_CHANGES_MAX`)를 넘어 살펴보지 않은 제안의 수. 다시 부탁하면 받을 수 있다. */
  more: number;
}

/** `secret_status`의 답. */
export interface SecretStatus {
  saved: boolean;
  available: boolean;
}

/** `secret_test`의 답: 맞음, 틀림, 지금 이 키로는 쓸 수 없음(까닭은 가르지 않는다), 확인 못 함. 잔액과 한도는 모른다. */
export interface SecretTest {
  state: 'valid' | 'invalid' | 'unusable' | 'unknown';
}

/** 모두 제거가 지우는 것의 종류(`wipe_plan`). */
export type WipeKind = 'history' | 'untitled' | 'recordings' | 'models' | 'cache' | 'logs' | 'settings' | 'keys';

/** `wipe_plan`의 답. 경로가 없다. */
export interface WipePlan {
  items: { kind: WipeKind; count: number; bytes: number }[];
  /** 이름을 정하지 않은 문서 수. */
  untitledDocs: number;
  blocked: boolean;
  /** 막힌 까닭(막히지 않았으면 null). */
  reason: 'untitled' | 'recording' | 'folder' | null;
}

/** `wipe_run`의 답. */
export interface WipeDone {
  removedBytes: number;
  /** 보안 저장소의 키를 지웠다(저장소에 닿지 못하면 false). */
  keysRemoved: boolean;
  /** 지우지 못한 항목 수(다시 하면 이어 지운다). */
  leftover: number;
}

const DEV_URL: string = import.meta.env.VITE_BITGEUL_DEV_URL ?? 'http://127.0.0.1:8787';

/** Tauri와 개발 서버의 실패를 같은 모양으로 만든다. */
export class BackendError extends Error {
  code: ErrorCode;
  constructor(e: CmdError) {
    super(e.message);
    this.name = 'BackendError';
    this.code = e.code;
  }
}

/** 오류 문구는 규약 표 그대로 핵심부가 준다. 모양을 알 수 없을 때만 쓰는 대비용. */
function internalError(code: ErrorCode): BackendError {
  return new BackendError({ code, message: `내부 오류입니다(코드: ${code}).` });
}

/** Tauri 전용 명령(`dispatch` 밖, `src-tauri/src/open.rs`)을 부른다. */
async function invokeTauri<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch (e) {
    throw isCmdError(e) ? new BackendError(e) : internalError('ENGINE_GONE');
  }
}

/** 개발 서버 전용 명령(`dev_*`). 배포 앱(Tauri)에서 화면부가 경로를 보내는 일은 없다. */
async function devCall<T>(name: string, args: unknown): Promise<T> {
  if (isTauri()) throw internalError('FORBIDDEN');
  return call<T>(name, args);
}

async function call<T>(name: string, args: unknown = null): Promise<T> {
  if (isTauri()) {
    try {
      return await invoke<T>('cmd', { name, args });
    } catch (e) {
      throw isCmdError(e) ? new BackendError(e) : internalError('ENGINE_GONE');
    }
  }
  let res: Response;
  try {
    res = await fetch(`${DEV_URL}/cmd/${name}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(args),
    });
  } catch {
    throw internalError('ENGINE_GONE');
  }
  let body: unknown;
  try {
    body = await res.json();
  } catch {
    throw internalError('ENGINE_GONE');
  }
  if (!res.ok) {
    const err = (body as { error?: unknown } | null)?.error;
    throw isCmdError(err) ? new BackendError(err) : internalError('ENGINE_GONE');
  }
  return body as T;
}

/** 바이트를 base64로. 20MB까지 한 번에 `fromCharCode`에 펼치지 않도록 덩어리로 나눈다. */
function toBase64(bytes: Uint8Array): string {
  const CHUNK = 0x8000;
  let bin = '';
  for (let i = 0; i < bytes.length; i += CHUNK) {
    bin += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
  }
  return btoa(bin);
}

const NO_PICTURES: PickedPictures = { pick: 0, files: [] };

export function createBackend(): AppBackend {
  return {
    appInfo: () => call<AppInfo>('app_info'),
    appPower: () => call<{ power: Power }>('app_power'),
    docList: () => call<DocSummary[]>('doc_list'),
    docStatus: (docId: DocId) => call<DocSummary>('doc_status', { docId }),
    docPages: (docId: DocId) => call<PagesInfo>('doc_pages', { docId }),
    pageSvg: (docId: DocId, page: number) => call<PageSvg>('page_svg', { docId, page }),
    docClose: async (docId: DocId) => {
      await call<null>('doc_close', { docId });
    },
    openDialog: async () => {
      if (!isTauri()) return [];
      return invokeTauri<DocSummary[]>('open_dialog');
    },
    devOpenPath: (path: string) => devCall<DocSummary>('doc_open_path', { path }),
    onDocsAdded,
    // ---- M2 편집·저장 ----
    docEdit: (docId: DocId, cmds: EditCmd[], caret?: CaretSpot) => call<EditResult>('doc_edit', { docId, cmds, caret }),
    docUndo: (docId: DocId, caret?: CaretSpot) => call<EditResult | null>('doc_undo', { docId, caret }),
    docRedo: (docId: DocId, caret?: CaretSpot) => call<EditResult | null>('doc_redo', { docId, caret }),
    docCompose: (docId: DocId, at: TextPos, text: string, after?: number) =>
      call<EditResult>('doc_compose', { docId, at, text, after }),
    docHit: (docId: DocId, page: number, x: number, y: number) =>
      call<Caret | null>('doc_hit', { docId, page, x, y }),
    docCaret: (docId: DocId, pos: TextPos, after?: number) => call<CaretAt | null>('doc_caret', { docId, pos, after }),
    docSelect: (docId: DocId, anchor: TextPos, focus: TextPos) =>
      call<Selection>('doc_select', { docId, anchor, focus }),
    docMove: (docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null, after?: number, extend?: boolean) =>
      call<Moved>('doc_move', { docId, pos, motion, preferredX, after, extend }),
    docText: (docId: DocId, from: TextPos, to: TextPos) => call<string>('doc_text', { docId, from, to }),
    docRevertOriginal: (docId: DocId) => call<DocSummary>('doc_revert_original', { docId }),
    // ---- M3g 지난 모습 ----
    historyList: (docId: DocId) => call<HistoryList>('history_list', { docId }),
    historyPageSvg: (docId: DocId, version: number, page: number) =>
      call<HistorySvg>('history_page_svg', { docId, version, page }),
    historyDiff: (docId: DocId, version: number) => call<HistoryDiff>('history_diff', { docId, version }),
    historyCount: (docId: DocId) => call<HistoryCount>('history_count', { docId }),
    historyClose: async (docId: DocId) => {
      await call<null>('history_close', { docId });
    },
    historyRestore: (docId: DocId, version: number) => call<HistoryRestored>('history_restore', { docId, version }),
    docFind: (docId: DocId, query: string, options?: FindOptions, skip?: number) => call<FindResult>('doc_find', { docId, query, options, skip }),
    docFindRects: (docId: DocId, ranges: FindRange[], pages?: [number, number]) =>
      call<FindRects>('doc_find_rects', { docId, ranges, pages }),
    docCheck: (docId: DocId) => call<CheckResult>('doc_check', { docId }),
    docMemos: (docId: DocId) => call<DocMemos>('doc_memos', { docId }),
    docBookmarks: (docId: DocId) => call<DocBookmarks>('doc_bookmarks', { docId }),
    docDues: (docId: DocId) => call<DocDues>('doc_dues', { docId }),
    docSource: (docId: DocId) => call<DocSource>('doc_source', { docId }),
    docSlot: (docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean, enter: boolean, start?: TextPos) =>
      call<SlotAt | null>('doc_slot', { docId, from, start, dir, empty, enter }),
    docLinkAt: (docId: DocId, page: number, x: number, y: number) => call<LinkAt | null>('doc_link_at', { docId, page, x, y }),
    docFlush: (docId: DocId) => call<DocSummary>('doc_flush', { docId }),
    // ---- M3f 새 문서 ----
    docNew: (format?: NewDocFormat) => call<DocSummary>('doc_new', format === undefined ? {} : { format }),
    docDiscard: async (docId: DocId) => {
      await call<null>('doc_discard', { docId });
    },
    // ---- M3c 그림 넣기 ----
    picPut: (docId: DocId, bytes: Uint8Array) => call<PicInfo>('pic_put', { docId, dataB64: toBase64(bytes) }),
    docPictures: (docId: DocId, pages: number[]) => call<PagePictures>('doc_pictures', { docId, pages }),
    // ---- M3e 표 고치기 ----
    tables: (docId: DocId, pages: number[]) => call<DocTables>('doc_tables', { docId, pages }),
    // ---- M3d 글자·문단 모양과 스타일 ----
    docFormat: (docId: DocId, start: TextPos, end: TextPos) => call<FormatState>('doc_format', { docId, start, end }),
    docCopyFormat: async (docId: DocId, start: TextPos, end: TextPos) => {
      await call<null>('doc_copy_format', { docId, start, end });
    },
    docCopyRich: (docId: DocId, revision: number, from: TextPos, to: TextPos) => call<RichCopy | null>('doc_copy_rich', { docId, revision, from, to }),
    docCopyCells: (docId: DocId, revision: number, table: TableRef, range: CellRange) => call<CellsCopy | null>('doc_copy_cells', { docId, revision, table, range }),
    docCatalog: (docId: DocId) => call<DocCatalog>('doc_catalog', { docId }),
    docPageNumber: (docId: DocId, page: number) => call<PageNumberState>('doc_page_number', { docId, page }),
    docPageSetup: (docId: DocId, page: number) => call<PageSetup>('doc_page_setup', { docId, page }),
    docZone: (docId: DocId, page: number, which: MarginKind, at?: { x: number; y: number }) =>
      call<ZoneInfo>('doc_zone', { docId, page, which, ...(at && { x: at.x, y: at.y }) }),
    pictureDialog: async (docId: DocId) => {
      if (!isTauri()) return { ...NO_PICTURES };
      return invokeTauri<PickedPictures>('picture_dialog', { docId });
    },
    picturesFromDrop: async (dropId: number) => {
      if (!isTauri()) return { ...NO_PICTURES };
      return invokeTauri<PickedPictures>('pictures_from_drop', { dropId });
    },
    // 날바이트는 ArrayBuffer로 온다. 웹뷰가 그 길을 막으면 Tauri가 숫자 배열로 준다.
    pictureRead: async (pick: number, index: number, head: number | null) =>
      new Uint8Array(await invokeTauri<ArrayBuffer | number[]>('picture_read', { pick, index, head })),
    picturesDone: (pick: number) => invokeTauri<void>('pictures_done', { pick }),
    saveAsDialog: async (docId: DocId) => {
      if (!isTauri()) return null;
      return invokeTauri<SavedAs | null>('save_as_dialog', { docId });
    },
    saveCopyDialog: async (docId: DocId) => {
      if (!isTauri()) return null;
      return invokeTauri<SavedCopy | null>('save_copy_dialog', { docId });
    },
    docConvert: (docId: DocId, to: DocFormat) => call<ConvertReport>('doc_convert', { docId, to }),
    saveConvertDialog: async (docId: DocId, ticket: number) => {
      if (!isTauri()) return null;
      return invokeTauri<SavedCopy | null>('save_convert_dialog', { docId, ticket });
    },
    docOpenCopy: (copy: number) => call<DocSummary>('doc_open_copy', { copy }),
    sessionRemember: (tabs: TabRef[], active: DocId | null, settled: boolean) => call<void>('session_remember', { tabs, active, settled }),
    sessionRestore: () => call<SessionRestore>('session_restore'),
    docOutside: (docId: DocId) => call<OutsideReport>('doc_outside', { docId }),
    docReload: (docId: DocId) => call<DocSummary>('doc_reload', { docId }),
    recentList: () => call<RecentList>('recent_list'),
    recentCheck: () => call<RecentList>('recent_check'),
    recentOpen: (id: number) => call<DocSummary>('recent_open', { id }),
    recentRemove: (id: number) => call<RecentList>('recent_remove', { id }),
    recentClear: () => call<RecentList>('recent_clear'),
    recentSetEnabled: (enabled: boolean) => call<RecentList>('recent_set_enabled', { enabled }),
    // ---- 첫 바퀴 D1 키 보관 ----
    secretStatus: (provider: SecretProvider, retry?: boolean) => call<SecretStatus>('secret_status', retry ? { provider, retry } : { provider }),
    secretSet: async (provider: SecretProvider, key: string) => {
      await call<unknown>('secret_set', { provider, key });
    },
    secretDelete: async (provider: SecretProvider) => {
      await call<unknown>('secret_delete', { provider });
    },
    secretTest: (provider: SecretProvider) => call<SecretTest>('secret_test', { provider }),
    // ---- 첫 바퀴 D3 말로 고치기 ----
    aiPrepare: (docId: DocId, prompt: string, at: AiAt) => call<AiPrepared>('ai_prepare', { docId, prompt, ...at }),
    aiSuggest: (docId: DocId, prepId: string) => call<AiSuggestion>('ai_suggest', { docId, prepId }),
    aiPrepareBrief: (docId: DocId) => call<AiPrepared>('ai_prepare', { docId, purpose: 'brief' }),
    aiBrief: (docId: DocId, prepId: string) => call<DocBrief>('ai_brief', { docId, prepId }),
    formRead: (docId: DocId, text: string) => call<FormSheet>('form_read', { docId, text }),
    aiPrepareFill: (docId: DocId, text: string) => call<AiPrepared>('ai_prepare', { docId, purpose: 'fill', prompt: text }),
    aiFill: (docId: DocId, prepId: string) => call<FormFilled>('ai_fill', { docId, prepId }),
    aiDoc: (docId: DocId, off?: boolean) => call<AiDoc>('ai_doc', off === undefined ? { docId } : { docId, off }),
    aiOffClear: () => call<void>('ai_off_clear'),
    aiCancel: async (target?: AiCancelTarget) => {
      await call<unknown>('ai_cancel', target === undefined ? {} : { target });
    },
    // ---- 첫 바퀴 E3 녹음 요약 ----
    aiSummarize: (recId: string, again?: boolean) => call<RecSummary>('ai_summarize', again ? { recId, again } : { recId }),
    // ---- 첫 바퀴 A3 모두 제거 ----
    wipePlan: () => call<WipePlan>('wipe_plan', {}),
    wipeRun: () => call<WipeDone>('wipe_run', {}),
    dataOpen: () => call<DataOpened>('data_open', {}),
    defaultsStatus: () => call<DefaultsStatus>('defaults_status', {}),
    defaultsAsked: () => call<DefaultsStatus>('defaults_asked', {}),
    defaultsSet: () => call<DefaultsStatus>('defaults_set', {}),
    defaultsUnset: () => call<DefaultsStatus>('defaults_unset', {}),
    // ---- 첫 바퀴 E2 음성 모델 ----
    modelStatus: () => call<ModelStatus>('model_status', {}),
    modelDownload: () => call<ModelStatus>('model_download', {}),
    modelCancel: () => call<ModelStatus>('model_cancel', {}),
    modelDelete: () => call<ModelStatus>('model_delete', {}),
    // ---- 첫 바퀴 E3a 녹음 ----
    recStart: (docId: DocId) => call<{ recId: string }>('rec_start', { docId }),
    recStop: () => call<RecInfo>('rec_stop', {}),
    recStatus: (since?: number) => call<RecStatus>('rec_status', since === undefined ? {} : { since }),
    recTranscribe: (recId: string) => call<RecInfo>('rec_transcribe', { recId }),
    micSettings: () => invokeTauri<void>('mic_settings'),
    recLevel: () => call<{ level: number }>('rec_level', {}),
    recList: (docId?: DocId) => call<RecItem[]>('rec_list', docId === undefined ? {} : { docId }),
    recOpen: (recId: string) => call<RecOpened>('rec_open', { recId }),
    recDelete: async (recId: string) => void (await call('rec_delete', { recId })),
    recAudio: (recId: string, fromMs: number, ms: number) => call<RecAudio>('rec_audio', { recId, fromMs, ms }),
    recEdit: (recId: string, edits: LineEdit[], spread: boolean) => call<RecEdited>('rec_edit', { recId, edits, spread }),
    recWords: async () => (await call<{ words: string[] }>('rec_words', {})).words,
    recWordsSet: async (words: string[]) => (await call<{ words: string[] }>('rec_words_set', { words })).words,
    // ---- 자동 업데이트 ----
    updateStatus: () => call<UpdateStatus>('update_status', {}),
    updateCheck: () => call<UpdateStatus>('update_check', {}),
    updateAuto: (on: boolean) => call<UpdateStatus>('update_auto', { on }),
    updateInstall: () => call<UpdateStatus>('update_install', {}),
    updateRelocate: () => call<UpdateStatus>('update_relocate', {}),
    // ---- 첫 바퀴 B4 PDF·인쇄 ----
    pdfExport: (docId: DocId, range?: string) => call<PdfExported>('pdf_export', range === undefined ? { docId } : { docId, range }),
    pdfSaveDialog: async (docId: DocId, range?: string) => {
      if (!isTauri()) return null;
      return invokeTauri<PdfExported | null>('pdf_save_dialog', range === undefined ? { docId } : { docId, range });
    },
    printList: () => call<Printers>('print_list', {}),
    printDuplex: (printer: string) => call<PrinterDuplex>('print_duplex', { printer }),
    docPrint: (docId: DocId, printer: string, opts: PrintOptions) =>
      call<PrintSent>('doc_print', {
        docId,
        printer,
        ...(opts.range === undefined ? {} : { range: opts.range }),
        copies: opts.copies,
        duplex: opts.duplex,
        ...(opts.duplexNone ? { duplexNone: true } : {}),
      }),
    devCopyFixture: async (src: string, dst: string) => {
      await devCall<null>('dev_copy_fixture', { src, dst });
    },
    devInspectFile: (path: string) => devCall<FileReport>('dev_inspect_file', { path }),
    devAlterFile: async (path: string, op: AlterOp) => {
      await devCall<null>('dev_alter_file', { path, op });
    },
    devSaveAs: (docId: DocId, path: string) => devCall<DocSummary>('dev_save_as', { docId, path }),
  };
}

export const backend: AppBackend = createBackend();

export const appInfo = () => backend.appInfo();

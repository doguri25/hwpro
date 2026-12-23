// 그림 넣는 길을 화면에 잇는 순수한 갈래(앱·문서 보기가 부른다): 문서 확인, 앱 끌어 놓기, 막대 명령, 넣고 고르기.
// 부품을 모른다: 문서 보기는 `PictureView`로, 알림은 `say`로 받는다.
import type { AppBackend } from '../backend';
import { parseCommand } from '../chrome/commands';
import { refusedIn } from '../edit/zoneText';
import type { PicturesDropped } from '../native';
import { NOT_EDITABLE_TEXT, type Backend, type CaretZone, type DocId, type DocStatus, type ErrorCode, type NewDocFormat, type PicPutResult, type TextPos } from '../protocol';
import { insertFiles, insertPictures, outcomeNotice, type InsertOutcome, type PictureEditor, type Prepared, type Upload, uploader } from './insert';
import type { PictureSession } from './pictureSession.svelte';
import { NO_DOC_TEXT, pictureErrorText, unknownCommandText } from './pictureText';

/** 넣을 그림: 화면이 가진 파일(웹 끌어 놓기·붙여 넣기·웹 /그림) 또는 Rust가 이미 올린 결과(앱 끌어 놓기·앱 /그림). */
export type PictureSource = File[] | PicPutResult;

/** 그림을 받을 문서 보기(DocView가 내놓는 것). */
export interface PictureView {
  /** 창 좌표(논리 px)의 점에 넣는다. */
  dropAt(clientX: number, clientY: number, src: PictureSource): Promise<void>;
  /** 커서 자리에 넣는다. */
  insertAtCaret(src: PictureSource): Promise<void>;
  /** 커서가 든 머리말·꼬리말·각주(아직 그림을 넣을 수 없다). 본문이면 null. */
  inZone?(): CaretZone | null;
}

const VIEW_ONLY_TEXT = '이 문서는 보기만 됩니다.';

/** 그림을 넣을 수 있는 문서인가. 없거나 준비 안 됨이면 "문서를 먼저 열어 주세요", 보기만이면 그 이유. */
export function pictureGate(tab: { docId: DocId; status: DocStatus } | null | undefined): { docId: DocId } | { notice: string } {
  if (!tab || tab.status.state !== 'ready') return { notice: NO_DOC_TEXT };
  const e = tab.status.editable;
  if (!e.editable) return { notice: e.reason ? NOT_EDITABLE_TEXT[e.reason] : VIEW_ONLY_TEXT };
  return { docId: tab.docId };
}

/** 핵심부가 준 실패 코드의 글(그림 글귀가 없으면 일반 글). */
/** 앱이 이미 올려 준 것(끌어 놓기·고르기 창)을 넣을 거리로. */
export function fromPut(src: Exclude<PictureSource, File[]>): Prepared {
  return { items: src.put, failed: src.failed.map((f) => ({ name: f.name, message: codeText(f.code) })) };
}

function codeText(code: ErrorCode): string {
  return pictureErrorText(code) ?? '그림을 넣지 못했습니다.';
}

/**
 * 그림을 `at`에 넣고 마지막 것을 고른다(목록이 다시 오면 테가 뜬다). 알릴 글을 돌려준다(모두 됐으면 null).
 * Rust가 올린 결과의 실패(`failed`)는 넣은 뒤에 실패로 덧붙인다.
 */
export async function insertAndSelect(
  backend: Backend,
  ed: PictureEditor,
  session: Pick<PictureSession, 'select'> | null,
  docId: DocId,
  at: TextPos,
  src: PictureSource | Prepared,
  upload: Upload = uploader(backend, docId),
): Promise<string | null> {
  let o: InsertOutcome;
  if (Array.isArray(src)) o = await insertFiles(backend, ed, docId, at, src);
  else {
    const ready = 'items' in src ? src : fromPut(src);
    o = await insertPictures(ed, at, ready.items, upload);
    o.failed.push(...ready.failed);
  }
  const last = o.inserted.at(-1);
  if (last && session) session.select(last);
  return outcomeNotice(o);
}

/**
 * 앱 끌어 놓기(`bitgeul://pictures-dropped`). 문서가 없거나 보기만이면 알리기만 하고 묶음을 꺼내지 않는다
 * (묶음은 Rust가 60초 뒤 버린다). 아니면 묶음을 한 번 꺼내 놓은 점에 넣는다.
 */
export async function picturesDropped(
  p: PicturesDropped,
  tab: { docId: DocId; status: DocStatus } | null | undefined,
  backend: Pick<AppBackend, 'picturesFromDrop'>,
  view: Pick<PictureView, 'dropAt'> | null | undefined,
  say: (msg: string) => void,
): Promise<void> {
  const g = pictureGate(tab);
  if ('notice' in g) return say(g.notice);
  if (!view) return say(NO_DOC_TEXT);
  const r = await backend.picturesFromDrop(g.docId, p.dropId);
  await view.dropAt(p.x, p.y, r);
}

/**
 * 입력 막대의 명령(앞 `/`를 뺀 글). `/그림`이면 true(막대를 비울 것): 앱은 Rust 파일 고르기, 브라우저는 숨긴 파일 칸.
 * 글자·문단 모양 명령(`/굵게` 따위)은 그림보다 먼저 가려 `format`에 넘기고 그 답을 돌려준다(없으면 아무 일도 없이 false).
 * 모르는 명령은 알리고 false. 빈 명령은 아무 일도 없다.
 */
export async function barCommand(
  text: string,
  tab: { docId: DocId; status: DocStatus } | null | undefined,
  deps: {
    inApp: boolean;
    backend: Pick<AppBackend, 'pictureDialog'>;
    view: Pick<PictureView, 'insertAtCaret' | 'inZone'> | null | undefined;
    pickFiles: () => void;
    say: (msg: string) => void;
    /** 모양 명령 실행(App이 잇는다). 실행했으면 true(막대를 비울 것). */
    format?: (name: string, arg: string) => Promise<boolean>;
    /** 표 명령 실행(T16이 잇는다). 이어지기 전에는 아직 없는 명령으로 알린다. */
    table?: (name: string, arg: string) => Promise<boolean>;
    /** `/새문서`(App의 newDoc). 문서를 고치는 명령이 아니라 문서 상태와 무관하게 실행한다. */
    newDoc?: (format: NewDocFormat) => Promise<void>;
    /** `/열기`(App의 openDialog). */
    open?: () => Promise<void>;
  },
): Promise<boolean> {
  const c = parseCommand(text);
  if (c.kind === 'format') return deps.format ? deps.format(c.name, c.arg) : false;
  if (c.kind === 'table') {
    if (deps.table) return deps.table(c.name, c.arg);
    deps.say(unknownCommandText(c.name));
    return false;
  }
  if (c.kind === 'newDoc' || c.kind === 'open') {
    if (c.kind === 'newDoc' ? !deps.newDoc : !deps.open) return false;
    if (c.kind === 'newDoc') await deps.newDoc?.(c.format);
    else await deps.open?.();
    return true;
  }
  if (c.kind === 'unknown') {
    if (c.name !== '') deps.say(unknownCommandText(c.name));
    return false;
  }
  const g = pictureGate(tab);
  if ('notice' in g || !deps.view) {
    deps.say('notice' in g ? g.notice : NO_DOC_TEXT);
    return true;
  }
  // 고르게 해 놓고 거절하지 않는다.
  const zone = deps.view.inZone?.();
  if (zone) {
    deps.say(refusedIn(zone, 'picture'));
    return false;
  }
  if (!deps.inApp) {
    deps.pickFiles();
    return true;
  }
  const r = await deps.backend.pictureDialog(g.docId);
  await deps.view.insertAtCaret(r);
  return true;
}

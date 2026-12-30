// 그림 넣는 길을 화면에 잇는 순수한 갈래(앱·문서 보기가 부른다): 문서 확인, 앱 끌어 놓기, 막대 명령, 넣고 고르기.
// 부품을 모른다: 문서 보기는 `PictureView`로, 알림은 `say`로 받는다.
import { docCaps } from '../format/docCaps';
import type { AppBackend } from '../backend';
import { parseCommand } from '../chrome/commands';
import { noObjectsIn } from '../edit/zoneText';
import type { PicturesDropped } from '../native';
import { NOT_EDITABLE_TEXT, type Backend, type CaretZone, type DocId, type DocStatus, type NewDocFormat, type TextPos } from '../protocol';
import { ofPicked, type AppPictures } from './files';
import { insertFiles, insertPictures, outcomeNotice, type InsertOutcome, type PictureEditor, type Prepared, type Upload, uploader } from './insert';
import type { PictureSession } from './pictureSession.svelte';
import { NO_DOC_TEXT, PICTURE_AWAY_TEXT, PICTURE_SKIPPED_TEXT, unknownCommandText } from './pictureText';

/** 넣을 그림: 화면이 가진 파일(웹 끌어 놓기·붙여 넣기·웹 /그림) 또는 앱이 들고 있는 묶음(앱 끌어 놓기·앱 /그림). */
export type PictureSource = File[] | AppPictures;

/** 적어 둔 커서 자리와 그때의 수정 번호, 몇 번째로 읽은 문서인지(다시 읽으면 수정 번호가 처음부터 센다). */
export interface HeldCaret {
  pos: TextPos;
  revision: number;
  load: number;
}

/** 그림을 받을 문서 보기(DocView가 내놓는 것). */
export interface PictureView {
  /** 창 좌표(논리 px)의 점에 넣는다. */
  dropAt(clientX: number, clientY: number, src: PictureSource): Promise<void>;
  /** 커서 자리에 넣는다. `held`가 있으면 그 자리에 넣되, 적어 둔 뒤 문서가 바뀌었으면 넣지 않고 까닭을 알린다. */
  insertAtCaret(src: PictureSource, held?: HeldCaret | null): Promise<void>;
  /** 지금 커서 자리를 적어 둔다. 커서가 없으면 null. */
  holdCaret?(): HeldCaret | null;
  /** 커서가 든 머리말·꼬리말·각주(아직 그림을 넣을 수 없다). 본문이면 null. */
  inZone?(): CaretZone | null;
  /** 지금 이 화면이 사진을 받지 못하는 까닭(모두 보기). 받을 수 있으면 null. */
  refuses?(): string | null;
  /** 내려갔다(다른 탭으로 갔거나 문서를 닫았다): 더 넣을 수 없다. */
  gone?(): boolean;
}

const VIEW_ONLY_TEXT = '이 문서는 보기만 됩니다.';
const NO_PICTURE_TEXT = 'ODT 문서에는 아직 그림을 넣을 수 없습니다.';

/** 그림을 넣을 수 있는 문서인가. 없거나 준비 안 됨이면 "문서를 먼저 열어 주세요", 보기만이면 그 이유. */
export function pictureGate(tab: { docId: DocId; status: DocStatus; format?: string | null } | null | undefined): { docId: DocId } | { notice: string } {
  if (!tab || tab.status.state !== 'ready') return { notice: NO_DOC_TEXT };
  const e = tab.status.editable;
  if (!e.editable) return { notice: e.reason ? NOT_EDITABLE_TEXT[e.reason] : VIEW_ONLY_TEXT };
  if (!docCaps(tab.format).pictures) return { notice: NO_PICTURE_TEXT };
  return { docId: tab.docId };
}

/**
 * 그림을 `at`에 넣고 마지막 것을 고른다(목록이 다시 오면 테가 뜬다). 알릴 글을 돌려준다(모두 됐으면 null).
 * 바꾸지 못한 것(`failed`)은 넣은 뒤에 실패로 덧붙인다.
 */
export async function insertAndSelect(
  backend: Backend,
  ed: PictureEditor,
  session: Pick<PictureSession, 'select'> | null,
  docId: DocId,
  at: TextPos,
  src: File[] | Prepared,
  upload: Upload = uploader(backend, docId),
): Promise<string | null> {
  let o: InsertOutcome;
  if (Array.isArray(src)) o = await insertFiles(backend, ed, docId, at, src);
  else {
    o = await insertPictures(ed, at, src.items, upload);
    o.failed.push(...src.failed);
  }
  const last = o.inserted.at(-1);
  if (last && session) session.select(last);
  return outcomeNotice(o);
}

/**
 * 앱 끌어 놓기(`bitgeul://pictures-dropped`). 문서가 없거나 보기만이면 알리기만 하고 묶음을 꺼내지 않는다
 * (묶음은 Rust가 60초 뒤 버린다). 아니면 놓은 점을 바로 적어 두고 묶음을 한 번 꺼내 넣는다: 사진과 함께 놓은 문서가 새 탭으로
 * 앞에 와도 사진은 놓은 문서에 들어간다. 그때 못 넣는 까닭에는 놓은 문서의 이름을 붙인다(새 문서의 말로 읽히지 않게).
 */
export async function picturesDropped(
  p: PicturesDropped,
  tab: { docId: DocId; name?: string; status: DocStatus } | null | undefined,
  backend: Pick<AppBackend, 'picturesFromDrop' | 'pictureRead' | 'picturesDone'>,
  view: Pick<PictureView, 'dropAt' | 'refuses'> | null | undefined,
  say: (msg: string) => void,
): Promise<void> {
  const g = pictureGate(tab);
  const why = 'notice' in g ? g.notice : view ? view.refuses?.() : NO_DOC_TEXT;
  if (why) return say(p.docs && tab?.name && why !== NO_DOC_TEXT ? `${tab.name}: ${why} ${PICTURE_SKIPPED_TEXT}` : why);
  if (!view) return;
  const taken = backend.picturesFromDrop(p.dropId).then((r) => ofPicked(backend, r));
  const files = taken.then((t) => t.files);
  // 넣지 못할 자리면 목록을 기다리는 이가 없다.
  files.catch(() => {});
  await view.dropAt(p.x, p.y, { files, done: () => void taken.then((t) => t.done(), () => {}) });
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
    backend: Pick<AppBackend, 'pictureDialog' | 'pictureRead' | 'picturesDone'>;
    view: Pick<PictureView, 'insertAtCaret' | 'inZone' | 'gone' | 'holdCaret'> | null | undefined;
    /** 그 문서가 지금 보이면 그 보기. 고르기 창을 띄워 둔 채 다른 탭에 다녀오면 `view`와 다른 것이다. */
    viewOf?: (docId: DocId) => Pick<PictureView, 'insertAtCaret'> | null | undefined;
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
  if (zone && zone !== 'textBox') {
    deps.say(noObjectsIn(zone, 'picture'));
    return false;
  }
  if (!deps.inApp) {
    deps.pickFiles();
    return true;
  }
  const held = deps.view.holdCaret?.();
  const r = await deps.backend.pictureDialog(g.docId);
  if (r.files.length === 0) return true;
  const src = ofPicked(deps.backend, r);
  // 고르는 동안 다른 탭에 다녀왔으면 그 문서의 보기는 새것이고 커서는 문서 처음이다: 고르기 전의 자리에 넣는다.
  const now = deps.view.gone?.() ? deps.viewOf?.(g.docId) : deps.view;
  // 사진을 바꾸는 데 오래 걸릴 수 있다: 기다리지 않고 막대를 돌려준다. 잘못은 넣는 쪽이 알린다.
  if (now) void now.insertAtCaret(src, now === deps.view ? null : held);
  else {
    src.done();
    deps.say(PICTURE_AWAY_TEXT);
  }
  return true;
}

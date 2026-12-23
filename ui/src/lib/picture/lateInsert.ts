// 사진 넣기(붙여 넣기·끌어 놓기·/그림): 편집 줄은 붙들지 않는다. 붙일 때 제 차례에는 넣을 자리만 적어 두고(지킴이),
// 바꾸기·올리기는 줄 밖에서 하며, 다 되면 다시 제 차례를 얻어 넣는다. 그동안 친 글·누르기·저장·끝내기는 바로 나간다.
import type { EditorSession, Follower } from '../edit/editor.svelte';
import type { Backend, DocId, PicRef, TextPos } from '../protocol';
import { prepareFiles, type PictureEditor, type Prepared } from './insert';
import {
  PICTURE_CLOSED_TEXT, PICTURE_CONVERTED_TEXT, PICTURE_CONVERTING_TEXT, PICTURE_MOVED_TEXT, PICTURE_QUIT_TEXT,
} from './pictureText';
import { fromPut, insertAndSelect, type PictureSource } from './pictureRoutes';

export interface InsertHost {
  /** `done`: 잘된 말(숨은 화면은 하지 않는다). */
  say(msg: string, done?: boolean): void;
  /** 이 세션의 화면이 지금도 보이는가. */
  shown(): boolean;
  select(p: PicRef): void;
}

/** 잇달아 붙인 사진은 붙인 차례대로 넣는다. */
const lines = new WeakMap<EditorSession, Promise<void>>();

const START: TextPos = { section: 0, para: 0, offset: 0, cell: [] };

/**
 * `spot`은 붙인 때의 제 차례에 넣을 자리를 정한다(null이면 넣지 않는다. 까닭은 `spot`이 알린다). `here`는 그때의 커서.
 */
export function insertLate(
  host: InsertHost,
  ed: EditorSession,
  backend: Backend,
  docId: DocId,
  src: PictureSource,
  spot: (here: TextPos | null) => Promise<TextPos | null>,
  quit: AbortSignal,
): Promise<void> {
  // 넣는 동안 손을 댔으면 그림을 고르지 않고 커서도 옮기지 않는다.
  let touched = false;
  const touch = () => (touched = true);
  const events = ['keydown', 'beforeinput', 'pointerdown'] as const;
  for (const e of events) window.addEventListener(e, touch, true);

  let kept = null as Follower | null;
  const placed = ed.inTurn(
    async (here) => {
      const at = await spot(here);
      if (at) kept = ed.follow(at);
    },
    () => {},
  );

  let busy: ReturnType<typeof setInterval> | undefined;
  let converted = false;
  const converting = () => {
    converted = true;
    if (busy !== undefined) return;
    host.say(PICTURE_CONVERTING_TEXT, true);
    busy = setInterval(() => host.say(PICTURE_CONVERTING_TEXT, true), 4000);
  };
  const quiet = () => {
    clearInterval(busy);
    busy = undefined;
  };
  // 넣을 자리가 없으면(여백 등) 바꾸지 않는다: 거절의 까닭이 "바꾸는 중"에 덮이지 않게.
  const prepared = placed.then((): Promise<Prepared> | null => {
    if (!kept) return null;
    return Array.isArray(src) ? prepareFiles(backend, docId, src, converting) : Promise.resolve(fromPut(src));
  }).finally(quiet);

  const quitted = new Promise<null>((r) => quit.addEventListener('abort', () => r(null), { once: true }));
  const run = async (): Promise<void> => {
    await placed;
    if (!kept) return void (ed.left && host.say(PICTURE_CLOSED_TEXT));
    const ready = await Promise.race([prepared, ed.whenLeft().then(() => null), quitted]);
    quiet();
    if (quit.aborted) return host.say(PICTURE_QUIT_TEXT);
    if (ed.left) return host.say(PICTURE_CLOSED_TEXT);
    const where: Follower = kept;
    if (!ready) return;
    let moved = false;
    let landed = false;
    const editor: PictureEditor = {
      applyBatch: (cmds) =>
        ed.insertLate(
          () => {
            const at = where.at();
            moved ||= at === null;
            const to = at ?? ed.caret?.pos ?? START;
            return cmds.map((c) => (c.kind === 'InsertPicture' ? { ...c, at: to } : c));
          },
          () => touched || !host.shown(),
        ),
    };
    const pick = {
      select: (p: PicRef) => {
        landed = true;
        if (!touched && host.shown()) host.select(p);
      },
    };
    const failure = await insertAndSelect(backend, editor, pick, docId, START, ready);
    if (ed.left && !landed) return host.say(PICTURE_CLOSED_TEXT);
    // 거절의 까닭은 이미 알렸다: 정말 들어갔을 때만 넣었다고 한다.
    const msg = failure ?? (landed && converted ? PICTURE_CONVERTED_TEXT : null);
    if (landed && moved) host.say(msg ? `${msg} ${PICTURE_MOVED_TEXT}` : PICTURE_MOVED_TEXT);
    else if (msg) host.say(msg, failure === null);
  };

  const done = (lines.get(ed) ?? Promise.resolve())
    .then(run)
    .catch((e: unknown) => host.say(e instanceof Error ? e.message : '그림을 넣지 못했습니다.'))
    .finally(() => {
      quiet();
      kept?.release();
      for (const e of events) window.removeEventListener(e, touch, true);
    });
  lines.set(ed, done);
  return done;
}

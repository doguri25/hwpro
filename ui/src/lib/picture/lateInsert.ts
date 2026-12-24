// 사진 넣기(붙여 넣기·끌어 놓기·/그림): 편집 줄은 붙들지 않는다. 붙일 때 제 차례에는 넣을 자리만 적어 두고(지킴이),
// 바꾸기·올리기는 줄 밖에서 하며, 다 되면 다시 제 차례를 얻어 넣는다. 그동안 친 글·누르기·저장·끝내기는 바로 나간다.
import type { EditorSession, Follower } from '../edit/editor.svelte';
import type { Backend, DocId, PicRef, TextPos } from '../protocol';
import { prepareFiles, uploader, type PictureEditor, type Prepared, type Upload } from './insert';
import {
  PICTURE_CLOSED_TEXT, PICTURE_CONVERTED_TEXT, PICTURE_CONVERTING_TEXT, PICTURE_MOVED_TEXT, PICTURE_QUIT_TEXT, quitPartialText,
} from './pictureText';
import { ofFile } from './files';
import { insertAndSelect, type PictureSource } from './pictureRoutes';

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
  from: PictureSource,
  spot: (here: TextPos | null) => Promise<TextPos | null>,
  quit: AbortSignal,
): Promise<void> {
  // 바꾸기에 넘긴 뒤에는 놓는다: 걸어 둔 것이 늦게 풀려도 파일이 남지 않게.
  let src: PictureSource | null = from;
  // 앱이 들고 있는 묶음은 다 쓰면 놓는다.
  const release = Array.isArray(from) ? undefined : from.done;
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
  // 그만뒀거나 화면이 닫혔다: 더 바꾸지도 올리지도 않고, "바꾸는 중"이라고 다시 말하지도 않는다.
  const stopped = () => quit.aborted || ed.left;
  const converting = () => {
    if (stopped()) return;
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
  const prepared = placed.then(async (): Promise<Prepared | null> => {
    const taken = src!;
    src = null;
    if (!kept) return null;
    return prepareFiles(Array.isArray(taken) ? taken.map(ofFile) : await taken.files, converting, stopped);
  }).finally(quiet);

  // 끝내거나 닫으면 풀린다. 마치면 걸어 둔 것을 떼어야 파일이 기억에 남지 않는다.
  const over = new AbortController();
  let leave = () => {};
  const halted = new Promise<null>((r) => {
    quit.addEventListener('abort', () => r(null), { once: true, signal: over.signal });
    leave = ed.onLeft(() => r(null));
  });
  // 그만두기 때문에 남은 사진을 올리지 않았다.
  let cut = false;
  const upload: Upload = async (item) => {
    const info = stopped() ? null : await Promise.race([uploader(backend, docId)(item), halted]);
    cut ||= !info && quit.aborted;
    return info;
  };
  const run = async (): Promise<void> => {
    await placed;
    if (!kept) return void (ed.left && host.say(PICTURE_CLOSED_TEXT));
    const ready = await Promise.race([prepared, halted]);
    quiet();
    if (quit.aborted) return host.say(PICTURE_QUIT_TEXT);
    if (ed.left) return host.say(PICTURE_CLOSED_TEXT);
    const where: Follower = kept;
    if (!ready) return;
    let moved = false;
    /** 문서에 들어간 장수. */
    let landed = 0;
    const editor: PictureEditor = {
      applyBatch: async (cmds) => {
        const r = await ed.insertLate(
          () => {
            const at = where.at();
            moved ||= at === null;
            const to = at ?? ed.caret?.pos ?? START;
            return cmds.map((c) => (c.kind === 'InsertPicture' ? { ...c, at: to } : c));
          },
          () => touched || !host.shown(),
        );
        if (r) landed++;
        return r;
      },
    };
    const pick = {
      select: (p: PicRef) => {
        if (!touched && host.shown()) host.select(p);
      },
    };
    const failure = await insertAndSelect(backend, editor, pick, docId, START, ready, upload);
    // 이미 들어간 것은 넣지 않았다고 하지 않는다(끝내기가 그만둔 뒤에도 나간 넣기는 들어간다).
    if (cut) return host.say(landed ? quitPartialText(landed) : PICTURE_QUIT_TEXT);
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
      over.abort();
      leave();
      kept?.release();
      release?.();
      for (const e of events) window.removeEventListener(e, touch, true);
    });
  lines.set(ed, done);
  return done;
}

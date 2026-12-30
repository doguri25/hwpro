// 첫 바퀴 기능의 입구 하나(P0). 입력 막대의 기능 명령(`/pdf`·`/인쇄`·`/쪽`·`/설정`·`/모두제거`·`/녹음`·`/녹음목록`·`/요약`·`/음성모델`·`/낱말`·`/검사`·`/메모`·`/공문`·`/업데이트`·`/ai`)과
// 기능 글쇠(Mod+Shift+E·Mod+P·Mod+Alt+R)가 모두 `runFeature`로 온다. App은 이 함수만 부른다.
// 기능 과제는 아래 `switch`의 자기 갈래 하나만 채운다(인자 풀기도 거기서). 카드는 `FeatureLayer.svelte`에 얹고,
// 여는 함수를 `FeatureLayerApi`에 더한다.
import { HANJA_TEXT } from '../hanja/hanjaText';
import { tick } from 'svelte';
import type { KeyAction } from '../keys';
import type { AppBackend, RecInfo, RecItem } from '../backend';
import { BackendError } from '../backend';
import { CONVERT_TEXT, convertTo, FORMAT_NAMES, isOldFormat, readTarget, type ConvertTarget } from '../convert/convertText';
import type { ConvertDeps } from '../convert/convert.svelte';
import { EXPORT_TEXT } from '../export/exportText';
import type { ExportDeps, Printer } from '../export/types';
import { NOT_EDITABLE_TEXT, type BookmarkItem, type DocFormat, type DocId, type DocStatus } from '../protocol';
import type { AnchorAsk, AnchorDone } from '../edit/intentQueue';
import { readBookmark, readLink, tooLong } from '../link/anchors';
import { ANCHOR_TEXT } from '../link/anchorText';
import type { FeatureCommand } from '../chrome/commands';
import { PAGE_BREAK_TEXT } from '../edit/pageBreakText';
import { TOC_TEXT } from '../toc/toc';
import { CAPTION_TEXT } from '../caption/caption';
import { BOX_MAKE_TEXT, SHAPE_TEXT } from '../picture/pictureText';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { PAGE_SETUP_TEXT } from '../edit/pageSetupText';
import { ENDNOTE_TEXT, NOTE_TEXT, ZONE_TEXT } from '../edit/zoneText';
import { FORMAT_TEXT } from '../format/formatText';
import { parseSwitch } from '../format/units';
import { newestFirst } from '../rec/recList';
import { runLook } from '../theme/lookCommand';
import { findSymbols } from '../symbols/symbols';
import { REC_TEXT } from '../rec/recText';
import { SUMMARY_TEXT } from '../rec/summaryText';
import { aiErrorText, AI_TEXT } from '../ai/aiText';
import { READ_MS } from '../ai/aiSession.svelte';
import { CHECK_TEXT } from '../check/checkText';
import { MEMO_TEXT } from '../memo/memoText';
import { BRIEF_TEXT } from '../brief/briefText';
import { SOURCE_TEXT } from '../source/sourceText';
import { docCaps } from '../format/docCaps';
import { FORM_TEXT } from '../form/formText';
import { readMemoAuthor } from '../memo/memoAuthor';
import type { MemoDraftAt } from '../memo/memoSession.svelte';
import { SLOT_TEXT } from '../edit/slotText';
import type DocView from '../view/DocView.svelte';

/** `/녹음`·`/요약`이 쓰는 녹음 세션의 몫(`RecSession`). */
export interface RecControl {
  readonly state: 'idle' | 'starting' | 'recording' | 'stopping' | 'done';
  /** 멈춘 녹음(패널에 떠 있는 것). */
  readonly info?: RecInfo | null;
  /** 멈췄지만 받아 적기가 아직 끝나지 않았다. */
  readonly finishing?: boolean;
  start(docId: DocId): Promise<boolean>;
  stop(): Promise<boolean>;
}

/** `/요약`이 쓰는 요약 세션의 몫(`SummarySession`). */
export interface SummaryControl {
  /** 요약 카드를 연다. 답을 기다리지 않는다. */
  request(recId: string): void;
}

/** `/검사`가 쓰는 표기 검사 세션의 몫(`CheckSession`). */
export interface CheckControl {
  readonly shown: unknown;
  /** 지금 문서를 살펴 카드를 띄운다. 찾은 곳이 없으면 알린다. */
  open(docId: DocId): Promise<boolean>;
}

/** `/공문`이 쓰는 기한 목록 세션의 몫(`BriefSession`). */
export interface BriefControl {
  /** 지금 문서의 기한을 찾아 목록을 띄운다. */
  open(docId: DocId): Promise<boolean>;
  /** 문서 글을 짜서 보내는 내용 카드로 보인다. 아직 보내지 않는다. */
  ask(docId: DocId): Promise<boolean>;
  /** 그 문서의 할 일을 AI로 정리하던 것을 그만둔다. */
  giveUp(docId: DocId): boolean;
}

/** `/채우기`가 쓰는 양식 채우기 세션의 몫(`FormSession`). */
export interface FormControl {
  /** 지금 문서의 빈칸을 찾아 카드를 띄운다. `text`는 자료로 적어 둘 글. */
  show(docId: DocId, text?: string): Promise<boolean>;
}

/** `/메모`가 쓰는 메모 목록 세션의 몫(`MemoSession`). */
export interface MemoControl {
  readonly shown: unknown;
  /** 지금 문서의 메모를 읽어 목록을 띄운다. 메모가 없으면 알린다. */
  open(docId: DocId): Promise<boolean>;
  /** 빈 글 칸의 카드를 연다. */
  compose(docId: DocId, target: MemoDraftAt): void;
  /** 문서를 열 때 센 메모 수. */
  readonly counts: Readonly<Record<DocId, number>>;
  /** `/메모 내용`으로 하나를 달았다. */
  added(docId: DocId): void;
  /** 그 문서에 적던 메모가 있나. */
  hasKept(docId: DocId): boolean;
}

/** `/책갈피`가 쓰는 책갈피 읽기의 몫(`Bookmarks`). */
export interface BookmarkControl {
  /** 그 이름의 책갈피. 없으면 null, 읽지 못하면 undefined. */
  find(docId: DocId, name: string): Promise<BookmarkItem | null | undefined>;
  /** 그 자리를 보이고 커서를 둔다. 갔으면 true. */
  go(docId: DocId, to: BookmarkItem): Promise<boolean>;
}

/** `FeatureLayer.svelte`가 내보내는 함수들. 기능 과제가 자기 카드를 여는 함수를 여기와 그 파일에 함께 더한다. */
export interface FeatureLayerApi {
  openSettings(): void;
  closeSettings(): void;
  isSettingsOpen(): boolean;
  /** B4: PDF 카드(`/pdf`). */
  openPdf(deps: ExportDeps): void;
  /** B4: 인쇄 카드(`/인쇄`). 프린터 목록은 미리 받아 온 것. */
  openPrint(deps: ExportDeps, printers: readonly Printer[]): void;
  /** 다른 형식으로 저장 카드(`/다른형식`). */
  openConvert(deps: ConvertDeps): void;
  /** 지난 녹음(`/녹음목록`). 제안 카드가 떠 있어 자리가 없으면 알리고 false. */
  openRecordings(): boolean;
  /** 오른쪽 위에 카드가 뜰 자리가 있는가. 이 문서의 AI 제안이 쓰고 있으면 알리고 false. */
  hasRoom(): boolean;
  /** 그 카드가 보이게 앞에 떠 있는 것을 거둔다. */
  makeRoom(card: 'memo' | 'form' | 'brief' | 'source' | 'check' | 'summary'): void;
  /** 최근 문서 카드(`/최근`). */
  openRecent(): void;
}

/** `runFeature`가 받는 것. App이 부를 때마다 새로 만든다(지금 탭·보기가 바뀌므로). */
export interface FeatureCtx {
  /** 지금 탭. 문서가 없으면 null. `status.state === 'ready'`인지는 기능이 본다. */
  tab: { docId: DocId; name: string; status: DocStatus; format?: DocFormat | null } | null;
  /** 핵심부 명령(기능 과제가 메서드를 더한다). */
  backend: AppBackend;
  /** 지금 문서 보기(DocView). 쪽 보기가 없으면 undefined. `/쪽`(B4)이 여기서 모두 보기를 부른다. */
  view: ReturnType<typeof DocView> | undefined;
  /** 카드 층. 그리기 전이면 undefined. */
  layer: FeatureLayerApi | undefined;
  /** Tauri 앱 안인가(브라우저 개발 서버면 false — 대화 상자·OS 기능이 없다). */
  inApp: boolean;
  isMac: boolean;
  /** 녹음 세션(E3a). 없으면 `/녹음`은 마치지 못한다. */
  rec?: RecControl;
  /** 녹음 요약 세션(E3). 없으면 `/요약`은 마치지 못한다. */
  summary?: SummaryControl;
  /** 표기 검사 세션(K1). 없으면 `/검사`는 마치지 못한다. */
  check?: CheckControl;
  /** 맞춤법과 문장 검토(`/맞춤법`)를 시작한다. 시작했으면 true이고, 보낼 글은 막대가 빈 뒤에 카드로 뜬다. */
  review?: (arg: string) => boolean;
  /** `/ai 끄기`가 쓰는 말로 고치기 세션의 몫(`AiSession`): 그 문서가 기다리는 부탁을 그만둔다. */
  ai?: { cancel(docId: DocId): boolean };
  /** 다른 형식으로 저장 카드가 쓸 것. 없으면 `/다른형식`은 마치지 못한다. */
  convert?: (docId: DocId, from: DocFormat, to: ConvertTarget) => ConvertDeps;
  /** 메모 목록 세션. 없으면 `/메모`는 마치지 못한다. */
  memo?: MemoControl;
  /** 책갈피 찾기와 그 자리로 가기. 없으면 `/책갈피 이름`은 마치지 못한다. */
  bookmarks?: BookmarkControl;
  /** `/한자`에서 누른 Enter에 목록이 없는 까닭. */
  hanjaWhy?: () => string;
  /** 양식 채우기 세션. 없으면 `/채우기`는 마치지 못한다. */
  form?: FormControl;
  /** 기한 목록 세션. 없으면 `/공문`은 마치지 못한다. */
  brief?: BriefControl;
  /** 마크다운 원문 보기(`/원문`). */
  source?: { open(docId: DocId): Promise<boolean> };
  /** 채울 곳으로 가기(`/채울곳`). 지금 문서를 고칠 수 없으면 null. 갔거나 빈 곳이 없으면 true. */
  slot?: (() => Promise<boolean>) | null;
  /** 새 문서를 만들고 열린 뒤 그 번호를 준다. 못 만들었거나 이미 만드는 중이면 null(까닭은 저장소가 알린다). 없으면 문서 없이 녹음을 시작하지 못한다. */
  newReadyDoc?: () => Promise<DocId | null>;
  /** 가운데 아래 알림 한 줄. */
  say: (msg: string, ms?: number) => void;
  /** 그 문서의 못 한 일을 알린다. 보고 있지 않은 문서면 이름을 붙이고, 바로 뒤에 다른 알림이 와도 읽을 수 있게 남긴다. */
  missed: (docId: DocId, msg: string, ms?: number) => void;
  /** 부른 때의 탭 그대로이고 그 뒤에 글쇠·누름이 없었는가. 늦게 뜨는 카드가 남의 일 위에 뜨지 않게 본다. */
  unmoved: () => boolean;
  /** 초점을 종이로 돌린다. */
  focusDoc: () => void;
  /** 그 문서를 보고 있나(없으면 늘 보고 있다). */
  viewing?: (docId: DocId) => boolean;
}

/** PDF·인쇄 카드가 쓸 것. 준비된 문서가 없으면 알림 한 줄을 내고 null. */
function exportDeps(ctx: FeatureCtx): ExportDeps | null {
  if (!ctx.tab || ctx.tab.status.state !== 'ready') {
    ctx.say(EXPORT_TEXT.noDoc);
    return null;
  }
  const { docId, name } = ctx.tab;
  return { backend: ctx.backend, docId, name, inApp: ctx.inApp, say: ctx.say, missed: (msg, ms) => ctx.missed(docId, msg, ms) };
}

/**
 * 카드 없이 막대에서 바로 하는 일의 끝. 부르기 앞에 만들어 두고 답이 오면 부른다: 그사이 다른 문서로 갔으면 못 한 일만 이름과 함께 말하고,
 * 초점과 막대의 글이 보낸 때 그대로일 때만 종이로 간다(Enter를 한 번 더 눌러도). `ok`를 그대로 돌려준다.
 */
function ending(ctx: FeatureCtx, docId: DocId): (ok: boolean, text: string) => boolean {
  const at = document.activeElement;
  const sent = at instanceof HTMLInputElement ? at.value : '';
  return (ok, text) => {
    if (ctx.viewing && !ctx.viewing(docId)) {
      if (!ok && text) ctx.missed(docId, text, 5000);
      return ok;
    }
    if (text) ctx.say(text, 5000);
    const still = document.activeElement === at && (!(at instanceof HTMLInputElement) || at.value === sent);
    if (ok && still) ctx.focusDoc();
    return ok;
  };
}

/** 링크를 걸고 떼기(`/링크 주소`), 책갈피를 달고 지우고 찾아가기(`/책갈피 이름`). 책갈피로 가기는 보기만 되는 문서에서도 된다. */
async function anchorCommand(ctx: FeatureCtx, kind: 'link' | 'bookmark', arg: string): Promise<boolean> {
  const text = ANCHOR_TEXT[kind];
  const t = ctx.tab;
  const no = (why: string) => (ctx.say(why, 5000), false);
  if (!t || t.status.state !== 'ready') return no(text.noDoc);
  const caps = docCaps(t.format);
  if (!(kind === 'link' ? caps.links : caps.bookmarks)) return no(kind === 'bookmark' && caps.links ? ANCHOR_TEXT.bookmark.noFormat : caps.note);
  const { editable, reason } = t.status.editable;
  const end = ending(ctx, t.docId);
  // 책갈피가 없는 형식에서 문서 안의 갈 곳은 제목이다.
  const why = (d: AnchorDone) => (caps.bookmarks ? undefined : ANCHOR_TEXT.link.titleDone[d]) ?? ANCHOR_TEXT.done[d];
  let ask: AnchorAsk;
  if (kind === 'link') {
    const to = readLink(arg);
    if (to.kind === 'ask') return no(text.ask);
    if (to.kind === 'file') return no(caps.bookmarks ? ANCHOR_TEXT.link.file : ANCHOR_TEXT.link.titleFile);
    if (to.kind === 'bad') return no(why('address'));
    ask = { act: 'link', address: to.kind === 'off' ? null : to.address };
  } else {
    const { bookmark } = ANCHOR_TEXT;
    const to = readBookmark(arg);
    if (to.kind === 'ask') return no(bookmark.ask);
    if (to.kind === 'drop' && to.name === '') return no(bookmark.askDrop);
    if (to.kind === 'name') {
      const known = await ctx.bookmarks?.find(t.docId, to.name);
      if (known === undefined) return end(false, bookmark.failed);
      if (known) return end(await ctx.bookmarks!.go(t.docId, known), known.at ? '' : bookmark.nowhere);
      if (tooLong(to.name)) return end(false, bookmark.long);
    }
    ask = { act: to.kind === 'drop' ? 'unmark' : 'mark', name: to.name };
  }
  if (!editable) return no(reason ? NOT_EDITABLE_TEXT[reason] : ANCHOR_TEXT.viewOnly);
  const done = (await ctx.view?.anchor(ask)) ?? 'failed';
  return end(['linked', 'moved', 'unlinked', 'marked', 'unmarked'].includes(done), why(done));
}

/** 기능 글쇠를 기능 명령으로. 기능 글쇠가 아니면 null. */
export function keyFeature(a: KeyAction): FeatureCommand | null {
  if (a === 'pdf') return { kind: 'pdf', arg: '' };
  if (a === 'print') return { kind: 'print', arg: '' };
  if (a === 'record') return { kind: 'record', arg: '' };
  return null;
}

/** `/ai 끈 기록 비우기`를 묻고 한 번 더 기다리는 때. */
let clearAsked = -Infinity;

/** 끈 문서가 모두 풀리는 일이라 한 번 더 묻는다. 묻자마자 온 Enter는 글을 읽지 않은 것이라 다시 묻는다. */
async function clearAiOff(ctx: FeatureCtx): Promise<boolean> {
  const waited = performance.now() - clearAsked;
  if (waited < READ_MS || waited > 15_000) {
    if (waited > 15_000) clearAsked = performance.now();
    ctx.say(AI_TEXT.offClearAsk, 15_000);
    return false;
  }
  clearAsked = -Infinity;
  try {
    await ctx.backend.aiOffClear();
  } catch (e) {
    if (!(e instanceof BackendError) || e.code !== 'WRITE_FAILED') throw e;
    ctx.say(AI_TEXT.offClearFailed, 6000);
    return false;
  }
  ctx.say(AI_TEXT.offCleared, 8000);
  return true;
}

/**
 * 기능 명령 하나를 실행한다. 명령을 마쳐 막대를 비워도 되면 true, 아니면(할 수 없음·인자 오류) false.
 */
export async function runFeature(cmd: FeatureCommand, ctx: FeatureCtx): Promise<boolean> {
  switch (cmd.kind) {
    case 'recent':
      ctx.layer?.openRecent();
      return ctx.layer !== undefined;
    case 'settings':
      ctx.layer?.openSettings();
      return ctx.layer !== undefined;
    case 'wipe': {
      // A3: 설정 섬을 열고 "모두 제거" 구역에 초점을 둔다. 바로 지우지 않는다(구역에서 Enter 두 번).
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="wipe-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      section?.focus({ preventScroll: true });
      return true;
    }
    case 'pdf': {
      const deps = exportDeps(ctx);
      if (!deps || !ctx.layer) return false;
      ctx.layer.openPdf(deps);
      return true;
    }
    case 'convert': {
      const t = ctx.tab;
      if (!t || t.status.state !== 'ready') return ctx.say(CONVERT_TEXT.noDoc), false;
      const { editable, reason } = t.status.editable;
      const targets = convertTo(t.format);
      const say = (msg: string) => (ctx.say(msg, 5000), false);
      const from = t.format;
      if (!from || targets.length === 0) return say(CONVERT_TEXT.noDoc);
      const asked = cmd.arg === '' ? targets[0] : readTarget(cmd.arg);
      if (asked === from) return say(CONVERT_TEXT.already(FORMAT_NAMES[from]));
      const to = targets.find((f) => f === asked);
      if (!to) return say(CONVERT_TEXT.noWay(FORMAT_NAMES[from], targets.map((f) => FORMAT_NAMES[f]).join(', ')));
      if (!editable && !isOldFormat(from)) return say(reason ? NOT_EDITABLE_TEXT[reason] : '이 문서는 보기만 됩니다.');
      if (!ctx.layer || !ctx.convert) return false;
      ctx.layer.openConvert(ctx.convert(t.docId, from, to));
      return true;
    }
    case 'print': {
      const deps = exportDeps(ctx);
      if (!deps || !ctx.layer) return false;
      let printers: Printer[];
      try {
        printers = (await ctx.backend.printList()).printers;
      } catch (e) {
        if (!(e instanceof BackendError) || e.code !== 'NO_PRINTER') throw e;
        // 프린터가 없으면 카드 대신 알림, 그리고 PDF 카드. 없다는 말은 카드를 열지 않을 때에도 한다.
        ctx.say(EXPORT_TEXT.noPrinter, 5000);
        if (!ctx.unmoved()) return false;
        ctx.layer.openPdf(deps);
        return true;
      }
      if (!ctx.unmoved()) {
        ctx.missed(deps.docId, EXPORT_TEXT.printSkipped, 5000);
        return false;
      }
      ctx.layer.openPrint(deps, printers);
      return true;
    }
    case 'symbol': {
      // 고르기는 막대 목록이 한다(App). 여기 오는 것은 목록이 없을 때의 Enter: 맞는 기호가 없거나 고칠 수 없는 문서.
      const t = ctx.tab;
      if (!t || t.status.state !== 'ready') return false;
      const { editable, reason } = t.status.editable;
      if (!editable) ctx.say(reason ? NOT_EDITABLE_TEXT[reason] : '이 문서는 보기만 됩니다.', 5000);
      else if (findSymbols(cmd.arg).length === 0) ctx.say(`'${cmd.arg}'에 맞는 기호가 없습니다.`);
      else ctx.say('목록에서 ↑↓로 골라 Enter를 눌러 주세요.');
      return false;
    }
    case 'hanja': {
      // 기호와 같다: 고르기는 막대 목록이 하고, 여기 오는 것은 목록이 없을 때의 Enter다. 까닭은 App이 알린다.
      const t = ctx.tab;
      if (!t || t.status.state !== 'ready') return false;
      const { editable, reason } = t.status.editable;
      ctx.say(editable ? (ctx.hanjaWhy?.() ?? HANJA_TEXT.choose) : reason ? NOT_EDITABLE_TEXT[reason] : '이 문서는 보기만 됩니다.', 5000);
      return false;
    }
    case 'theme':
    case 'effects':
      return runLook(cmd.kind, cmd.arg, ctx.say);
    case 'pages': {
      // B4: 인자 없으면 모두 보기, `/쪽 12`면 그 쪽으로(문서 차례로 센다).
      if (!ctx.view) return false;
      if (cmd.arg === '') {
        await ctx.view.showAll();
        return true;
      }
      const n = /^([0-9]+)\s*쪽?$/.exec(cmd.arg)?.[1];
      if (n === undefined) {
        ctx.say('/쪽 12처럼 쪽 번호를 적어 주세요.');
        return false;
      }
      const total = await ctx.view.goToPage(Number(n));
      if (total !== null) {
        ctx.say(`${total}쪽까지 있습니다.`);
        return false;
      }
      ctx.focusDoc();
      return true;
    }
    case 'pageSetup': // N4: 용지 판을 연다. 쪽 번호와 같이 초점은 판이 가져가고, 아래와 같은 문서에서만 된다.
    case 'pageNumber': // N2: 지금 쪽 아래에 쪽 번호 판을 연다(초점은 판이 가져간다). 아래와 같은 문서에서만 된다.
    case 'header': // N5: 지금 보는 쪽의 머리말·꼬리말에 들어간다(못 들어간 까닭은 보기가 알린다). 아래와 같은 문서에서만 된다.
    case 'footer':
    case 'oddEven': // N5: 머리말·꼬리말 띠의 단추와 같은 일. 들어가 있지 않으면 보기가 까닭을 알린다.
    case 'firstHidden':
    case 'totalPages':
    case 'dropHeader':
    case 'dropFooter':
    case 'footnote': // N6: 커서 자리에 각주를 넣고 그 안에 선다. 지우기는 들어가 있는 각주만. 할 수 없는 까닭은 보기가 알린다.
    case 'dropNote':
    case 'endnote': // 미주도 각주와 같다.
    case 'dropEndnote':
    case 'textBox': // 커서 자리에 글상자를 넣고 그 안에 선다. 이미 글상자 안이면 그 상자를 고른다. 인자가 있으면 그 글상자의 선이나 배경을 바꾼다.
    case 'pictureCrop': // 고른 그림을 자르고 돌리고 뒤집는다. 할 수 없는 까닭은 보기가 알린다.
    case 'pictureTurn':
    case 'pictureFlip':
    case 'caption': // 고른 그림이나 커서가 든 표의 캡션.
    case 'toc': // 커서 자리에 차례를 넣거나 있는 차례를 새로 고친다.
    case 'pageBreak': {
      // N1: 커서 자리에서 쪽을 나눈다. 글쇠(Ctrl/Cmd+Enter)와 같은 길이고, 나누지 못한 까닭은 보기가 알린다.
      const text = cmd.kind === 'pageSetup' ? PAGE_SETUP_TEXT : cmd.kind === 'pageNumber' ? PAGE_NUMBER_TEXT : cmd.kind === 'pageBreak' ? PAGE_BREAK_TEXT : cmd.kind === 'textBox' ? BOX_MAKE_TEXT : cmd.kind === 'caption' ? CAPTION_TEXT : cmd.kind === 'toc' ? TOC_TEXT : cmd.kind === 'pictureCrop' || cmd.kind === 'pictureTurn' || cmd.kind === 'pictureFlip' ? SHAPE_TEXT : cmd.kind === 'footnote' || cmd.kind === 'dropNote' ? NOTE_TEXT : cmd.kind === 'endnote' || cmd.kind === 'dropEndnote' ? ENDNOTE_TEXT : ZONE_TEXT;
      const t = ctx.tab;
      if (!t || t.status.state !== 'ready') {
        ctx.say(text.noDoc);
        return false;
      }
      const caps = docCaps(t.format);
      const { editable, reason } = t.status.editable;
      // 차례는 모양이 안 되는 형식(마크다운)에도 있다.
      const can = cmd.kind === 'toc' ? caps.toc : caps.format;
      if (!can || !editable) {
        ctx.say(!can ? caps.note : reason ? NOT_EDITABLE_TEXT[reason] : text.viewOnly, 5000);
        return false;
      }
      const v = ctx.view;
      if (cmd.kind === 'pageNumber') return (await v?.pageNumber()) ?? false;
      if (cmd.kind === 'pageSetup') return (await v?.pageSetup()) ?? false;
      const on = cmd.kind === 'oddEven' || cmd.kind === 'firstHidden' ? parseSwitch(cmd.arg) : undefined;
      if (on === null) {
        ctx.say(FORMAT_TEXT.switchUnreadable, 5000);
        return false;
      }
      const act = {
        textBox: () => v?.textBox(cmd.arg),
        pictureCrop: () => v?.pictureShape('crop', cmd.arg),
        pictureTurn: () => v?.pictureShape('turn', cmd.arg),
        pictureFlip: () => v?.pictureShape('flip', cmd.arg),
        caption: () => v?.caption(cmd.arg),
        toc: () => v?.toc(cmd.arg),
        pageBreak: () => v?.pageBreak(),
        header: () => v?.enterMargin('header'),
        footer: () => v?.enterMargin('footer'),
        oddEven: () => v?.zoneTool('oddEven', undefined, on),
        firstHidden: () => v?.zoneTool('firstHidden', undefined, on),
        totalPages: () => v?.zoneTool('pages'),
        dropHeader: () => v?.zoneTool('drop', 'header'),
        dropFooter: () => v?.zoneTool('drop', 'footer'),
        footnote: () => v?.footnote('make'),
        dropNote: () => v?.footnote('drop'),
        endnote: () => v?.endnote('make'),
        dropEndnote: () => v?.endnote('drop'),
      }[cmd.kind];
      if (!(await act())) return false;
      ctx.focusDoc();
      return true;
    }
    case 'voiceModel': {
      // E2: 설정 섬을 열고 "음성 모델" 구역에 초점을 둔다(구역에서 Enter로 받는다).
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="model-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      section?.focus({ preventScroll: true });
      return true;
    }
    case 'words': {
      // R3b: 설정 섬을 열고 "녹음 낱말" 칸에 초점을 둔다. 칸은 목록을 읽은 뒤에 풀리므로 그때까지 잠깐 기다린다.
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="words-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      const field = section?.querySelector('textarea');
      for (let i = 0; field?.disabled && i < 40; i++) await new Promise((r) => setTimeout(r, 25));
      field?.focus({ preventScroll: true });
      return true;
    }
    case 'update': {
      // 설정 섬을 열고 "업데이트" 구역에 초점을 둔다(확인은 구역의 `지금 확인`).
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="update-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      section?.focus({ preventScroll: true });
      return true;
    }
    case 'check': {
      // K1: 규칙으로 살핀다(키·인터넷 없이). 찾은 곳이 있으면 카드가 초점을 받고, 없으면 종이로 돌아간다.
      if (!ctx.check) return false;
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(CHECK_TEXT.noDoc);
        return false;
      }
      if (!hasRoom(ctx)) return false;
      const done = await ctx.check.open(ctx.tab.docId);
      if (done && ctx.check.shown) ctx.layer?.makeRoom('check');
      else if (done) ctx.focusDoc();
      return done;
    }
    case 'review': {
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(AI_TEXT.reviewNoDoc);
        return false;
      }
      const { editable = false, reason = null } = ctx.tab.status.editable ?? {};
      if (!editable) {
        ctx.say(reason ? NOT_EDITABLE_TEXT[reason] : SLOT_TEXT.viewOnly, 5000);
        return false;
      }
      return ctx.review?.(cmd.arg) ?? false;
    }
    case 'memo': {
      if (!ctx.memo) return false;
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(MEMO_TEXT.noDoc);
        return false;
      }
      const { editable = false, reason = null } = ctx.tab.status.editable ?? {};
      const docId = ctx.tab.docId;
      // `/메모 내용`: 카드 없이 바로 단다. 오른쪽 위 자리를 쓰지 않으므로 제안 카드가 떠 있어도 된다.
      if (cmd.arg !== '') {
        if (!docCaps(ctx.tab.format).addMemo) {
          ctx.say(MEMO_TEXT.added.format, 5000);
          return false;
        }
        if (!editable) {
          ctx.say(reason ? NOT_EDITABLE_TEXT[reason] : '이 문서는 보기만 됩니다.', 5000);
          return false;
        }
        const end = ending(ctx, docId);
        const done = (await ctx.view?.memo(cmd.arg, readMemoAuthor(), 'word')) ?? 'failed';
        if (done === 'added') ctx.memo.added(docId);
        return end(done === 'added', done === 'failed' ? '' : MEMO_TEXT.added[done]);
      }
      // 목록은 읽기만 하므로 보기만 되는 문서에서도 된다. 카드가 뜨면 초점을 받는다.
      if (!hasRoom(ctx)) return false;
      const target = editable ? ((await ctx.view?.memoTarget()) ?? null) : null;
      if (target && !('why' in target)) {
        ctx.memo.compose(ctx.tab.docId, target);
        ctx.layer?.makeRoom('memo');
        return true;
      }
      // 고른 글에 달 수 없다. 이미 달렸거나 달지 못하는 형식이거나 볼 메모가 있으면 목록이고, 아니면 까닭을 말한다.
      if (target && target.why !== 'taken' && target.why !== 'format' && !ctx.memo.counts[ctx.tab.docId]) {
        ctx.say(MEMO_TEXT.added[target.why], 5000);
        return false;
      }
      const done = await ctx.memo.open(docId);
      if (done && ctx.memo.shown) ctx.layer?.makeRoom('memo');
      else if (done && target && 'why' in target) {
        // 보일 목록도 없다: '메모가 없습니다' 대신 달 수 없는 까닭을 말한다.
        ctx.say([MEMO_TEXT.added[target.why], ctx.memo.hasKept(docId) ? MEMO_TEXT.kept : ''].filter(Boolean).join(' '), 6000);
        return false;
      } else if (done) ctx.focusDoc();
      return done;
    }
    case 'link':
    case 'bookmark':
      return anchorCommand(ctx, cmd.kind, cmd.arg);
    case 'brief':
      return openBrief(ctx);
    case 'source': {
      if (!ctx.source) return false;
      if (!ctx.tab || ctx.tab.status.state !== 'ready' || !docCaps(ctx.tab.format).source) {
        ctx.say(ctx.tab?.status.state === 'ready' ? SOURCE_TEXT.notMd : SOURCE_TEXT.noDoc, 4000);
        return false;
      }
      if (!hasRoom(ctx)) return false;
      const done = await ctx.source.open(ctx.tab.docId);
      if (done) ctx.layer?.makeRoom('source');
      return done;
    }
    case 'form': {
      if (!ctx.form) return false;
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(FORM_TEXT.noDoc);
        return false;
      }
      const { editable, reason } = ctx.tab.status.editable;
      if (!editable) {
        ctx.say(reason ? NOT_EDITABLE_TEXT[reason] : FORM_TEXT.viewOnly, 5000);
        return false;
      }
      if (!hasRoom(ctx)) return false;
      const done = await ctx.form.show(ctx.tab.docId, cmd.arg);
      if (done) ctx.layer?.makeRoom('form');
      return done;
    }
    case 'slot': {
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(SLOT_TEXT.noDoc);
        return false;
      }
      const { editable = false, reason = null } = ctx.tab.status.editable ?? {};
      if (!editable) {
        ctx.say(reason ? NOT_EDITABLE_TEXT[reason] : SLOT_TEXT.viewOnly, 5000);
        return false;
      }
      const done = (await ctx.slot?.()) ?? false;
      if (done) ctx.focusDoc();
      return done;
    }
    case 'record': {
      // E3a: 녹음 중이면 멈추고, 아니면 지금 탭 문서로 시작한다. 문서가 하나도 없으면 새 문서를 만들어 바로 시작한다.
      const rec = ctx.rec;
      if (!rec) return false;
      if (rec.state === 'recording') return rec.stop();
      if (rec.state === 'starting' || rec.state === 'stopping') return false;
      if (!ctx.tab && ctx.newReadyDoc) {
        const id = await ctx.newReadyDoc();
        return id !== null && rec.start(id);
      }
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(ctx.tab?.status.state === 'opening' ? REC_TEXT.opening : REC_TEXT.noDoc);
        return false;
      }
      return rec.start(ctx.tab.docId);
    }
    case 'ai': {
      // 문서마다 AI 끄기. 적어 두는 것은 핵심부이고, 막는 것도 핵심부다. 화면은 끈 문서를 따로 들고 있지 않는다.
      if (/^끈\s*기록\s*(비우기|지우기)$/.test(cmd.arg.trim())) return clearAiOff(ctx);
      const t = ctx.tab;
      if (!t || t.status.state !== 'ready') {
        ctx.say(AI_TEXT.offNoDoc);
        return false;
      }
      const on = parseSwitch(cmd.arg);
      if (on === null) {
        ctx.say(AI_TEXT.offUsage, 5000);
        return false;
      }
      if (on === undefined) {
        const { why } = await ctx.backend.aiDoc(t.docId);
        ctx.say(why ? aiErrorText(why, why) : AI_TEXT.isOn, why ? 8000 : 5000);
        return true;
      }
      try {
        await ctx.backend.aiDoc(t.docId, !on);
      } catch (e) {
        if (!(e instanceof BackendError) || e.code !== 'WRITE_FAILED') throw e;
        ctx.say(AI_TEXT.offFailed(!on), 6000);
        return false;
      }
      if (!on) {
        ctx.ai?.cancel(t.docId);
        ctx.brief?.giveUp(t.docId);
      }
      ctx.say(on ? AI_TEXT.onDone : AI_TEXT.offDone, on ? 5000 : 8000);
      return true;
    }
    case 'recordings':
      // 지난 녹음: 문서가 없어도, 녹음 중에도 볼 수 있다.
      return ctx.layer?.openRecordings() ?? false;
    case 'summary': {
      // E3: 패널에 멈춘 녹음이 있으면 그것, 없으면 이 문서에서 가장 나중에 녹음한(받아 적은 글이 있는) 것. 카드만 열고 기다리지 않는다.
      const { rec, summary } = ctx;
      if (!summary) return false;
      if (rec && rec.state !== 'idle' && rec.state !== 'done') {
        ctx.say(SUMMARY_TEXT.stopFirst, 5000);
        return false;
      }
      if (rec?.state === 'done' && rec.finishing) {
        ctx.say(SUMMARY_TEXT.finishing, 5000);
        return false;
      }
      let target: Pick<RecItem, 'recId' | 'hasTranscript'> | null = rec?.state === 'done' ? (rec.info ?? null) : null;
      if (!target) {
        if (!ctx.tab || ctx.tab.status.state !== 'ready') {
          ctx.say(REC_TEXT.noDoc);
          return false;
        }
        const list = newestFirst(await ctx.backend.recList(ctx.tab.docId));
        // 녹음이 없으면 이 문서를 요약한다: 공문 카드를 띄우고 곧바로 보낼 글을 보인다. 보내는 것은 거기서 Enter를 누른 뒤다.
        if (list.length === 0) {
          const { docId } = ctx.tab;
          if (!(await openBrief(ctx))) return false;
          if (ctx.unmoved()) void ctx.brief?.ask(docId);
          return true;
        }
        // 방금 녹음을 아직 받아 적고 있으면(마무리 중에 패널을 닫았다) 앞 녹음을 대신 요약하지 않는다.
        const last = list[0];
        if (!last.hasTranscript) {
          const st = await ctx.backend.recStatus();
          if (st.transcribing && st.recId === last.recId) {
            ctx.say(SUMMARY_TEXT.finishing, 5000);
            return false;
          }
        }
        target = list.find((r) => r.hasTranscript) ?? null;
      }
      if (!target?.hasTranscript) {
        ctx.say(SUMMARY_TEXT.noTranscript, 6000);
        return false;
      }
      if (!hasRoom(ctx)) return false;
      ctx.layer?.makeRoom('summary');
      summary.request(target.recId);
      return true;
    }
  }
}

/** `/공문`. 규칙으로만 찾고 읽기만 한다(키·인터넷 없이, `/ai 끄기`인 문서와 보기만 되는 문서에서도). 카드가 초점을 받는다. */
async function openBrief(ctx: FeatureCtx): Promise<boolean> {
  if (!ctx.brief) return false;
  if (!ctx.tab || ctx.tab.status.state !== 'ready') {
    ctx.say(BRIEF_TEXT.noDoc);
    return false;
  }
  if (!hasRoom(ctx)) return false;
  const done = await ctx.brief.open(ctx.tab.docId);
  if (done) ctx.layer?.makeRoom('brief');
  return done;
}

/** 새 카드가 뜰 자리가 있는가(없으면 층이 알렸다). 일을 시작하기 전에 묻는다: 보이지 않는 카드를 열거나 요청을 보내지 않게. */
const hasRoom = (ctx: FeatureCtx): boolean => ctx.layer?.hasRoom() ?? true;

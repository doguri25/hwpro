<script lang="ts">
  // 실제 화면: 열린 문서 없음(처음 화면) · 여는 중 · 열기 실패 · 쪽 보기, 그리고 문서 알약(탭)과 입력 막대.
  // 주소 뒤 ?theme=aurora|holo  ?effects=full|calm|plain  ?open=<파일>(브라우저 전용: 개발 서버의 픽스처 폴더 안 파일, 여러 개 가능)
  import { onMount, tick, untrack } from 'svelte';
  import { isTauri } from '@tauri-apps/api/core';
  import { appInfo, backend, type AiAt, type AppInfo } from './lib/backend';
  import { DocsStore } from './lib/docs/docs.svelte';
  import { CloseGuard } from './lib/docs/closeGuard.svelte';
  import { PageWatch } from './lib/docs/pageWatch';
  import { firstPage } from './lib/chrome/firstPage';
  import { hanjaRows, loadHanja, pickWord, rememberForm, type HanjaPick } from './lib/hanja/hanja';
  import { HANJA_BAR, HANJA_TEXT } from './lib/hanja/hanjaText';
  import { bookmarkRows, isAnchorBar, linkRows } from './lib/link/anchors';
  import { ANCHOR_TEXT, BOOKMARK_BAR, DROP_BOOKMARK_BAR, LINK_BAR } from './lib/link/anchorText';
  import { Bookmarks } from './lib/link/bookmarks.svelte';
  import { findSymbols, rememberSymbol, SYMBOL_GRID_TEXT, symbolItems, symbolOfId } from './lib/symbols/symbols';
  import { menuAction } from './lib/appMenu';
  import { keyAction, keysFor, type KeyAction } from './lib/keys';
  import { keepsNativeMenu } from './lib/nativeMenu';
  import { COPY_TEXT } from './lib/chrome/copyText';
  import { CONVERT_TEXT, convertTo, isOldFormat, type ConvertTarget } from './lib/convert/convertText';
  import type { ConvertDeps } from './lib/convert/convert.svelte';
  import { cancelExit, confirmExit, onAppMenu, onDragHover, onExitBlocked, onExitSettle, onExitWaiting, onPicturesDropped, openLink, restartApp, type ExitBlocked } from './lib/native';
  import { barCommand, picturesDropped } from './lib/picture/pictureRoutes';
  import { FEATURE_NAMES, docCommandItems, reloadCommandItem, changesCommandItem, copyItem, convertItem, recentItem, painterItems, briefItem, sourceItem, formItem, memoItem, anchorItems, reviewItems, slotItem, historyCommandItems, isFeatureCommand, newMarkdownItem, newOdtItem, pageBreakItem, textBoxItem, boxLookItems, captionItem, tocItem, pictureShapeItems, dropEndnoteItem, dropNoteItem, endnoteItem, marginItems, noteItem, pageNumberItem, pageSetupItem, parseCommand, tableCommandItems, recCommandItems, pagesItem, symbolItem, hanjaItem, aiItems, lookCommandItems, updateCommandItem, zoneToolItems, type FeatureCommand } from './lib/chrome/commands';
  import { refusedIn } from './lib/edit/zoneText';
  import FeatureLayer from './lib/features/FeatureLayer.svelte';
  import { AiPreview, type PreviewAsk } from './lib/ai/aiPreview.svelte';
  import { AiSession, type AiEditor } from './lib/ai/aiSession.svelte';
  import SendCard from './lib/ai/SendCard.svelte';
  import { AI_TEXT } from './lib/ai/aiText';
  import { callsCard } from './lib/ai/cardFocus';
  import { RecSession } from './lib/rec/recSession.svelte';
  import { dataChanged, wipedVersion } from './lib/settings/dataChanged.svelte';
  import { defaultsSession } from './lib/defaults/defaultsSession.svelte';
  import { DEFAULTS_TEXT } from './lib/defaults/defaultsText';
  import { fmtClock, REC_TEXT } from './lib/rec/recText';
  import { insertLines, type ParaLine } from './lib/rec/insertLines';
  import { CheckSession } from './lib/check/checkSession.svelte';
  import { LinkSession } from './lib/link/linkSession.svelte';
  import { MemoSession } from './lib/memo/memoSession.svelte';
  import { BriefAi } from './lib/brief/briefAi.svelte';
  import { BriefSession } from './lib/brief/briefSession.svelte';
  import { SourceSession } from './lib/source/sourceSession.svelte';
  import { FormAi, FormSession } from './lib/form/formSession.svelte';
  import { cardMarks } from './lib/features/cardMarks';
  import { readMemoAuthor } from './lib/memo/memoAuthor';
  import { SlotSession } from './lib/slot/slotSession.svelte';
  import { SummarySession } from './lib/rec/summarySession.svelte';
  import { RecPlayer } from './lib/rec/player.svelte';
  import { Recordings } from './lib/rec/recordings.svelte';
  import { Recent } from './lib/recent/recent.svelte';
  import { OUTSIDE_TEXT } from './lib/docs/outsideText';
  import { RECENT_TEXT } from './lib/recent/recentText';
  import { Voice } from './lib/rec/voice.svelte';
  import { voiceModel } from './lib/settings/modelState.svelte';
  import { SUMMARY_TEXT } from './lib/rec/summaryText';
  import { keyFeature, runFeature, type FeatureCtx } from './lib/features/barCommands';
  import { pickTableItem, type TableGroup } from './lib/table/tableCmds';
  import { TABLE_TEXT } from './lib/table/tableText';
  import Stage from './lib/stage/Stage.svelte';
  import { stageGlyphs } from './lib/stage/glyphs';
  import { shownPage } from './lib/stage/pageTotal';
  import DocView, { type ViewState } from './lib/view/DocView.svelte';
  import { noteFieldCopy } from './lib/edit/copies';
  import { DocViews, STUCK_TEXT } from './lib/view/docViews.svelte';
  import DocPills from './lib/chrome/DocPills.svelte';
  import UpdatePill from './lib/chrome/UpdatePill.svelte';
  import DefaultAskPill from './lib/defaults/DefaultAskPill.svelte';
  import { updateSession } from './lib/update/updateSession.svelte';
  import InputBar from './lib/chrome/InputBar.svelte';
  import Welcome from './lib/chrome/Welcome.svelte';
  import OpeningCard from './lib/chrome/OpeningCard.svelte';
  import OpenError from './lib/chrome/OpenError.svelte';
  import ExitCard from './lib/chrome/ExitCard.svelte';
  import ActionNote from './lib/chrome/ActionNote.svelte';
  import HistoryFanView from './lib/history/HistoryFanView.svelte';
  import { FormatPainter, PAINTER_TEXT, type PainterAct } from './lib/format/painter';
  import FontNote from './lib/fonts/FontNote.svelte';
  import { FontSubs } from './lib/fonts/substitutes.svelte';
  import ChangesList from './lib/history/ChangesList.svelte';
  import { ChangesSession, type ChangesDoc } from './lib/history/changes.svelte';
  import { HISTORY_TEXT } from './lib/history/historyText';
  import type { FanNotice } from './lib/history/historyFan.svelte';
  import { pillStatus as openPillStatus } from './lib/chrome/openText';
  import { attentionNotice, cardLines, CLOSE_TEXT, closeLines, needsAttention, pillStatus as savePillStatus, type SavedChanges } from './lib/chrome/saveText';
  import { NEW_DOC_TEXT } from './lib/chrome/newDocText';
  import { Notes, type Hint, type NoteKind } from './lib/chrome/notes.svelte';
  import { ODT_TEXT, editRejectText, isOdtName, openErrorText } from './lib/odt/odtText';
  import { NOT_EDITABLE_TEXT, type DocFormat, type DocStatus, type NewDocFormat, type OutsideReport, type SelRect, type TextPos } from './lib/protocol';
  import type { Glyph } from './lib/stage/Stage.svelte';
  import { BackendError } from './lib/backend';
  import type { FindSession } from './lib/find/findSession.svelte';
  import { FindSessions, replaceAll, replaceNotice, startFindValue } from './lib/find/findSessions.svelte';
  import { detectMode, stripPrefix, type CommandScope } from './lib/chrome/inputMode';
  import type { CommandItem } from './lib/chrome/commandList';
  import { formatKey, type FormatAction } from './lib/format/shortcuts';
  import { docCaps } from './lib/format/docCaps';
  import { mdRejectText } from './lib/markdown/mdText';
  import { TASK_NAME, blockCmd, blockItems, canBlock, checkCmds } from './lib/markdown/blockKinds';
  import { canLook, onlyMarks } from './lib/markdown/inlineMarks';
  import { FormatSession } from './lib/format/formatSession.svelte';
  import { CANDIDATES, actionCmd, actionName, buildCmd, commandItems, isEmptySel, pickItem, type BuildResult, type FormatBuilder, type FormatSel } from './lib/format/formatCmds';
  import { FORMAT_TEXT } from './lib/format/formatText';
  import { noLetters, toCells } from './lib/format/cellFormat';
  import { charPropsSay, withPending } from './lib/format/pending';
  import type { EditorSession } from './lib/edit/editor.svelte';
  import type { CharProps, DocCatalog, EditResult, FormatState } from './lib/protocol';

  // 저장소의 알림(새 문서 만들기 실패, 되살린 이름 없는 문서 수, 지난 모습 남기기 실패)은 화면 알림 줄로 보인다.
  // 기록 부채의 돌아간 알림은 `되돌리기` 단추가 달린 알림으로(onFanNotice).
  // 문서의 일이면 보고 있어도 이름을 붙인다: 저장하며 닫으면 다음 탭 위에 뜨고, 뜬 뒤에 탭을 옮길 수도 있다.
  const onNotice = (text: string, ms = 5000, docId?: string, tail?: boolean) => {
    const t = store.tabs.find((x) => x.docId === docId);
    say(t ? `${t.name}: ${text}` : text, ms, tail);
  };
  const store = new DocsStore(backend, { onNotice, onFanNotice: (docId, n) => fanNotice(docId, n), onLeaving: (docId) => guard.leaving(docId, store.tabs.length > 1 ? restSpot : undefined), onReopened: (docId) => onReopened(docId) });
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform);
  /** 저장된 뒤 이만큼 조용하면 글 바뀐 곳을 센다(ms). */
  const COUNT_QUIET_MS = 500;
  const guard = new CloseGuard(isMac);
  /** 기다린 뒤 닫힌 문서의 초점을 두는 빈 자리(CloseGuard). */
  let restSpot = $state<HTMLElement>();
  /** 알림 자리 하나(누가 언제 뜨는지는 Notes가 정한다). */
  const notes = new Notes({ active: () => store.activeId, open: (docId) => store.tabs.some((t) => t.docId === docId), busy: () => !!store.active?.reloading || !!store.active?.asking });
  const pageWatch = new PageWatch((text, docId) => hint(docId, 'pages', text, 5000), undefined, undefined, (docId) => notes.forget(docId, 'pages'));
  const changesSession = new ChangesSession(backend);
  const fontSubs = new FontSubs();
  const painter = new FormatPainter(isMac);

  /** `/캡션`이 막대에 채워 보인 지금 글. */
  let captionShown = '';
  let started = $state(false);
  let dragging = $state(false);
  const notice = $derived(notes.text);
  const actionNote = $derived(notes.action);
  /** 자리가 비었을 때 지금 탭이 하고 있는 일. */
  const working = $derived(actionNote ? '' : store.active?.reloading ? OUTSIDE_TEXT.loading : store.active?.asking === 'slow' ? OUTSIDE_TEXT.asking : '');
  let info = $state<AppInfo | null>(null);
  let connError = $state(false);
  let innerWidth = $state(1440);
  /** 문서 보기들: 지금 탭의 것과, 탭을 떠난 뒤 하던 일을 숨은 채 마치는 것. */
  const views = new DocViews<ReturnType<typeof DocView>>(store, (docId) => say(ofDoc(docId, STUCK_TEXT), 8000));
  const docView = $derived(views.active);
  const viewBackend = views.watched(backend);
  let bar = $state<ReturnType<typeof InputBar>>();
  let pillsView = $state<ReturnType<typeof DocPills>>();
  let fanView = $state<ReturnType<typeof HistoryFanView>>();
  let featureLayer = $state<ReturnType<typeof FeatureLayer>>();
  let actionNoteView = $state<ReturnType<typeof ActionNote>>();
  /** 펼친 부채의 시각 글 기준 시각(펼칠 때 잰다). */
  let fanNow = $state(Date.now());
  /** 입력 막대에 초점이 있다(글자 도구는 그동안 숨는다). */
  let barFocused = $state(false);
  /** 막대 위에 뜬 명령 목록의 높이. */
  let barList = $state(0);
  /** 브라우저 길의 `/그림`이 여는 숨긴 파일 칸(앱은 Rust 파일 고르기를 쓴다). */
  let pictureInput = $state<HTMLInputElement>();
  /** 입력 막대가 보이는 화면인가(준비된 문서의 쪽 보기). 알림이 막대를 가리지 않게 자리를 올린다. */
  const barShown = $derived(!!store.active && store.active.status.state === 'ready' && !!store.active.pages);
  /**
   * 닫으려다 물을 것이 생긴 문서들(닫기 확인 카드는 그 문서를 볼 때 보인다)과 "시간이 넘었는가". `late`면 하던 일이 끝나는 대로
   * 닫기를 마친다(그 문서를 아직 쓰고 있으면 `used`로 다시 묻는다). `moved`면 물으려고 그 문서로 옮겨 왔다.
   * 이름 없는 새 문서(M3f)면 `untitled`(`failed`: 되살리다 열지 못함. 이름 정하기 없이 버리기·취소만).
   */
  type CloseAsk = { timedOut: boolean; late: boolean; used: boolean; moved: boolean; untitled?: { failed: boolean } };
  let closeAsks = $state.raw<Readonly<Record<string, CloseAsk>>>({});
  /** 새 문서를 만들고 아직 종이에 초점을 주지 않은 탭(준비되어 쪽 보기가 뜨면 한 번 초점을 준다). */
  let focusNewId = $state<string | null>(null);
  /** 끝내기 확인 카드(Rust가 끝내기를 묻고 알린 문서들). */
  let exitAsk = $state<ExitBlocked | null>(null);
  /** 문서마다 화면에 보이는 쪽 번호(무대 큰 글자용). */
  let pageNumbers = $state<Record<string, number>>({});

  /**
   * 종이가 창의 56%를 덮어 오른쪽 아래 큰 쪽 글자 앞부분이 가려지므로, 종이 옆 빈 자리에 들어오게 줄이고
   * 남는 끝은 화면 밖으로 흘린다(왼쪽 이름 글자도 같은 식으로 흘려 놓았다).
   */
  function fitPageGlyph(g: Glyph): Glyph {
    if (g.vertical || g.right === undefined) return g;
    const BLEED = 20;
    const cover = Math.max(innerWidth / 1440, 1); // 무대 판(1440 폭)이 화면을 덮게 키운 배율. 높이 쪽은 여기서 따지지 않는다.
    const free = (innerWidth * 0.22) / cover + BLEED;
    const size = Math.max(96, Math.min(g.size, Math.floor(free / (0.6 * [...g.text].length))));
    return { ...g, size, right: -BLEED };
  }

  const tab = $derived(store.active);
  /** 지금 탭의 기록 부채(M3g). 펼쳐진 동안 편집면은 입력을 막고, 창 글쇠보다 먼저 부채가 글쇠를 받는다. */
  const fan = $derived(tab ? store.fan(tab.docId) : null);

  // ---- 찾기·바꾸기: 탭마다 세션 하나(막대 글은 tab.view.bar). 탭이 닫히면 내리고, 다시 열면 새로 만든다. ----
  const finds = new FindSessions(backend, (id) => (id === store.activeId ? (docView?.editSession()?.caret?.pos ?? null) : null), undefined, (id, pos) => {
    const editor = () => views.live[id]?.editSession() ?? null;
    const ed = editor();
    const f = ed?.follow(pos);
    // 탭을 떠나면 그 편집 세션은 내려가고, 돌아온 뒤의 고침은 새 세션만 안다.
    return f ? { at: () => (editor() === ed ? f.at() : null), release: f.release } : null;
  });
  let activeFind = $state.raw<{ docId: string; session: FindSession } | null>(null);
  const find = $derived(activeFind && activeFind.docId === tab?.docId ? activeFind.session : null);
  $effect(() => finds.sync(store.tabs.map((t) => t.docId)));
  $effect(() => {
    const t = tab;
    if (!t || t.status.state !== 'ready' || !t.pages) return void (activeFind = null);
    const session = finds.session(t.docId, t.pages);
    const raw = t.view.bar;
    untrack(() => {
      session.setInput(raw);
      if (activeFind?.session !== session) activeFind = { docId: t.docId, session };
    });
  });
  // 결과가 오면: 탭마다 한 번 상태를 다시 묻고(첫 찾기에서 보기만으로 바뀌었을 수 있다), 새 찾을 말의 첫 결과면 지금 곳을 보인다.
  $effect(() => {
    const a = activeFind;
    if (!a || a.docId !== tab?.docId) return;
    void a.session.query;
    if (a.session.result) void store.findSeen(a.docId);
    if (untrack(() => finds.shouldReveal(a.session))) void docView?.revealMatch(a.session.current);
  });
  // ---- 글자·문단 모양(M3d): 탭마다 지금 값 세션 하나(문서를 다시 열면 새로). 탭이 닫히면 내린다. ----
  const formats = new Map<string, { session: FormatSession; pages: unknown }>();
  let fmt = $state.raw<FormatSession | null>(null);
  $effect(() => {
    const t = tab;
    if (!t || t.status.state !== 'ready' || !t.pages || !canLook(docCaps(t.format), '굵게')) return void (fmt = null);
    const pages = t.pages;
    untrack(() => {
      let had = formats.get(t.docId);
      if (!had || had.pages !== pages) {
        had?.session.dispose();
        had = { session: new FormatSession(backend, t.docId), pages };
        formats.set(t.docId, had);
      }
      fmt = had.session;
    });
  });
  $effect(() => {
    const alive = new Set(store.tabs.map((t) => t.docId));
    untrack(() => {
      for (const [id, v] of formats) {
        if (alive.has(id)) continue;
        v.session.dispose();
        formats.delete(id);
      }
    });
  });
  // 없는 글꼴을 찾으면 문서 글꼴 표를 물어 거기 든 이름만 알린다(못 읽으면 알리지 않는다).
  $effect(() => {
    const t = tab;
    if (!t || t.status.state !== 'ready' || t.format === 'md' || fontSubs.count(t.docId) === 0) return;
    const { docId } = t;
    void backend.docCatalog(docId).then((c) => fontSubs.docFonts(docId, c.docFonts), () => {});
  });
  /** 지금 탭의 편집 세션(편집할 수 없는 문서면 null). */
  const editorNow = (): EditorSession | null => docView?.editSession() ?? null;
  // 고른 것(칸, 글, 없으면 커서)이나 수정 번호가 바뀌면 지금 값을 다시 묻는다(150ms 미루기·낡은 답 버리기는 세션이 한다).
  $effect(() => {
    const f = fmt;
    if (!f) return;
    const ed = editorNow();
    void ed?.selection;
    void ed?.caret;
    // 아직 만들지 않은 머리말·꼬리말에는 물을 글이 없다(커서는 본문의 것이다).
    const sel = ed?.zone?.exists === false ? null : (docView?.pickedCells() ?? ed?.formatRange() ?? null);
    const rev = ed?.revision ?? 0;
    untrack(() => f.refresh(sel, rev));
  });
  // 명령 목록이 떠 있거나 글을 골랐으면(글자 도구) 문서 목록을 그 수정 번호로 한 번 묻는다.
  $effect(() => {
    const f = fmt;
    const ed = editorNow();
    if (!f || !ed) return;
    const want = detectMode(tab?.view.bar ?? '') === 'command' || ed.hasSelection;
    const rev = ed.revision;
    if (want) untrack(() => void f.ensureCatalog(rev));
  });
  /** 명령 목록의 범위: Alt+T면 문단 명령만. 막대가 명령 방식을 벗어나거나 탭이 바뀌면 처음으로. */
  let barScope = $state<CommandScope>('all');
  let scopeDoc: string | null = null;
  $effect(() => {
    const raw = tab?.view.bar ?? '';
    const id = tab?.docId ?? null;
    if (detectMode(raw) !== 'command' || id !== scopeDoc) {
      barScope = 'all';
      tableList = null;
    }
    scopeDoc = id;
  });
  /** Alt+Insert·Alt+Delete로 연 표 넣기·지우기 목록. 막대가 명령 방식을 벗어나거나 탭이 바뀌면 처음으로. */
  let tableList = $state<TableGroup | null>(null);
  /** 막대 명령 목록의 줄: 모양 명령(지금 값) + `/그림`. 글꼴을 바꿀 수 없는 문서면 글꼴 줄을, 보기만 문서면 모든 줄을 끈다. */
  const barItems = $derived.by<CommandItem[]>(() => {
    const t = tab;
    const raw = t?.view.bar ?? '';
    if (!t || detectMode(raw) !== 'command') return [];
    const canEdit = t.status.state === 'ready' && t.status.editable.editable;
    // `/기호`·`/특수문자`는 목록이 통째로 기호표다.
    const asked = parseCommand(raw);
    if (asked.kind === 'symbol') return symbolItems(asked.arg, { disabled: !canEdit });
    // `/한자`는 목록이 통째로 바꿀 한자다.
    if (asked.kind === 'hanja') return canEdit && hanja?.docId === t.docId && hanja.pick ? hanjaRows(hanja.pick, asked.arg).map((r) => r.item) : [];
    // `/링크 `와 `/책갈피 ` 뒤는 목록이 통째로 그 명령의 것이다.
    if ((asked.kind === 'link' || asked.kind === 'bookmark') && isAnchorBar(raw)) {
      const caps = docCaps(t.format);
      if (t.status.state !== 'ready' || !(asked.kind === 'link' ? caps.links : caps.bookmarks)) return [];
      const marks = bookmarks.of(t.docId);
      return asked.kind === 'bookmark' ? bookmarkRows(asked.arg, marks, canEdit) : canEdit ? linkRows(asked.arg, marks, fmt?.state?.link, !caps.bookmarks) : [];
    }
    // 머리말·꼬리말·각주·미주 안에서는 아직 안 되는 줄을 끈다(쳐서 내면 까닭을 말한다).
    const editable = canEdit && !editorNow()?.zoneKind;
    // 글상자에는 표와 그림도 넣는다.
    const holdsObjects = editable || (canEdit && editorNow()?.zoneKind === 'textBox');
    const noFont = fmt?.catalog?.fontAddable === false;
    // 커서만 있을 때 쌓인 다음 글 모양(T15)은 지금 값에 얹어 보인다(`/굵게 · 켬`). 고른 칸에는 쓰지 않는 모양이다.
    const ed = editorNow();
    const state = ed && !ed.hasSelection && !docView?.pickedCells() ? withPending(fmt?.state ?? null, ed.pending) : (fmt?.state ?? null);
    const about = (id: string, name: string) => id === `cmd:${name}` || id.startsWith(`arg:${name}:`);
    // 미주는 글만 고친다: 모양을 바꾸는 줄은 하나도 듣지 않는다.
    const textOnly = ed?.zoneKind === 'endnote';
    const noShape = !canEdit || textOnly || ed?.zone?.exists === false;
    // 마크다운에는 굵게·기울임·취소선만, ODT에는 글자 모양과 목록만 적을 수 있다. 다른 모양 줄은 끈다(쳐서 내면 까닭을 말한다).
    const caps = docCaps(t.format);
    const rows = commandItems(state, fmt?.catalog ?? null, raw, { mac: isMac, fonts: fontSubs.has }).map((it) =>
      !canLook(caps, it.id.split(':')[1]) ? { ...it, value: undefined, disabled: true } :
      noShape || (noFont && about(it.id, '글꼴')) || (ed?.zoneKind && about(it.id, '스타일')) ? { ...it, disabled: true } : it,
    );
    const tableRows = (g?: TableGroup) => (docCaps(t.format).tables ? tableCommandItems(g, docCaps(t.format)) : []).map((it) => (holdsObjects ? it : { ...it, disabled: true }));
    if (tableList) return tableRows(tableList);
    // 마크다운의 문단 종류(제목·목록)와 ODT의 목록은 한컴의 같은 이름(글머리표·번호) 줄을 대신해 맨 앞에 선다.
    if (caps.lists && !CANDIDATES.test(raw)) rows.splice(0, rows.length, ...blockItems({ disabled: !canEdit, listsOnly: !caps.blocks }), ...rows.filter((it) => !canBlock(caps, it.name)));
    // 새문서·열기는 문서를 고치는 명령이 아니라 잠긴·보기 전용 문서에서도 켜져 있다.
    // 기록(`/기록`)도 문서를 고치지 않으므로 늘 켜져 있다(지난 모습이 없으면 펼쳐 빈 상태를 보인다).
    if (!CANDIDATES.test(raw)) rows.push({ id: 'picture', name: '그림', disabled: holdsObjects ? undefined : true }, ...(docCaps(t.format).format ? [textBoxItem({ disabled: !canEdit || (!!ed?.zoneKind && ed.zoneKind !== 'textBox') }), ...(canEdit && ed?.zoneKind === 'textBox' ? boxLookItems() : []), ...(canEdit && docView?.pickedPicture() ? pictureShapeItems() : []), captionItem({ disabled: !canEdit }), tocItem({ disabled: !editable || !!ed?.zone }), pageBreakItem({ mac: isMac, disabled: !editable }), ...(ed?.zone ? [] : [pageNumberItem({ disabled: !editable })]), pageSetupItem({ disabled: !editable }), ...marginItems({ disabled: !canEdit }), noteItem({ disabled: !editable || !!fmt?.state?.noNote }), endnoteItem({ disabled: !editable || !!fmt?.state?.noEndnote })] : docCaps(t.format).toc ? [tocItem({ disabled: !editable })] : []), ...(docCaps(t.format).links ? anchorItems({ disabled: !canEdit || textOnly, titles: !docCaps(t.format).bookmarks }) : []), ...tableRows(), ...docCommandItems({ mac: isMac }), newMarkdownItem(), newOdtItem(), recentItem(), copyItem({ mac: isMac, disabled: !(t.status.state === 'ready' && t.status.editable.editable) }), ...convertRows(t), ...historyCommandItems(), ...(reloadable[t.docId] ? [reloadCommandItem()] : []), changesCommandItem(), ...reviewItems({ rest: ai.reviewRest[t.docId]?.count, disabled: !canEdit }), ...(docCaps(t.format).source ? [sourceItem()] : []), briefItem(), formItem({ disabled: !canEdit }), ...(canEdit && docCaps(t.format).addMemo ? [memoItem({ add: true })] : memo.counts[t.docId] ? [memoItem()] : []), ...(slots.left[t.docId] ? [slotItem(slots.left[t.docId])] : []), ...(docCaps(t.format).format ? painterItems({ mac: isMac, disabled: !canEdit, textOnly }) : []), ...recCommandItems({ mac: isMac }), pagesItem(), symbolItem({ disabled: !canEdit }), hanjaItem({ disabled: !canEdit }), ...aiItems(), ...lookCommandItems(), updateCommandItem());
    // 머리말·꼬리말에 있으면 거기서 되는 일이 먼저다.
    if (canEdit && ed?.zone && !CANDIDATES.test(raw)) rows.unshift(...zoneToolItems(ed.zone));
    if (canEdit && ed?.zoneKind === 'footnote' && !CANDIDATES.test(raw)) rows.unshift(dropNoteItem({ disabled: ed.noteShut !== null }));
    if (canEdit && textOnly && !CANDIDATES.test(raw)) rows.unshift(dropEndnoteItem({ disabled: ed.noteShut !== null }));
    return rows;
  });

  // 각주나 미주 안에서 명령 목록을 펴면 `/각주지우기`나 `/미주지우기`를 끌지 묻는다.
  $effect(() => {
    const ed = editorNow();
    if ((ed?.zoneKind === 'footnote' || ed?.zoneKind === 'endnote') && detectMode(tab?.view.bar ?? '') === 'command') untrack(() => void ed!.askNoteShut());
  });

  // 막대에 `/링크 `나 `/책갈피 `를 적는 동안 문서의 책갈피를 읽어 둔다.
  $effect(() => {
    const t = tab;
    const on = !!t && t.status.state === 'ready' && isAnchorBar(t.view.bar) && docCaps(t.format).links;
    const revision = on ? store.revisionOf(t.docId) : 0;
    untrack(() => (on ? void bookmarks.look(t.docId, revision) : bookmarks.close()));
  });

  // ---- 한자 바꾸기 ----
  /**
   * 막대가 `/한자`인 동안: 바꿀 낱말과 한자들. `why`는 바꿀 것이 없는 까닭, `rects`는 그 낱말의 종이 위 자리. 낱말은 칠해만 두고 고르지 않는다:
   * 고르면 그만두고 이어 친 글이 낱말을 지운다.
   */
  interface HanjaAsk { docId: string; pick: HanjaPick | null; why: string; at: { start: TextPos; end: TextPos; revision: number } | null; rects: SelRect[] }
  let hanja = $state.raw<HanjaAsk | null>(null);
  /** 찾는 중에 눌린 Enter. 찾고 나서 고를 것이 없으면 까닭을 말한다. */
  let hanjaEntered = false;
  /** 낱말을 찾은 커서 자리. 다른 자리에서 막대로 돌아오면 다시 찾는다. */
  let hanjaSpot = '';
  const caretKey = () => JSON.stringify(editorNow()?.caret?.pos ?? null);
  $effect(() => {
    const [t, focused] = [tab, barFocused];
    const on = !!t && detectMode(t.view.bar) === 'command' && parseCommand(t.view.bar).kind === 'hanja' && t.status.state === 'ready' && t.status.editable.editable;
    untrack(() => {
      if (!on) hanja = null;
      else if (hanja?.docId !== t.docId || (focused && hanjaSpot !== caretKey())) void findHanja(t.docId);
    });
  });
  async function findHanja(docId: string): Promise<void> {
    const asked = (hanja = { docId, pick: null, why: HANJA_TEXT.finding, at: null, rects: [] });
    hanjaEntered = false;
    hanjaSpot = caretKey();
    const done = (next: HanjaAsk) => {
      hanja = next;
      if (hanjaEntered && hanjaWhy() !== HANJA_TEXT.choose) say(hanjaWhy(), 5000);
    };
    try {
      const [spot, table] = await Promise.all([docView?.hanjaSpot() ?? HANJA_TEXT.noWord, loadHanja()]);
      if (hanja !== asked) return;
      hanjaSpot = caretKey();
      if (typeof spot === 'string') return done({ ...asked, why: spot });
      const pick = pickWord(table, spot.text, spot.caret);
      if (!pick) return done({ ...asked, why: HANJA_TEXT.none(spot.text.length > 12 ? `${spot.text.slice(0, 12)}…` : spot.text) });
      const from = spot.start.offset;
      const at = { start: { ...spot.start, offset: from + pick.from }, end: { ...spot.start, offset: from + pick.to }, revision: spot.revision };
      const found: HanjaAsk = { docId, pick, why: '', at, rects: [] };
      done(found);
      await tick();
      if (hanja !== found) return;
      if (tab?.docId === docId && bar) bar.openList(tab.view.bar);
      // 글을 골라 두었으면 그 표시가 이미 있다.
      if (spot.caret === null) return;
      const page = editorNow()?.caretRect?.page;
      const r = await backend.docFindRects(docId, [{ start: at.start, end: at.end }], page === undefined ? undefined : [page, page]).catch(() => null);
      if (hanja === found && r?.revision === at.revision) hanja = { ...found, rects: r.rects[0] ?? [] };
    } catch {
      if (hanja === asked) done({ ...asked, why: HANJA_TEXT.failed });
    }
  }
  /** F9와 한자 글쇠. 막대에 `/한자`가 남아 있어도 지금 커서의 낱말을 새로 찾는다. */
  function askHanja(t: NonNullable<typeof tab>): void {
    if (t.docId === store.activeId) void findHanja(t.docId);
    void openTableBar(t, HANJA_BAR, null);
  }
  /** `/한자`에서 누른 Enter에 목록이 없는 까닭. */
  function hanjaWhy(): string {
    const arg = parseCommand(tab?.view.bar ?? '');
    if (!hanja?.pick) {
      hanjaEntered = hanja?.why === HANJA_TEXT.finding;
      return hanja?.why ?? HANJA_TEXT.noWord;
    }
    return arg.kind === 'hanja' && hanjaRows(hanja.pick, arg.arg).length === 0 ? HANJA_TEXT.noMatch(arg.arg) : HANJA_TEXT.choose;
  }
  const hanjaMark = $derived({ shown: hanja?.at ?? null, docId: hanja?.docId ?? null, rects: hanja?.rects ?? [] });
  async function putHanja(t: NonNullable<typeof tab>, id: string): Promise<void> {
    const [h, ed, asked] = [hanja, editorNow(), parseCommand(t.view.bar)];
    if (!h?.pick || !h.at || !ed || asked.kind !== 'hanja') return;
    const row = hanjaRows(h.pick, asked.arg).find((r) => r.item.id === id);
    if (!row) return;
    if (ed.revision !== h.at.revision) {
      say(HANJA_TEXT.changed, 5000);
      return leaveBar(t);
    }
    if (row.form) rememberForm(row.form);
    leaveBar(t);
    await ed.applyBatch([{ kind: 'ReplaceRange', start: h.at.start, end: h.at.end, text: row.text, expect: h.pick.word }]);
  }

  const glyphs = $derived.by<Glyph[]>(() => {
    if (!tab) return [{ text: '빛글', size: 430, left: -32, top: 575, vertical: true, lineHeight: 270 }];
    if (tab.status.state === 'ready') {
      const total = tab.livePageCount ?? tab.pages?.length ?? tab.status.pageCount;
      return stageGlyphs(tab.name, shownPage(pageNumbers[tab.docId] ?? tab.view.page + 1, total), total).map(fitPageGlyph);
    }
    // 여는 중·실패: 쪽 글자는 아직 뜻이 없으니 이름만.
    return stageGlyphs(tab.name, 1, 1).filter((g) => g.vertical);
  });
  // 저장 알약의 "글 바뀐 곳": 지금 보는 문서가 저장되고 0.5초 조용하면 한 번 묻는다. 답의 수정 번호가 그 사이에
  // 달라졌으면 버린다. 열쇠(문서·수정 번호·원본 보관)가 같을 때만 보이므로 다시 치면 바로 사라진다.
  const countKey = $derived.by(() => {
    const t = tab;
    if (!t || t.newDoc || t.status.state !== 'ready' || !t.status.editable.editable || t.status.save.state !== 'saved') return null;
    // 밖에서 바뀐 것을 아는 동안에는 견준 말을 하지 않는다(지금 파일의 것이 아니다).
    if (reloadable[t.docId]) return null;
    return `${t.docId}\n${Math.max(t.status.revision, store.revisionOf(t.docId))}\n${t.status.originalKept}`;
  });
  let counted = $state.raw<(SavedChanges & { key: string }) | null>(null);
  $effect(() => {
    const key = countKey;
    if (key === null) {
      // 되돌리기로 다시 여는 것처럼 수정 번호가 처음으로 돌아가도 옛 답을 보이지 않는다.
      counted = null;
      return;
    }
    const [docId] = key.split('\n');
    const timer = setTimeout(() => {
      backend.historyCount(docId).then(
        (r) => {
          // 늦게 온 답은 지금 보는 문서·수정 번호의 것일 때만 쓴다(앞 탭의 답이 지금 수를 지우지 않게).
          const at = countKey;
          const [atDoc, atRevision] = at?.split('\n') ?? [];
          if (at !== null && r.docId === atDoc && r.revision === Number(atRevision)) counted = { key: at, same: r.same, count: r.count };
        },
        // 세지 못하면 `저장됨` 그대로 둔다.
        () => {},
      );
    }, COUNT_QUIET_MS);
    return () => clearTimeout(timer);
  });

  // 지금 문서의 알약에만 저장 상태가 보인다. 다른 알약은 이름만(여는 중·열지 못함·주의가 필요한 상태만 글이 붙는다).
  const pills = $derived(
    store.tabs.map((t) => {
      const current = t.docId === store.activeId;
      const saveText = savePillStatus(t.status, t.newDoc, current && counted?.key === countKey ? counted : null);
      const status = store.isClosing(t.docId)
        ? '저장하는 중…'
        : !current && closeAsks[t.docId]
        ? CLOSE_TEXT.pill
        : t.status.state !== 'ready'
          ? openPillStatus(t.status)
          : current || needsAttention(t.status)
            ? saveText
            : undefined;
      const lines = cardLines(t.status, t.newDoc);
      return {
        id: t.docId,
        name: t.name,
        status,
        // 미리 보기의 쪽 수는 지금 값(고치면 달라진다).
        detail: openPillStatus(t.status.state === 'ready' ? { ...t.status, pageCount: t.livePageCount ?? t.status.pageCount } : t.status),
        save:
          current && t.status.state === 'ready'
            ? { ...lines, canSaveAs: lines.canSaveAs && (isTauri() || !!t.newDoc?.untitled), canCopy: isTauri() && t.status.editable.editable && !t.newDoc?.untitled, attention: needsAttention(t.status) }
            : undefined,
      };
    }),
  );

  // 닫기 확인 카드의 글(지금 보는 문서의 지금 상태로). 탭이 사라지면 물음도 거둔다.
  const closeCard = $derived.by(() => {
    const t = tab;
    const ask = t && closeAsks[t.docId];
    // 끝내기를 묻는 동안에는 가리기만 한다: 끝내기를 거두면 닫기는 그대로 이어진다.
    if (!ask || exitAsk) return null;
    const quiet = guard.used(t.docId);
    if (ask.used) {
      return { id: t.docId, title: CLOSE_TEXT.stayTitle, detail: CLOSE_TEXT.stayBody, canSaveAs: true, saveLabel: CLOSE_TEXT.stayClose, discardLabel: null, quiet };
    }
    if (ask.untitled) {
      // 이름 없는 문서: 이름 정하기(브라우저에서도 보이고, 누르면 앱에서만 된다고 알린다)·버리기·취소.
      const u = closeLines(t.status, { untitled: true, failed: ask.untitled.failed, late: ask.late });
      return {
        id: t.docId,
        title: u.title,
        detail: u.detail,
        canSaveAs: u.saveLabel !== null,
        saveLabel: u.saveLabel ?? undefined,
        discardLabel: u.discardLabel,
        quiet,
      };
    }
    const l = closeLines(t.status, ask.timedOut, ask.late && quiet ? 'stay' : ask.late);
    return { id: t.docId, title: l.title, detail: l.detail, canSaveAs: l.canSaveAs && isTauri(), quiet };
  });
  $effect(() => {
    for (const id of Object.keys(closeAsks)) if (!store.tabs.some((t) => t.docId === id)) setCloseAsk(id, null);
  });

  /**
   * 저장·닫기·되돌리기 전에 그 문서의 화면 쪽 고침을 모두 핵심부에 보내는 함수(보이는 문서든 숨어서 하던 일을 마치는 문서든).
   */
  function settleFor(docId: string, force = true): () => Promise<void> {
    return () => views.settle(docId, force);
  }

  /** 알리는 글. 지금 보는 문서의 일이 아니면 어느 문서의 일인지 앞에 적는다. */
  function ofDoc(docId: string, msg: string): string {
    const t = docId === store.activeId ? undefined : store.tabs.find((x) => x.docId === docId);
    return t ? `${t.name}: ${msg}` : msg;
  }

  /** 명령의 끝을 낸 문서의 일로 알린다. 그 문서를 보고 있지 않으면 한 일(`did`)은 말하지 않고, 못 한 일(`missed`)만 이름과 함께. */
  function tell(docId: string, did: string | undefined, missed = '', ms = missed && !did ? 5000 : 4000) {
    const msg = [docId === store.activeId ? did : '', missed].filter((x) => !!x).join('. ').replace('.. ', '. ');
    if (msg) say(ofDoc(docId, msg), ms);
  }

  function setCloseAsk(docId: string, ask: CloseAsk | null) {
    const { [docId]: _, ...rest } = closeAsks;
    closeAsks = ask ? { ...rest, [docId]: ask } : rest;
    if (!ask) guard.forget(docId);
  }

  /** 글쇠를 누르거나 화면을 누른 횟수: 닫기를 누른 뒤 다른 일을 하고 있는지 본다. */
  let inputs = 0;
  let lastInputAt = performance.now();
  /** 입력 하나. 닫으려는 문서를 보고 있으면 그 문서를 아직 쓰는 것인지 본다. */
  function oninputseen(e: Event) {
    inputs++;
    notes.front(true); // 입력이 들어왔으면 창은 앞에 있다(focus가 빠져도 알림이 멈춰 있지 않게).
    lastInputAt = performance.now();
    const id = store.activeId;
    if (id === null || !(store.isClosing(id) || closeAsks[id])) return;
    guard.note(e, id, closeAsks[id]?.moved ? null : () => docView?.focus());
  }

  /** 물을 것이 생겨 닫지 않은 까닭(그 문서를 보고 있지 않을 때의 알림, 소리로 읽는 글). */
  function closeSay(docId: string, ask: CloseAsk): string {
    if (ask.untitled) return CLOSE_TEXT.untitled;
    if (ask.used) return CLOSE_TEXT.stay;
    return ask.late ? (guard.used(docId) ? CLOSE_TEXT.lateStay : CLOSE_TEXT.late) : CLOSE_TEXT.unsaved;
  }

  /**
   * 잃지 않는 닫기: 알약 ×, Mod+W가 모두 여기로 온다. 물어야 하면 그 탭으로 옮기고 닫기 확인 카드를 연다. 그 사이 다른 문서에서
   * 일하고 있으면 탭을 빼앗지 않고 알리기만 하고, 그 문서로 갈 때 묻는다. `wanted`는 늦어서 미룬 닫기를 마칠 때(closeWhenDone)만
   * 주고, 아직 닫으려 하는지 답한다. 누른 뒤에도 그 문서를 쓰고 있으면 저장만 하고 닫지 않은 채 묻는다(CloseGuard).
   */
  async function requestClose(docId: string, wanted?: () => boolean) {
    const at = { inputs, tab: store.activeId };
    if (!wanted) guard.pressed(docId);
    try {
      const used = () => guard.used(docId);
      // 이어 치고 있으면 조합하는 글자를 끊지 않는다.
      const r = await store.requestClose(docId, () => views.settle(docId, true, !used()), { owes: () => views.holds(docId), wanted, used });
      if (r.kind === 'closed') setCloseAsk(docId, null);
      if (r.kind !== 'ask') return;
      const moved = store.activeId !== docId && !wanted && !exitAsk && inputs === at.inputs && store.activeId === at.tab;
      const ask: CloseAsk = { timedOut: r.timedOut, late: !!r.late, used: 'used' in r, moved, untitled: 'untitled' in r ? { failed: r.failed } : undefined };
      setCloseAsk(docId, ask);
      if (ask.late) void closeWhenDone(docId, ask);
      if (moved) store.activate(docId);
      // 초점을 가져오지 않는 카드는 소리로 읽히지 않는다.
      else if (store.activeId === docId) used() && announce(closeSay(docId, ask));
      else if (!wanted || !ask.late) say(ofDoc(docId, closeSay(docId, ask)), 6000);
    } catch (e) {
      onerr(e, docId);
    }
  }

  /** 여는 중인 탭을 그만둔다. */
  function closeOpening(docId: string) {
    guard.pressed(docId);
    void store.close(docId);
  }

  /** 늦어서 닫지 못한 문서: 하던 일이 끝나면, 그만두지 않았을 때 닫기를 마친다(아직 쓰고 있으면 저장하고 다시 묻는다). */
  async function closeWhenDone(docId: string, ask: CloseAsk) {
    const wanted = () => closeAsks[docId] === ask;
    try {
      // 저장만 늦은 때 쉬지 않고 되묻지 않게 한 박자 쉰다.
      await Promise.all([views.settle(docId, false, false), new Promise((r) => setTimeout(r, 1000))]);
    } catch {
      return;
    }
    if (wanted()) await requestClose(docId, wanted);
  }

  /** 카드의 '이름 정하기'·'다른 곳에 저장': 정했으면 하던 닫기를 마친다. 그만뒀으면 카드를 그대로 둔다. '저장하고 닫기'면 다시 닫는다. */
  async function closeSaveAs(docId: string) {
    const asked = closeAsks[docId];
    if (!asked) return;
    if (asked.used) {
      setCloseAsk(docId, null);
      return void requestClose(docId);
    }
    // 자리를 고르는 동안에는 뒤에서 닫지 않는다.
    const ask = { ...asked };
    setCloseAsk(docId, ask);
    let saved = false;
    try {
      saved = ask.untitled ? await nameDoc(docId) : await store.saveAs(docId);
    } catch (e) {
      onerr(e, docId);
    }
    if (closeAsks[docId] !== ask) return;
    if (!saved) {
      if (ask.late) void closeWhenDone(docId, ask);
      return;
    }
    setCloseAsk(docId, null);
    await requestClose(docId);
  }

  async function closeDiscard(docId: string) {
    guard.pressed(docId);
    if (closeAsks[docId]?.untitled) {
      // 버리기: 이름 없는 파일을 지우고 탭을 뺀다. 실패하면 카드를 두고 알린다.
      try {
        await store.discard(docId);
        setCloseAsk(docId, null);
      } catch (e) {
        onerr(e, docId);
      }
      return;
    }
    setCloseAsk(docId, null);
    void store.close(docId).catch((e: unknown) => onerr(e, docId));
  }

  /**
   * 이름 정하기(이름 없는 문서의 "다른 곳에 저장"). 브라우저(개발 서버)에는 저장할 곳을 고르는 창이 없으므로 알리고
   * false — 앱에서 사용자가 창을 닫은 것(알림 없음)과 `isTauri()`로 가른다. 이름을 정했으면 true. 실패는 던진다.
   */
  async function nameDoc(docId: string): Promise<boolean> {
    if (!isTauri()) {
      say(NEW_DOC_TEXT.browserNoDialog, 5000);
      return false;
    }
    return store.saveAs(docId);
  }

  /** 새 문서('+' 알약·첫 화면·Ctrl/Cmd+N·Alt+N): 새 탭으로 만들고, 준비되면 종이에 초점을 준다. 실패 글은 저장소가 알린다. */
  async function newDoc(format?: NewDocFormat) {
    await makeDoc(format);
  }
  async function makeDoc(format?: NewDocFormat): Promise<string | null> {
    const before = new Set(store.tabs.map((t) => t.docId));
    await store.newDoc(format);
    const id = store.activeId;
    if (id === null || before.has(id)) return null;
    focusNewId = id;
    return id;
  }
  /** 새 문서를 만들고 열리기를 기다리는 중(문서 없이 녹음 시작). `id`는 만든 뒤에 안다. */
  let docWait = $state.raw<{ id: string | null; done: (id: string | null) => void } | null>(null);
  async function newReadyDoc(): Promise<string | null> {
    if (docWait) return null;
    return new Promise((resolve) => {
      const done = (id: string | null) => {
        docWait = null;
        resolve(id);
      };
      docWait = { id: null, done };
      void makeDoc().then((id) => (id === null ? done(null) : (docWait = { id, done })), () => done(null));
    });
  }
  $effect(() => {
    if (!docWait?.id) return;
    const { id, done } = docWait;
    const st = store.tabs.find((t) => t.docId === id)?.status.state;
    if (st === 'ready') done(id);
    else if (st !== 'opening') done(null); // 닫혔거나 열지 못했다
  });
  $effect(() => {
    const id = focusNewId;
    if (id === null) return;
    const t = store.tabs.find((x) => x.docId === id);
    // 탭이 사라졌거나 다른 탭으로 옮겼으면 그만둔다(그 탭에 돌아와도 초점을 빼앗지 않는다).
    if (!t || store.activeId !== id || t.status.state === 'failed') return void (focusNewId = null);
    if (t.status.state !== 'ready' || !t.pages || !docView) return;
    focusNewId = null;
    focusViewSoon();
  });

  /** 지금 저장(Ctrl/Cmd+S). 보기 전용이면 입력 막대와 같은 문구, 준비 안 된 탭이면 아무 일도 없다. */
  async function saveNow() {
    const t = tab;
    if (!t) return;
    try {
      // 지금 저장은 조합 확정을 입력기에 맡긴다(힘주지 않음: DocView.settle).
      const r = await store.saveNow(t.docId, settleFor(t.docId, false));
      if (r === 'viewOnly') onbar();
    } catch (e) {
      onerr(e);
    }
  }

  /** 사본으로 저장: 조합을 확정하고 핵심부가 고른 곳에 쓴다. 원본 탭·저장 상태는 그대로다. */
  async function saveCopy(docId: string) {
    const st = store.tabs.find((t) => t.docId === docId)?.status;
    if (st?.state !== 'ready') return;
    if (!st.editable.editable) return void say(st.editable.reason ? NOT_EDITABLE_TEXT[st.editable.reason] : '이 문서는 보기만 됩니다.', 5000);
    if (!isTauri()) return void say(COPY_TEXT.browserNoDialog, 5000);
    try {
      const made = await store.saveCopy(docId, settleFor(docId, false));
      if (!made) return;
      // 쓰는 사이 다른 탭으로 옮겼으면 어느 문서의 일인지 이름을 붙인다. 사본은 따로 있는 파일이라 원본 탭을 닫아도 열 수 있다.
      const text = ofDoc(docId, COPY_TEXT.saved(made.name, docId === store.activeId) + COPY_TEXT.picturesLeft(made.picturesLeft));
      notes.answer({ kind: 'copy', stays: true, text, button: { text: COPY_TEXT.open, run: () => void openCopy(made.copy) } });
    } catch (e) {
      if (e instanceof BackendError && e.code === 'NAME_TAKEN') say(ofDoc(docId, COPY_TEXT.nameTaken), 6000);
      else onerr(e, docId);
    }
  }

  // 창이 앞으로 오거나 탭을 바꾸면 그 문서의 파일이 바깥에서 바뀌었는지 본다. 같은 바깥 내용은 한 번만 알린다.
  /** 바깥에서 바뀌어 다시 읽을 수 있는 문서(`/바뀐 것 불러오기`가 보인다). */
  let reloadable = $state.raw<Readonly<Record<string, boolean>>>({});
  /** 문서마다 받아들인 마지막 답의 물음 번호. 그 앞에 물은 늦은 답과 다시 열기 전의 답은 버린다. */
  const outsideSeen = new Map<string, number>();
  let outsideAsk = 0;

  const canAsk = (docId: string) => store.tabs.some((t) => t.docId === docId && t.status.state === 'ready' && !t.reloading);

  /**
   * 파일이 바깥에서 바뀌었는지 묻는다. 물을 수 없거나 버릴 답이면 null, 묻지 못하면 던진다. 핵심부가 파일을 보지 못한 답
   * (`busy`·`unread`)은 사실이 아니다: 떠 있는 알림과 명령 줄을 그대로 둔다.
   */
  async function askOutside(docId: string): Promise<OutsideReport | null> {
    if (!canAsk(docId)) return null;
    const my = ++outsideAsk;
    const report = await backend.docOutside(docId);
    if (!canAsk(docId) || (outsideSeen.get(docId) ?? 0) > my) return null;
    if (report.change === 'busy' || report.change === 'unread') return report;
    outsideSeen.set(docId, my);
    reloadable = { ...reloadable, [docId]: report.change === 'changed' };
    if (report.change === 'same') notes.forget(docId, 'outside');
    return report;
  }

  /** `over`: 이 번호까지의 글 알림은 밀어내도 된다(Notes.hint). */
  async function checkOutside(docId: string, over = 0) {
    const r = await askOutside(docId).catch(() => null); // 다음에 다시 본다.
    if (r?.change === 'changed' || r?.change === 'edited') notes.hint(outsideNote(docId, r), over);
  }

  function outsideNote(docId: string, r: OutsideReport & { mark: number }): Hint {
    const key = `${r.change}:${r.mark}`;
    const [text, button] = r.change === 'edited'
      ? [OUTSIDE_TEXT.edited, { text: OUTSIDE_TEXT.copy, run: () => void saveCopy(docId) }]
      : [OUTSIDE_TEXT.changed, { text: OUTSIDE_TEXT.reload, run: () => void reloadOutside(docId, key) }];
    return { docId, kind: 'outside', key, text, button, ms: 30_000, again: () => checkOutside(docId) };
  }

  /** `/바뀐 것 불러오기`: 그 자리에서 파일을 묻고 사실대로 답한다. 묻는 동안 그 탭은 글을 받지 않는다. */
  async function reloadAsked(docId: string) {
    const ask = async () => {
      let r = await askOutside(docId);
      // 저장이 도는 중이면 마치기를 기다려 다시 묻는다. 더 늦게 물은 답이 먼저 왔을 때도 다시 묻는다.
      for (let i = 0; i < 2 && canAsk(docId) && (!r || r.change === 'busy'); i++) {
        if (r) await store.saveNow(docId);
        r = await askOutside(docId);
      }
      if (!canAsk(docId)) return; // 닫았거나 이미 불러오는 중이면 할 말이 없다.
      if (!r || r.change === 'busy') say(ofDoc(docId, OUTSIDE_TEXT.unseen), 6000);
      else if (r.change === 'same') say(ofDoc(docId, OUTSIDE_TEXT.none), 4000);
      else if (r.change === 'changed') await reloadOutside(docId, `${r.change}:${r.mark}`);
      else if (r.change === 'edited') notes.answer(outsideNote(docId, r));
      else notLoaded(docId, `unread:${r.error.code}`, r.error.message, () => void reloadAsked(docId));
    };
    const before = notes.last;
    try {
      await store.whileAsking(docId, settleFor(docId), ask, () => notes.makeRoom(docId, before));
    } catch (e) {
      if (canAsk(docId)) onerr(e, docId);
    }
  }

  /** 불러오지 못했다. 문서는 그대로다: 그 문서를 보고 있으면 파일이 온전해진 뒤 다시 해 볼 단추를 둔다. */
  function notLoaded(docId: string, key: string, why: string, run: () => void) {
    if (store.activeId !== docId) return say(ofDoc(docId, why), 6000);
    notes.answer({ docId, kind: 'outside', key, text: OUTSIDE_TEXT.failed(why), button: { text: OUTSIDE_TEXT.again, run }, ms: 30_000, again: () => checkOutside(docId) });
  }

  async function reloadOutside(docId: string, key: string) {
    notes.loading(docId);
    try {
      await store.reload(docId, settleFor(docId));
      // 다시 읽은 문서에는 되돌릴 지난 모습이 없다.
      notes.drop(docId, 'undo');
    } catch (e) {
      // 읽는 사이 탭을 닫았다.
      if (e instanceof BackendError && e.code === 'UNKNOWN_DOC') return;
      // 바뀐 것은 그대로 남았다.
      notes.forget(docId, 'outside');
      if (e instanceof BackendError && e.code === 'RESTORE_BLOCKED') {
        say(ofDoc(docId, OUTSIDE_TEXT.blocked), 6000);
        void checkOutside(docId);
      } else notLoaded(docId, key, e instanceof Error ? e.message : '', () => void reloadOutside(docId, key));
    }
  }

  /** 같은 번호의 문서를 다시 열었다: 옛 자리를 가리키는 것을 모두 비운다. */
  function onReopened(docId: string) {
    if (check.docId === docId) check.close();
    memo.forget(docId);
    brief.forget(docId);
    source.forget(docId);
    form.forget(docId);
    slots.forget(docId);
    notes.reopened(docId);
    pageWatch.forget(docId);
    outsideSeen.set(docId, ++outsideAsk);
    reloadable = { ...reloadable, [docId]: false };
    if (link.shown?.docId === docId) link.close();
    ai.forget(docId);
    if (store.activeId === docId) tableList = null;
  }

  // 탭을 옮기거나 닫거나 다 불러왔으면 알림 자리를 다시 본다.
  $effect(() => {
    void [store.activeId, store.active?.reloading, store.active?.asking, ...store.tabs.map((t) => t.docId)];
    untrack(() => notes.look());
  });

  $effect(() => {
    const id = store.activeId;
    // 앞 탭의 답이나 안내가 떠 있어도 바깥 변경이 먼저다(그 뒤에 새로 한 일의 답은 밀어내지 않는다).
    if (id) untrack(() => void checkOutside(id, notes.last));
  });

  async function openRecent(id: number) {
    try {
      await store.openRecent(id);
      focusViewSoon();
    } catch (e) {
      if (e instanceof BackendError && e.code === 'NOT_FOUND') {
        say(RECENT_TEXT.gone, 5000);
        await recent.load();
      } else onerr(e);
      // 고른 줄이 카드나 목록과 함께 사라졌으면 초점이 갈 곳을 잃는다. 그사이 다른 곳을 눌렀으면 그대로 둔다.
      await tick();
      if (!document.activeElement || document.activeElement === document.body) focusBack();
    }
  }

  /** 명령 목록의 다른 형식으로 저장 줄. 옛 형식은 고칠 수 없어도 바꿔 저장할 수 있다. */
  function convertRows(t: NonNullable<typeof tab>): CommandItem[] {
    const to = convertTo(t.format);
    return to.length > 0 ? [convertItem(to, { disabled: !(t.status.state === 'ready' && (t.status.editable.editable || isOldFormat(t.format))) })] : [];
  }

  /** 다른 형식으로 저장 카드가 쓸 것. 원본 탭·저장 상태는 그대로다. */
  function convertDeps(docId: string, from: DocFormat, to: ConvertTarget): ConvertDeps {
    return {
      docId,
      from,
      targets: convertTo(from),
      to,
      inApp: isTauri(),
      look: (kind) => store.convert(docId, kind, settleFor(docId, false)),
      pick: (ticket) => store.saveConvert(docId, ticket, settleFor(docId, false)),
      saved: (made) => {
        const text = ofDoc(docId, CONVERT_TEXT.saved(made.name, docId === store.activeId));
        notes.answer({ kind: 'copy', stays: true, text, button: { text: CONVERT_TEXT.open, run: () => void openCopy(made.copy) } });
      },
      missed: (msg, ms) => say(ofDoc(docId, msg), ms, true),
    };
  }

  async function openCopy(copy: number) {
    try {
      await store.openCopy(copy);
    } catch (e) {
      if (e instanceof BackendError && e.code === 'NOT_FOUND') say(COPY_TEXT.gone, 5000);
      else onerr(e);
    }
  }

  async function onEditRejected(docId: string, e: BackendError) {
    // 마크다운 문서의 거절은 그 형식의 말로(표·코드는 보기만, 모양은 적을 수 없음). 그 밖에는 ODT 문구나 핵심부가 준 말.
    const fmtOf = store.tabs.find((t) => t.docId === docId)?.format;
    say(ofDoc(docId, (fmtOf === 'md' ? mdRejectText(e.code) : null) ?? editRejectText(e.code, e.message)), 5000);
    // 첫 고침에서 보기만으로 바뀌었을 수 있다(NOT_EDITABLE): 탭 상태를 다시 물어 알약·편집 세션이 따르게 한다.
    await store.editRejected(docId, e.code);
    // 보기만으로 바뀌었으면 그 이유를 알린다("아직 고칠 수 없습니다"보다 까닭이 드러나게).
    const st = store.tabs.find((t) => t.docId === docId)?.status;
    if (e.code === 'NOT_EDITABLE' && st?.state === 'ready' && !st.editable.editable && st.editable.reason) {
      say(ofDoc(docId, NOT_EDITABLE_TEXT[st.editable.reason]), 5000);
    }
  }

  // 저장 상태가 문제·저장할 곳 필요로 바뀌면 보이지 않는 알림 영역에 한 번 읽히게 한다.
  let live = $state('');
  const lastSeen = new Map<string, DocStatus>();
  $effect(() => {
    const gone = new Set(lastSeen.keys());
    for (const t of store.tabs) {
      gone.delete(t.docId);
      const now = $state.snapshot(t.status) as DocStatus;
      const msg = attentionNotice(lastSeen.get(t.docId), now, t.name);
      lastSeen.set(t.docId, now);
      if (msg) announce(msg);
    }
    for (const id of gone) lastSeen.delete(id);
    // 닫은 문서에 적던 메모는 버린다.
    untrack(() => gone.forEach((id) => memo.drop(id)));
  });
  function announce(msg: string) {
    live = '';
    void tick().then(() => (live = msg));
  }

  async function revertOriginal(docId: string) {
    try {
      // 되돌리기는 문서를 다시 연다: 그 전에 남은 고침을 모두 보내 둔다(다시 연 문서에 옛 고침이 들어가지 않게).
      await store.revertOriginal(docId, settleFor(docId));
      notes.drop(docId, 'undo');
    } catch (e) {
      // 저장할 수 없는 상태면 돌아가기와 같이(문구 + 저장 카드). 카드는 단추가 끝나며 닫히므로 그 뒤에 다시 연다.
      blockedNotice(docId, e, true);
    }
  }

  async function saveAs(docId: string) {
    try {
      if (store.tabs.find((t) => t.docId === docId)?.newDoc?.untitled) await nameDoc(docId);
      else await store.saveAs(docId);
    } catch (e) {
      onerr(e, docId);
    }
  }

  /**
   * Mod+F: 막대에 초점. 찾기 방식이 아니면 '"' + 선택 글로 바꾸고 커서를 끝에, 이미 찾기 방식이면 글 전체를 고른다.
   * 선택 넓히기가 아직 줄에 있거나 날고 있으면(Shift+→ 직후 Mod+F) 지금 가진 글은 옛 선택의 것이다. 막대 초점은 바로
   * 옮기고(그 사이 친 글이 문서로 가지 않게), 줄이 빈 뒤의 선택 글이 오면 막대에 넣는다. 그동안 탭을 바꾸었거나 막대
   * 글을 고쳤으면 그대로 둔다.
   */
  async function startFind() {
    const t = tab;
    if (!t) return;
    const ed = docView?.editSession() ?? null;
    const before = t.view.bar;
    const late = ed && !ed.quiet ? ed.copyText() : null;
    const v = startFindValue(before, late ? null : (ed?.copyTextNow() ?? null));
    t.view.bar = v.value;
    await tick();
    bar?.focus(v.selectAll);
    if (!late) return;
    const text = await late;
    if (text === null || tab !== t || t.view.bar !== v.value) return;
    const w = startFindValue(before, text);
    if (w.value === v.value) return;
    t.view.bar = w.value;
    await tick();
    bar?.focus(w.selectAll);
  }

  /** Alt+G: 막대에 `/쪽 `을 적어 연다. */
  async function openPageBar() {
    const t = tab;
    if (!t) return;
    t.view.bar = '/쪽 ';
    await tick();
    bar?.focus();
  }

  function onstep(dir: 1 | -1) {
    const i = find?.step(dir) ?? null;
    if (i !== null) void docView?.revealMatch(i);
  }

  function onescape() {
    // AI가 이 문서의 답을 찾는 중이면 그만두기만 한다(막대 글은 남겨 다시 보낼 수 있게).
    // 한자를 고르던 Esc는 그것만 그만둔다.
    if (!hanja && (ai.cancel(store.activeId) || giveUpBrief() || giveUpForm())) return;
    // 카드가 떠 있으면 카드만 닫는다(기다리는 동안 막대에 새로 적은 글을 지우지 않게).
    if (aiCardUp) return ai.dismiss();
    if (tab) tab.view.bar = '';
    find?.clear();
    // Esc로 돌아간 뒤의 Enter는 일부러 누른 것이다.
    barEntered = false;
    focusViewSoon();
  }

  /** 공문 카드가 보이는 동안의 Esc는 기다리던 답을 그만두기다. 닫혔거나 다른 카드에 가려져 있으면 그 Esc는 다른 일을 하려는 것이다. */
  const giveUpBrief = (): boolean => (featureLayer?.isBriefShown() ?? false) && brief.giveUp(store.activeId);

  const giveUpForm = (): boolean => (featureLayer?.isFormShown() ?? false) && form.giveUp(store.activeId);

  /** 바꾸기 방식의 Enter: 모두 바꾸기. 보기만 문서·편집 세션이 없으면 보기만 이유를 보이고 아무것도 보내지 않는다. */
  async function replaceEnter() {
    const t = tab;
    const s = find;
    const ed = docView?.editSession() ?? null;
    if (!t || !s || !ed || t.status.state !== 'ready' || !t.status.editable.editable) return onbar();
    const o = await replaceAll(s, ed, settleFor(t.docId, false)).catch((e: unknown) => void onerr(e, t.docId));
    const n = o ? replaceNotice(o) : null;
    if (n) tell(t.docId, n.did, n.missed, 5000);
    // 바꿨으면 막대를 비우고 문서로.
    if (o?.kind === 'done') {
      t.view.bar = '';
      s.clear();
      if (store.activeId === t.docId) focusViewSoon();
    }
  }

  // ---- 첫 바퀴 D3 말로 고치기: 고른 채 막대에 그냥 적고 Enter → 제안 카드·종이 위 네모 → Enter 반영·Esc 닫기. ----
  const ai = new AiSession(backend, (text, ms, docId, tail = false) => say(text && ofDoc(docId, text), ms, tail), {
    reveal: (rects) => docView?.revealRects(rects, true),
    waits: (docId) => (docId !== store.activeId ? 'away' : featureLayer?.holdsAi() ? 'behind' : null),
  });
  /** 제안 카드가 화면에 떠 있다(기다리는 중이면 false). */
  const aiCardUp = $derived(featureLayer?.isAiShown() ?? false);
  // 두 번째 바퀴 K1 표기 검사: `/검사`가 규칙으로 살핀다. 카드는 FeatureLayer가, 덧그림은 DocView가 그린다.
  const check = new CheckSession(backend, {
    say: (text, ms) => say(text, ms),
    editor: editorNow,
    settle: (docId) => settleFor(docId, false)(),
    reveal: (rects) => docView?.revealRects(rects),
  });
  // 메모(`/메모`: 목록과 달기)와 링크 열기(Ctrl/⌘를 누른 채 누르기). 카드는 FeatureLayer가 그린다.
  const bookmarks = new Bookmarks(backend, {
    settle: (docId) => settleFor(docId, false)(),
    viewing: (docId) => store.activeId === docId,
    reveal: (rects) => docView?.revealRects(rects),
    caretAt: (pos) => void editorNow()?.caretAt(pos),
  });
  const memo = new MemoSession(backend, {
    say: (text, ms) => say(text, ms),
    hint: (text, ms, docId) => hint(docId, 'memo', text, ms),
    unhint: (docId) => notes.drop(docId, 'memo'),
    settle: (docId) => settleFor(docId, false)(),
    reveal: (rects) => docView?.revealRects(rects),
    caretAt: (pos) => void editorNow()?.caretAt(pos),
    add: async (docId, text, target) => (store.activeId === docId && docView ? docView.memo(text, readMemoAuthor(), target) : 'failed'),
    change: async (docId, m, text) => (store.activeId === docId && docView ? docView.memoChange(m, text) : 'failed'),
    undo: (docId) => store.activeId === docId && editorNow()?.dispatch({ kind: 'undo' }),
    target: async (docId) => (store.activeId === docId && docView ? docView.memoTarget() : null),
    viewing: (docId) => store.activeId === docId,
    missed: (docId, text, ms) => say(ofDoc(docId, text), ms, true),
  });
  // 보낼 글 보기: 막대에 고칠 말을 치는 동안 AI로 나갈 글을 막대 위의 띠에 적고 종이에 칠한다. 규칙은 aiPreview.svelte.ts에 있다.
  const aiPreview = new AiPreview(backend);
  // 받은 공문의 기한과 할 일(`/공문`, 읽기만). 카드는 FeatureLayer가 그리고, 보낼 글은 위의 카드로 보인다.
  /** 통째로 보내는 일(공문 정리, 양식 채우기)이 함께 쓰는 것. */
  const cardHost = {
    say: (text: string, ms: number, docId: string) => say(ofDoc(docId, text), ms),
    settle: (docId: string) => settleFor(docId, false)(),
    mark: () => {
      const at = { inputs, tab: store.activeId };
      return () => inputs === at.inputs && store.activeId === at.tab;
    },
    barText: () => tab?.view.bar ?? '',
    opened: () => bar?.focus(),
  };
  const briefAi = new BriefAi(backend, aiPreview, {
    ...cardHost,
    left: () => featureLayer?.focusBrief(),
    answered: (docId, r) => brief.answered(docId, r),
  });
  const brief = new BriefSession(
    backend,
    {
      say: (text, ms, docId) => say(docId === undefined ? text : ofDoc(docId, text), ms),
      settle: (docId) => settleFor(docId, false)(),
      pending: (docId) => views.holds(docId),
      revision: (docId) => aiEditor(docId).revision,
      reveal: (rects) => docView?.revealRects(rects),
      caretAt: (pos) => {
        const editor = editorNow();
        void editor?.caretAt(pos);
        return editor !== null;
      },
      seen: () => featureLayer?.isBriefShown() ?? false,
    },
    briefAi,
  );
  // 마크다운 원문 보기(`/원문`). 읽기만 하고, 펼친 채 종이에서 계속 고친다.
  const source = new SourceSession(backend, {
    say: (text, ms) => say(text, ms),
    settle: (docId) => settleFor(docId, false)(),
    caretPara: (docId) => {
      const editor = store.activeId === docId ? editorNow() : null;
      return editor?.zone ? null : (editor?.caret?.pos.para ?? null);
    },
    caretAt: (pos) => {
      const editor = editorNow();
      void editor?.caretAt(pos);
      return editor !== null;
    },
  });
  // 양식 채우기(`/채우기`). 카드는 FeatureLayer가 그리고, 넣기는 편집 한 묶음이다.
  const formAi: FormAi = new FormAi(backend, aiPreview, {
    ...cardHost,
    left: () => featureLayer?.focusForm(),
    textOf: (docId) => form.textOf(docId),
    answered: (docId, r, sheet, from) => form.answered(docId, r, sheet, from),
  });
  const form: FormSession = new FormSession(
    backend,
    {
      say: (text, ms, docId) => say(docId === undefined ? text : ofDoc(docId, text), ms),
      settle: (docId) => settleFor(docId, false)(),
      editor: editorNow,
      reveal: (rects) => docView?.revealRects(rects),
      seen: () => featureLayer?.isFormShown() ?? false,
    },
    formAi,
  );
  // 받은 양식의 채울 곳(Tab, `/채울곳`). 고칠 수 있는 문서에서만 센다.
  const slots = new SlotSession(backend, {
    say: (text, ms) => say(text, ms),
    hint: (text, ms, docId) => hint(docId, 'slot', text, ms),
    unhint: (docId) => notes.drop(docId, 'slot'),
    read: announce,
  });
  const link = new LinkSession(backend, openLink, (text, ms) => say(text, ms), () => {
    const room = featureLayer?.hasRoom() ?? true;
    if (room) featureLayer?.makeRoom('link');
    return room;
  }, (docId, to) => void bookmarks.go(docId, { at: to }));
  const recent = new Recent(backend, (text, ms) => say(text, ms));
  $effect(() => {
    if (tab?.status.state === 'ready' && docCaps(tab.format).memos) {
      const id = tab.docId;
      untrack(() => void memo.tell(id));
    }
  });
  $effect(() => {
    if (tab?.status.state === 'ready' && tab.status.editable.editable && docCaps(tab.format).slots) {
      const id = tab.docId;
      untrack(() => void slots.tell(id));
    }
  });
  // 첫 화면이 보일 때마다 최근 문서를 읽는다(문서를 열고 닫으면 달라진다).
  $effect(() => {
    if (started && !tab) untrack(() => void recent.load());
  });
  // 모두 제거가 답한 뒤(앱이 남아 있을 수 있다): 핵심부가 닫은 문서의 탭을 치우고, 지웠을 수 있는 목록을 다시 읽는다.
  async function afterWipe(): Promise<void> {
    await store.dropClosed();
    void recent.load();
    void recordings.load(null);
    const left = await backend.recList().catch(() => null);
    if (!left) return;
    const gone = (recId: string | null | undefined) => !!recId && !left.some((r) => r.recId === recId);
    if (rec.state === 'done' && gone(rec.info?.recId)) rec.close();
    if (gone(summary.recId)) summary.close();
  }
  const wipesBefore = untrack(wipedVersion);
  $effect(() => {
    if (wipedVersion() !== wipesBefore) untrack(() => void afterWipe());
  });
  // 기본 앱에서 뺐으면 "이제 …로 엽니다"는 옛말이다.
  $effect(() => {
    if (defaultsSession.status?.isDefault === false) untrack(() => notes.unsay(DEFAULTS_TEXT.done));
  });
  // 첫 바퀴 E3a 녹음: 세션 하나(녹음은 한 번에 하나). 패널은 FeatureLayer가 그린다.
  const rec = new RecSession(backend, (text, ms) => say(text, ms), { model: voiceModel });
  // 지난 녹음 목록(`/녹음목록`). 카드는 FeatureLayer가 그린다.
  const recordings = new Recordings(backend, (text, ms) => say(text, ms));
  let welcome = $state<ReturnType<typeof Welcome>>();
  // 첫 화면의 "지난 녹음 N개": 첫 화면이 보일 때와 녹음이 끝났을 때 센다.
  $effect(() => {
    const now = rec.recording ? rec.nowId : null;
    if (started && !tab) untrack(() => void recordings.load(null, now));
  });
  // 녹음 중 목소리 크기: 빛 무대와 입력 막대의 파형이 함께 묻는다(물음은 초당 10번 하나).
  const voice = new Voice(() => backend.recLevel());
  $effect(() => (rec.recording ? voice.run() : undefined));
  const recStarting = $derived(rec.state === 'starting' || docWait !== null);
  // 첫 바퀴 E3 녹음 요약: 사용자가 누를 때만 보낸다. 카드는 FeatureLayer가 그린다.
  const summary = new SummarySession(backend, (text, ms) => say(text, ms));
  rec.onedit = (recId) => summary.textChanged(recId);
  // 두 번째 바퀴 H1: 받아 적은 줄·요약 근거를 눌러 듣기. 녹음 중에는 틀지 않는다.
  const player = new RecPlayer(backend, (text, ms) => say(text, ms), { blocked: () => rec.recording || rec.state === 'starting' });

  /** 요약 카드의 "문서에 넣기"와 녹음 패널의 "글 넣기": 지금 탭의 커서가 있는 문단을 가르지 않고 그 뒤에(맨 앞이면 앞에) 한 번에. 넣었으면 `did`를 알리고 true(요약 카드는 닫힌다). */
  async function insertText(text: string, did: string, lines?: ParaLine[]): Promise<boolean> {
    // 문서 없이 넣으면(첫 화면에서 지난 녹음을 열었다) 새 문서를 만들어 거기에 넣는다. 커서가 놓일 때까지만 기다린다.
    if (!tab) {
      if ((await newReadyDoc()) === null) return false;
      for (let i = 0; i < 60 && !docView?.editSession()?.caret; i++) await new Promise((r) => setTimeout(r, 50));
    }
    const t = tab;
    const st = t?.status;
    if (!t || st?.state !== 'ready') {
      say(REC_TEXT.noDoc);
      return false;
    }
    const ed = docView?.editSession() ?? null;
    if (!st.editable.editable || !ed) {
      onbar();
      return false;
    }
    await settleFor(t.docId, false)();
    if (ed.zoneKind) {
      tell(t.docId, '', refusedIn(ed.zoneKind, 'summary'));
      return false;
    }
    // 마크다운만 제목·목록으로 넣는다. 다른 형식은 글자 그대로다.
    docView?.dropPicks();
    const r = await insertLines(ed, backend, t.docId, text, t.format === 'md' ? lines : undefined);
    if (r === 'noCaret') tell(t.docId, '', SUMMARY_TEXT.noCaret);
    if (r !== 'done') return false;
    tell(t.docId, did);
    focusViewSoon();
    return true;
  }
  // 부탁과 제안, 정리한 할 일은 그 문서에 묶여 있다: 다른 문서로 가도 남고, 닫으면 거둔다.
  let known: string[] = [];
  $effect(() => {
    const open = store.tabs.map((t) => t.docId);
    untrack(() => {
      for (const id of [ai.askingDoc, ai.shown?.docId]) if (id && !open.includes(id)) ai.forget(id);
      for (const id of known) if (!open.includes(id)) {
        brief.forget(id);
        source.forget(id);
        form.forget(id);
      }
      known = open;
    });
  });
  // 답을 기다리는 채 탭을 옮기면 떠 있는 알림에 문서 이름을 붙인다(돌아오면 뗀다).
  $effect(() => {
    void store.activeId;
    untrack(() => {
      if (notice.includes(AI_TEXT.asking) || notice.includes(AI_TEXT.reviewing)) ai.remind();
    });
  });

  /** AI 제안을 넣을 편집 세션. 답을 기다리는 동안 다른 문서를 보고 오면 세션이 새로 뜨므로 쓸 때마다 찾는다. */
  function aiEditor(docId: string): AiEditor {
    const live = () => views.live[docId]?.editSession() ?? null;
    return {
      get revision() {
        return live()?.revision ?? store.revisionOf(docId);
      },
      get composing() {
        return live()?.composing ?? '';
      },
      get owes() {
        return live()?.owes ?? false;
      },
      tryBatch: async (cmds) => (await live()?.tryBatch(cmds)) ?? { result: null, error: null },
    };
  }

  /** 고른 칸들이나 고른 글의 두 끝, 고르지 않았으면 커서만. 기다리는 동안 다른 문서로 갔을 수 있어 그 문서의 화면에 묻는다. */
  function aiRange(docId: string, ed: EditorSession): Omit<AiAt, 'typing' | 'bare'> {
    const cells = views.live[docId]?.pickedCells()?.cells;
    if (cells) return { cells };
    const r = ed.formatRange();
    return !r ? {} : ed.hasSelection ? { from: r.start, to: r.end } : { from: r.start };
  }

  let barComposing = $state(false);
  const previewAsk = $derived.by((): PreviewAsk | null => {
    const t = tab;
    const ed = docView?.editSession() ?? null;
    if (!t || !ed || !barFocused || t.status.state !== 'ready' || !t.status.editable.editable || ed.zoneKind) return null;
    if (ai.sentDoc !== null || ai.shown?.docId === t.docId) return null;
    if (detectMode(t.view.bar) !== 'edit' || !t.view.bar.trim()) return null;
    return { docId: t.docId, prompt: t.view.bar, revision: ed.revision, ...aiRange(t.docId, ed) };
  });
  $effect(() => {
    const [ask, composing] = [previewAsk, barComposing];
    // 카드가 닫히면 다시 묻는다.
    void aiPreview.card;
    untrack(() => aiPreview.want(ask, composing));
  });
  $effect(() => {
    const [docId, text] = [store.activeId, tab?.view.bar ?? ''];
    untrack(() => aiPreview.typed(docId, text));
  });
  const strip = $derived(aiPreview.painted && aiPreview.painted.docId === tab?.docId ? aiPreview.painted : null);
  const sendChip = $derived.by(() => {
    const ready = strip && aiPreview.latest;
    if (!ready) return null;
    const text = AI_TEXT.chip(ready, aiPreview.bare);
    // 띠에 다 드는지 재기 전에는 몇 문단이 나갈지 모른다.
    return { text, label: AI_TEXT.chipLabel(text), heard: aiPreview.measured === strip ? AI_TEXT.heard(ready, aiPreview.bare) : '' };
  });
  const sendCard = $derived(aiPreview.card && aiPreview.card.docId === tab?.docId ? aiPreview.card : null);
  let sendView = $state<ReturnType<typeof SendCard>>();

  /**
   * 고치기 방식의 Enter(`at`: 누른 때). `at`이 없으면 보내는 내용을 보자고 한 것이다(Shift+Enter, 딱지). 보기만 문서는 기존 고치기 거절
   * 길(onbar)을 탄다. 제안이 뜨면 막대를 비운다(기다리는 동안 새로 적은 글은 둔다). 이 문서의 제안이 떠 있으면 보내지 않고 카드로 간다.
   */
  async function aiEnter(text: string, at?: number) {
    // 카드가 떠 있으면 카드의 Enter다(막대의 Enter 단추를 눌렀다).
    if (sendCard && at !== undefined) return sendView?.press(at);
    // 누른 때에 보고 있던 것을 먼저 적어 둔다: 짜는 동안 화면이 바뀔 수 있다.
    const seen = at === undefined ? null : aiPreview.seen(at);
    const t = tab;
    const st = t?.status;
    const ed = docView?.editSession() ?? null;
    if (!t || st?.state !== 'ready' || !st.editable.editable || !ed) return onbar();
    if (ed.zoneKind) return void say(refusedIn(ed.zoneKind, 'ai'), 5000);
    const sent = t.view.bar;
    const o = await ai.send(text, {
      ...aiTarget(t, ed),
      may: (ready) => aiPreview.may(t.docId, ready, seen, at === undefined),
      hold: (ready) => {
        // 짜는 동안 다른 문서로 갔거나 막대 글을 고쳤으면 그 카드는 옛것이다.
        if (store.activeId !== t.docId || t.view.bar !== sent) return;
        aiPreview.open(t.docId, sent, ready);
        if (!bar?.hasFocus()) bar?.focus();
      },
    });
    if (o === 'pending') featureLayer?.callAi();
  }

  /** 보내는 내용 카드가 뜬 검토. 카드의 Enter가 같은 것을 다시 짤 때 쓴다. */
  let reviewing: { docId: string; more: string; range: () => Omit<AiAt, 'typing' | 'bare'> } | null = null;

  /** `/맞춤법`. 고른 글이나 칸이 있으면 그것만, 없으면 문서 전체를 본다. `이어서`는 나눠 보던 문서의 남은 곳이다. */
  function startReview(arg: string): boolean {
    const t = tab;
    const ed = docView?.editSession() ?? null;
    if (!t || !ed) return false;
    if (ed.zoneKind) {
      say(refusedIn(ed.zoneKind, 'ai'), 5000);
      return false;
    }
    const goOn = arg.trim() === '이어서';
    const rest = ai.reviewRest[t.docId];
    if (goOn && !rest) {
      say(AI_TEXT.reviewNoRest, 5000);
      return false;
    }
    if (toAiCard()) return true;
    const range = (): Omit<AiAt, 'typing' | 'bare'> => {
      if (goOn) return { purpose: 'review', from: rest.at, left: rest.count };
      const at = aiRange(t.docId, ed);
      return { purpose: 'review', ...(at.cells || at.to ? at : {}) };
    };
    reviewing = { docId: t.docId, more: goOn ? rest.more : arg.trim(), range };
    // 명령을 낸 막대가 빈 뒤에 카드를 띄운다: 카드는 막대의 글이 바뀌면 닫힌다.
    void tick().then(() => askReview(t, ed));
    return true;
  }

  async function askReview(t: NonNullable<typeof tab>, ed: EditorSession) {
    const r = reviewing;
    if (!r || r.docId !== t.docId) return;
    await ai.send(r.more, {
      ...aiTarget(t, ed),
      review: true,
      range: r.range,
      may: () => 'hold',
      hold: (ready) => {
        if (store.activeId !== t.docId || t.view.bar !== '' || reviewing !== r) return;
        aiPreview.open(t.docId, '', ready);
        if (!bar?.hasFocus()) bar?.focus();
      },
    });
  }

  function aiTarget(t: NonNullable<typeof tab>, ed: EditorSession) {
    const sent = t.view.bar;
    const arrived = () => {
      if (t.view.bar === sent) t.view.bar = '';
    };
    return { docId: t.docId, range: () => aiRange(t.docId, ed), editor: aiEditor(t.docId), settle: settleFor(t.docId, false), arrived };
  }

  /** 보내는 내용 카드의 Enter. 카드에 보인 것과 글자까지 같은 것만 보내고, 그사이 문서가 바뀌어 달라졌으면 새것을 보인다. */
  async function sendFromCard() {
    const t = tab;
    const card = sendCard;
    // 받은 공문 정리: 문서를 고치지 않으므로 보기만 되는 문서에서도 보낸다. 답은 공문 카드에서 기다린다.
    if (card?.ready.kind === 'brief') {
      await briefAi.send();
      return;
    }
    if (card?.ready.kind === 'fill') {
      await formAi.send();
      return;
    }
    const ed = docView?.editSession() ?? null;
    if (!t || !card || !ed) return;
    const review = card.ready.kind === 'review' && reviewing?.docId === t.docId ? reviewing : null;
    const o = await ai.send(review ? review.more : stripPrefix(card.prompt, 'edit'), {
      ...aiTarget(t, ed),
      ...(review ? { review: true, range: review.range } : {}),
      made: card.ready,
      may: (ready) => (aiPreview.card === card && aiPreview.shows(ready) ? 'go' : 'hold'),
      hold: (ready) => {
        if (aiPreview.card === card) aiPreview.open(t.docId, card.prompt, ready);
      },
      leaving: () => aiPreview.sent(),
    });
    if (o === 'missed' && aiPreview.card === card) aiPreview.close();
  }

  /** 떠 있는 제안 카드를 부르고 알린다(빈 막대의 Enter). */
  function toAiCard(): boolean {
    if (!aiCardUp) return false;
    say(AI_TEXT.pending, 6000);
    featureLayer?.callAi();
    return true;
  }

  /** 빈 막대의 Enter. 보내는 내용 카드가 떠 있으면 카드의 Enter고(막대의 Enter 단추를 눌렀다. 공문은 막대가 비어 있다), 아니면 제안 카드를 부른다. */
  function onblank(at: number): void {
    if (sendCard) sendView?.press(at);
    else toAiCard();
  }

  /** 초점이 글을 치는 칸(막대나 종이)에 있다. 종이 옆의 겹친 종이 단추는 아니다. 다른 창을 보는 동안에도 참이다: 그사이 뜬 카드가 돌아왔을 때 듣는다. */
  const atText = () => !!bar?.hasFocus() || (!!docView?.hasFocus() && !(document.activeElement instanceof HTMLButtonElement));

  /** 막대에서 친 글쇠는 제안 카드가 먼저 듣는다. */
  const barAside = (e: KeyboardEvent): boolean => sendView?.hear(e) || (featureLayer?.hearAi(e) ?? false);

  /**
   * 종이에서 친 글쇠도 제안 카드가 먼저 듣는다. 듣지 않던 카드도 거기 적힌 글쇠면 부른다(막대의 Enter와 같다). 앞서 친 글이 아직
   * 가는 중이면 이어 친 것이니 묻지 않고 문서로 보낸다. 가는 중인 것이 그 제안의 반영이면 카드가 아직 듣는다.
   * 모두 보기의 Enter는 문서를 고치지 않고 쪽을 여는 글쇠라, 듣지 않는 카드를 부르지 않는다.
   */
  function paperAside(e: KeyboardEvent): boolean {
    if (ai.applying && barAside(e)) return true;
    if (e.key === 'Escape' && !e.isComposing && (giveUpBrief() || giveUpForm())) return true;
    if (docView?.editSession()?.owes) return false;
    return barAside(e) || (callsCard(e) && (e.key !== 'Enter' || !!docView?.canFormat()) && toAiCard());
  }

  /** 입력 막대에서 글을 냈을 때: 고칠 수 없는 문서면 이유를 보인다. */
  function onbar() {
    const st = tab?.status;
    if (st?.state === 'ready' && !st.editable.editable) {
      say(st.editable.reason ? NOT_EDITABLE_TEXT[st.editable.reason] : '이 문서는 보기만 됩니다.', 5000);
    }
  }

  /** 입력 막대의 명령(`/그림`, `/굵게` 따위). 실행한 명령이면 막대를 비우고 문서로 돌아간다. */
  const running = new Set<string>();

  async function runCommand(text: string) {
    const t = tab;
    // `/기록`: 막대를 비우고 지금 탭의 기록 부채를 펼친다(초점은 부채가 가장 최근 종이로 가져간다).
    if (parseCommand(text).kind === 'history') {
      if (!t) return;
      t.view.bar = '';
      await openFan(t.docId);
      return;
    }
    // `/바뀐 곳`: 저장 카드를 연다(견주기는 카드가 열릴 때 시작한다).
    if (parseCommand(text).kind === 'changes') {
      if (!t || t.status.state !== 'ready') return;
      t.view.bar = '';
      return pillsView?.openCard(t.docId, () => focusViewSoon());
    }
    const parsed = parseCommand(text);
    if (parsed.kind === 'reload') {
      if (!t || t.status.state !== 'ready') return;
      t.view.bar = '';
      focusViewSoon();
      return reloadAsked(t.docId);
    }
    if (parsed.kind === 'copy') {
      if (!t) return;
      leaveBar(t);
      return saveCopy(t.docId);
    }
    // Esc로 닫은 기호 목록은 Enter로 다시 연다.
    if (parsed.kind === 'symbol' && t && editorNow() && findSymbols(parsed.arg).length > 0) return bar?.openList(t.view.bar);
    if (parsed.kind === 'hanja' && hanja?.pick && hanjaRows(hanja.pick, parsed.arg).length > 0) return bar?.openList(t?.view.bar);
    if (parsed.kind === 'painter') {
      if (t) await handOver(t, () => runPainter(parsed.act));
      return;
    }
    if (parsed.kind === 'pasteRich') {
      if (t?.status.state !== 'ready') return;
      if (!t.status.editable.editable) return onbar();
      if (docView?.pasteRich()) leaveBar(t);
      return;
    }
    // 첫 바퀴 기능 명령(`/pdf`·`/설정` 따위): 기능 입구 하나로 넘긴다. 마쳤으면 막대만 비운다(초점은 기능이 정한다).
    const fc = parseCommand(text);
    if (isFeatureCommand(fc)) {
      if (t && (fc.kind === 'pageBreak' || fc.kind === 'footnote' || fc.kind === 'endnote')) return handOver(t, () => feature(fc));
      // 달리는 중인 메모를 Enter로 한 번 더 보내지 않는다.
      const key = fc.kind === 'memo' || fc.kind === 'link' || fc.kind === 'bookmark' ? `${t?.docId}\n${text}` : null;
      if (key !== null && running.has(key)) return;
      if (key !== null) running.add(key);
      const was = t?.view.bar;
      try {
        // 명령을 낸 뒤 막대에 새로 친 글은 둔다(`leaveBar`와 같은 규칙).
        if ((await feature(fc)) && t && t.view.bar === was) t.view.bar = '';
      } finally {
        if (key !== null) running.delete(key);
      }
      return;
    }
    const act = () =>
      barCommand(text, t, {
        inApp: isTauri(),
        backend,
        view: docView,
        viewOf: (id) => (store.activeId === id ? docView : null),
        pickFiles: () => pictureInput?.click(),
        say: (m) => say(m, 5000),
        format: runFormat,
        table: runTableCmd,
        newDoc,
        open: openDialog,
      });
    if (t && (parsed.kind === 'format' || parsed.kind === 'table')) return handOver(t, act);
    const was = t?.view.bar;
    try {
      if ((await act()) && t) leaveBar(t, was);
    } catch (e) {
      onerr(e);
    }
  }

  /** 명령을 마쳤다: 막대를 비우고(그 탭이 지금 탭이면) 편집면으로 돌아간다. 명령을 낸 뒤 막대에 새로 친 글(`was`와 다르면)은 둔다. */
  function leaveBar(t: NonNullable<typeof tab>, was = t.view.bar) {
    if (t.view.bar !== was) return;
    t.view.bar = '';
    if (store.activeId === t.docId) focusViewSoon();
  }

  /**
   * 커서 자리를 고치는 명령: 편집 줄에 세우고 끝나기를 기다리지 않고 막대를 비워 종이로 간다. 이어 친 글은 줄에서 명령 뒤에 선다.
   * 하지 못했으면 친 말을 막대에 되돌리고, 그사이 아무것도 치거나 누르지 않았으면 초점도 막대로 돌린다.
   */
  async function handOver(t: NonNullable<typeof tab>, act: () => Promise<boolean>) {
    const was = t.view.bar;
    let went = false;
    const go = (e: Event) => void (went ||= !(e as KeyboardEvent).repeat);
    const heard = ['keydown', 'pointerdown'];
    for (const k of heard) window.addEventListener(k, go, true);
    try {
      const done = act();
      leaveBar(t);
      if (await done) return;
    } catch (e) {
      onerr(e);
    } finally {
      for (const k of heard) window.removeEventListener(k, go, true);
    }
    if (t.view.bar === '') t.view.bar = was;
    await tick();
    if (!went && store.activeId === t.docId) bar?.focus();
  }

  /** 명령 목록에서 고른 줄. 인자가 필요한 명령은 막대에 `/이름 `을 채우고 목록을 그대로 둔다. */
  async function onpickItem(item: CommandItem) {
    const t = tab;
    if (!t) return;
    if (item.id === 'picture' || item.id.startsWith('block:')) return void runCommand(item.name);
    if (item.id === 'newDoc') return void runCommand('새문서');
    if (item.id === 'newMarkdown') return void runCommand('새마크다운');
    if (item.id === 'newOdt') return void runCommand('새odt');
    if (item.id === 'open') return void runCommand('열기');
    if (item.id === 'copy') return void runCommand(COPY_TEXT.commandName);
    if (item.id === 'history') return void runCommand(HISTORY_TEXT.commandName);
    if (item.id === 'changes') return void runCommand('바뀐 곳');
    if (item.id === 'reload') return void runCommand(OUTSIDE_TEXT.reload);
    if (item.id === 'painterCopy') return void runCommand('서식 복사');
    if (item.id === 'painterPaste') return void runCommand('서식 붙이기');
    if (item.id === 'pasteRich') return void runCommand(item.name);
    if (['textBoxLine', 'textBoxFill', 'pictureCrop', 'pictureTurn', 'pictureFlip'].includes(item.id)) {
      // 이미 채운 이름이면 적은 그대로 한다: 자르기는 테를 끌게 하고, 돌리기는 오른쪽으로 90도, 뒤집기는 좌우다.
      if (t.view.bar.trim().replace(/\s+/g, ' ') === `/${item.name}`) return void runCommand(item.name);
      t.view.bar = `/${item.name} `;
      await tick();
      return bar?.focus();
    }
    if (item.id === 'caption') {
      const now = docView?.captionText() ?? `/${item.name} `;
      // 이미 있는 글은 보인 뒤에 지웠을 때만 없앤다: 이름만 다 적고 고르면 먼저 그 글을 채운다.
      const typed = t.view.bar.trim() === `/${item.name}`;
      if (typed && (now.trim() === t.view.bar.trim() || captionShown === now)) {
        captionShown = '';
        return void runCommand(item.name);
      }
      t.view.bar = captionShown = now;
      await tick();
      return bar?.focus();
    }
    if (item.id === 'symbol') {
      t.view.bar = '/기호 ';
      await tick();
      return bar?.focus();
    }
    if (item.id === 'hanja') {
      t.view.bar = HANJA_BAR;
      await tick();
      return bar?.focus();
    }
    if (item.id.startsWith('hanja:')) return void putHanja(t, item.id);
    const more = { link: LINK_BAR, bookmark: BOOKMARK_BAR, 'bookmark:drop': DROP_BOOKMARK_BAR }[item.id];
    if (more !== undefined) {
      t.view.bar = more;
      await tick();
      return bar?.focus();
    }
    // 안내 줄: 무엇을 이어 적는지 말한다.
    if (item.id === 'link:guide' || item.id === 'bookmark:guide') return say(ANCHOR_TEXT[item.id === 'link:guide' ? 'link' : 'bookmark'].ask, 5000);
    if (item.id.startsWith('bookmark:go:')) {
      const to = bookmarks.of(t.docId)[Number(item.id.slice('bookmark:go:'.length))];
      const was = t.view.bar;
      if (to && (await bookmarks.go(t.docId, to))) leaveBar(t, was);
      return;
    }
    if (item.id.startsWith('link:') || item.id.startsWith('bookmark:')) return void runCommand(item.name);
    const sym = symbolOfId(item.id);
    if (sym !== null) return insertSymbol(t, sym);
    if (item.id === 'aiOff' || item.id === 'aiOn' || item.id === 'reviewOn' || (Object.values(FEATURE_NAMES) as string[]).includes(item.id)) return void runCommand(item.name);
    const tp = pickTableItem(item);
    if (tp) {
      if ('fill' in tp) {
        t.view.bar = tp.fill;
        tableList = null;
        await tick();
        bar?.focus();
        return;
      }
      return handOver(t, () => runTableCmd(tp.run.name, tp.run.arg));
    }
    const p = pickItem(item);
    if (!p) return;
    if ('fill' in p) {
      t.view.bar = p.fill;
      await tick();
      bar?.focus();
      return;
    }
    return handOver(t, () => runFormat(p.run.name, p.run.arg));
  }

  /** 고른 기호를 커서 자리에 넣는다: 친 글과 같은 편집 줄을 지나 되돌리기·저장·칸·머리말에서 그대로 듣는다. */
  function insertSymbol(t: NonNullable<typeof tab>, ch: string) {
    const ed = editorNow();
    if (!ed) return onbar();
    if (docView?.inGrid()) return say(SYMBOL_GRID_TEXT, 5000);
    rememberSymbol(ch);
    docView?.dropPicks();
    ed.dispatch({ kind: 'type', text: ch });
    leaveBar(t);
  }

  // ---- 표 명령 실행 ----
  /** 막대·목록의 표 명령. 고칠 수 없는 문서면 그 이유를 알린다. 결과·오류 글귀는 문서 보기가 알림으로 올린다. 실행했으면 true. */
  async function runTableCmd(name: string, arg: string): Promise<boolean> {
    const st = tab?.status;
    if (!tab || st?.state !== 'ready') return false;
    if (!st.editable.editable) {
      onbar();
      return false;
    }
    return (await docView?.runTableCommand(name, arg)) ?? false;
  }

  /**
   * 표 글쇠가 여는 `t`의 막대: S(여러 칸 나누기)는 `/나누기 `를 채우고, Alt+Insert·Alt+Delete는 넣기·지우기 목록만. 줄에서 기다리는
   * 사이 다른 탭으로 갔으면 글만 적어 둔다(초점을 빼앗지 않는다).
   */
  async function openTableBar(t: NonNullable<typeof tab>, text: string, group: TableGroup | null) {
    t.view.bar = text;
    if (t.docId !== store.activeId) return;
    await tick();
    if (t.docId !== store.activeId) return;
    tableList = group;
    bar?.openList(text);
  }

  // ---- 모양 명령 실행 ----
  /**
   * 지금 탭이 고칠 수 있는 준비된 문서면 편집 세션과 지금 값 세션. 보기만이면 그 이유를 알리고 null. `name`은 그 형식에
   * 적을 수 있는지 볼 모양 명령이다.
   */
  function formatTarget(name: string): { ed: EditorSession; f: FormatSession; docId: string } | null {
    const t = tab;
    const st = t?.status;
    if (!t || st?.state !== 'ready') return null;
    if (!st.editable.editable) {
      onbar();
      return null;
    }
    // 모양을 적을 수 없는 형식(마크다운·ODT): 문서에 보내지 않고 알림 한 줄만.
    const caps = docCaps(t.format);
    if (!canLook(caps, name)) {
      say(caps.note, 5000);
      return null;
    }
    if (docView?.inGrid()) {
      say(FORMAT_TEXT.grid, 5000);
      return null;
    }
    const ed = editorNow();
    const f = fmt;
    return ed && f && f.docId === t.docId ? { ed, f, docId: t.docId } : null;
  }

  /**
   * 명령을 만들 때의 지금 값: 세션 값은 150ms 늦을 수 있으므로 그 범위를 바로 묻는다(못 물으면 세션 값). 커서만 있으면
   * 그 차례의 다음 글 모양을 얹는다(쌓인 굵게 켬 위에서 다시 굵게면 끔, 쌓인 크기에서 한 칸).
   */
  async function stateFor(sel: FormatSel, f: FormatSession, pending: CharProps | null): Promise<FormatState | null> {
    const state = (await f.now(sel)) ?? f.state;
    return isEmptySel(sel) ? withPending(state, pending) : state;
  }

  /**
   * 모양 명령을 누른 차례대로 실행하고 알린다. `build`는 편집 세션의 의도 줄에서 제 차례가 왔을 때의 범위와 지금 값(`now`, 다음 글
   * 모양을 얹은 것)으로 명령을 만든다(앞서 친 글·앞 모양 명령이 끝난 뒤, 뒤에 친 글은 그동안 기다린다). 선택 없이 낸 글자 명령은
   * 문서에 보내지 않고 다음 글 모양으로 쌓인다(T15). 칸을 골랐으면 고른 칸마다 입히고(되돌리기 한 번) 커서와 보던 자리, 고르기는
   * 그대로 둔다. 오류 글·읽어 주기·건너뛴 잠긴 문단은 알림(aria-live)으로, 핵심부 거절은 편집 세션이 문구 그대로 알린다(onEditRejected).
   * 실행했으면(또는 다음 글 모양으로 받았으면) true.
   */
  async function applyFormat(ed: EditorSession, f: FormatSession, build: FormatBuilder): Promise<boolean> {
    let was = -1;
    let state: FormatState | null = null;
    const known = async (ask: Promise<FormatState | null>) => (state = await ask);
    const onWords = () => ed.formatWith(async (sel, pending) => {
      const step = await build(sel, () => known(stateFor(sel, f, pending)));
      was = ed.revision;
      return step;
    });
    // 칸 고르기는 글 선택이 아니다: 커서 자리에 쌓지 않는다.
    const picked: { step: BuildResult | null; sent: Promise<EditResult | null> | null; words: ReturnType<typeof onWords> | null } = { step: null, sent: null, words: null };
    const turn = docView?.withPicked(
      (cells) => {
        if (!cells) return void (picked.words = onWords());
        if (cells === 'lost') picked.step = { error: TABLE_TEXT.lost };
        if (cells === 'lost' || !picked.step || !('cmd' in picked.step)) return;
        was = ed.revision;
        picked.sent = ed.applyBatch(toCells(picked.step.cmd, cells), true);
      },
      async (cells) => {
        picked.step = await build({ start: cells[0].from, end: cells[0].to, cell: true }, () => known(f.now(cells)));
      },
    );
    if (turn) await turn;
    const words = turn && !picked.words ? null : await (picked.words ?? onWords());
    const b = words ? words.step : picked.step;
    if (!b) return false;
    if ('error' in b) {
      tell(f.docId, '', b.error);
      return false;
    }
    if ('pending' in b) {
      if (words?.ok) tell(f.docId, b.say);
      return words?.ok ?? false;
    }
    const result = words ? words.result : await picked.sent;
    if (!result) return false;
    const said = result.revision !== was ? b.say : (b.same ?? (noLetters(b.cmd, state) ? FORMAT_TEXT.noLetters : b.say));
    const msg = f.say(result, f.docId === store.activeId ? said : undefined);
    if (msg) say(ofDoc(f.docId, msg), 4000);
    return true;
  }

  /** 서식 복사(Alt+C, `/서식 복사`·`/서식 붙이기`). 했으면 true. */
  async function runPainter(act: PainterAct): Promise<boolean> {
    const st = tab?.status;
    if (st?.state !== 'ready') return false;
    if (!docCaps(tab?.format).format) {
      say(docCaps(tab?.format).note, 5000);
      return false;
    }
    if (!st.editable.editable) {
      onbar();
      return false;
    }
    const g = formatTarget('');
    if (!g) return false;
    const { ed, f, docId } = g;
    // 보고 있지 않은 문서의 일은 못 한 것(뺀 모양, 잠긴 문단)이 있을 때만 이름과 함께 말한다.
    const pasted = (r: EditResult) => {
      const msg = f.say(r, docId === store.activeId || r.leftOut ? painter.pasted(r) : undefined);
      if (msg) say(ofDoc(docId, msg), 4000);
    };
    let copied = false;
    const onWords = () => ed.formatWith(async (sel, pending) => {
      const out = painter.step(act, sel);
      if (!('copy' in out)) return out;
      try {
        await backend.docCopyFormat(docId, sel.start, sel.end);
      } catch {
        return { error: PAINTER_TEXT.unread };
      }
      copied = true;
      tell(docId, painter.copied(pending !== null && isEmptySel(sel)), '', 6000);
      return null;
    });
    // 칸 고르기는 글 선택이 아니다: 빈 선택으로 보지 않고 고른 칸마다 입힌다. 기억한 것이 없으면 커서 칸을 기억한다.
    // 어느 칸인지, 기억한 것이 있는지는 줄의 제 차례에 본다(앞선 Alt+C가 아직 기억하는 중일 수 있다).
    let sent: Promise<EditResult | null> | null = null;
    let queued: ReturnType<typeof onWords> | null = null;
    const turn = act !== 'copy' && docView?.withPicked((cells) => {
      // 글에 할 일도 이 차례에 세운다: 뒤에 누른 자리로 가면 그곳의 서식을 기억하고 만다.
      if (!cells || (act === 'toggle' && !painter.holds)) return void (queued = onWords());
      const out = cells === 'lost' ? { error: TABLE_TEXT.lost } : painter.cells(cells);
      sent = 'error' in out ? Promise.resolve(null) : ed.applyBatch(out.cmds, true);
      if ('error' in out) tell(docId, '', out.error);
    });
    if (turn) {
      await turn;
      if (sent) {
        const result = await (sent as Promise<EditResult | null>);
        if (result) pasted(result);
        return result !== null;
      }
      if (!queued) return false;
    }
    const done = await (queued ?? onWords());
    if (done && 'error' in done.step) tell(docId, '', done.step.error);
    if (done?.result) pasted(done.result);
    return copied || done?.result != null;
  }

  /** 마크다운과 ODT 문단의 종류(`/제목 2`·`/글머리표`): 고른 범위의 문단 모두에. 거절은 편집 세션이 알린다. 실행했으면 true. */
  async function runBlock(name: string, arg: string): Promise<boolean> {
    const st = tab?.status;
    if (!tab || st?.state !== 'ready') return false;
    const { docId } = tab;
    if (!st.editable.editable) {
      onbar();
      return false;
    }
    if (docView?.inGrid()) {
      say(FORMAT_TEXT.grid, 5000);
      return false;
    }
    if (name === TASK_NAME) return runTask(docId);
    const out = await editorNow()?.formatWith(async (sel) => blockCmd(name, arg, sel));
    if (!out) return false;
    if ('error' in out.step) tell(docId, '', out.step.error);
    else tell(docId, out.step.say);
    return out.ok;
  }

  /** `/할일`: 커서의 문단을 할 일로 만들거나, 할 일이면 한 것과 하지 않은 것을 오간다. */
  async function runTask(docId: string): Promise<boolean> {
    const ed = editorNow();
    if (!ed) return false;
    const job: { step: ReturnType<typeof checkCmds>; sent: Promise<boolean> | null } = { step: null, sent: null };
    // 줄의 제 차례에 한다: 이어 친 글은 상자를 넣고 커서가 제자리로 간 뒤에 선다.
    await ed.inTurn(
      async (pos) => {
        if (!pos || pos.cell.length > 0) return;
        const start = { ...pos, offset: 0 };
        const [now, head] = await Promise.all([backend.docFormat(docId, start, start), backend.docText(docId, start, { ...pos, offset: 2 })]).catch(() => [null, ''] as const);
        job.step = checkCmds(pos, now?.block, head);
      },
      (pos) => {
        if (!job.step || !pos) return;
        const to = { ...pos, offset: pos.offset + (job.step.cmds.some((c) => c.kind === 'InsertText') ? 2 : 0) };
        let ok = false;
        job.sent = ed.applyBatch(job.step.cmds).then((r) => (ok = r !== null));
        void ed.caretAt(() => (ok ? to : null));
      },
    );
    if (!job.step || !(await job.sent)) return false;
    tell(docId, job.step.say);
    return true;
  }

  /** 막대·목록의 모양 명령(`/크기 12` → name `크기`, arg `12`). 실행했으면 true(막대를 비운다). */
  async function runFormat(name: string, arg: string): Promise<boolean> {
    if (canBlock(docCaps(tab?.format), name)) return runBlock(name, arg);
    const g = formatTarget(name);
    if (!g) return false;
    const { ed, f, docId } = g;
    return applyFormat(ed, f, async (sel, now) => {
      const [state, catalog] = await Promise.all([now(), f.ensureCatalog(ed.revision)]);
      const cat: DocCatalog | null = catalog ?? f.catalog;
      // 글꼴을 바꿀 수 없는 문서: 핵심부가 거절할 것을 미리 알린다(문구는 핵심부와 같다).
      if (name === '글꼴' && cat?.fontAddable === false) return { error: FORMAT_TEXT.fontNotAllowed };
      return buildCmd(name, arg, sel, state, cat);
    });
  }

  /**
   * 모양 단축키. 조합 중이었으면 먼저 확정하고(지금 확정 길: 편집면 commitComposition, 확정 글은 바로 줄에 들어간다)
   * 그 뒤 차례로 입힌다. 기다리지 않고 바로 줄에 넣으므로 단축키 뒤에 곧바로 친 글·누른 단축키도 그 차례를 지킨다.
   */
  async function runAction(a: FormatAction, composing: boolean) {
    const t = tab;
    if (!t) return;
    if (a.t === 'tool') {
      const caps = docCaps(t.format);
      return void (!canLook(caps, '굵게') ? say(caps.note, 5000) : docView?.focusCharTool());
    }
    if (a.t === 'bar') {
      t.view.bar = a.text;
      await tick();
      barScope = a.text.trim() === '/' ? 'para' : 'all';
      bar?.focus();
      return;
    }
    if (a.t === 'painter') {
      if (composing) void docView?.settle(true);
      try {
        await runPainter('toggle');
      } catch (e) {
        onerr(e);
      }
      return;
    }
    const g = formatTarget(actionName(a));
    if (!g) return;
    const { ed, f, docId } = g;
    // settle은 확정 글을 곧바로(첫 기다림 전에) 줄에 넣는다. 줄이 비기를 기다리지 않는다: 모양 명령도 줄에서 차례를 지킨다.
    if (composing) void docView?.settle(true);
    try {
      await applyFormat(ed, f, async (sel, now) => actionCmd(a, sel, await now(), f.catalog));
    } catch (e) {
      onerr(e);
    }
  }

  /**
   * 모양 단축키를 받았으면 true. 문서 보기(편집면·쪽 보기)에 초점이 있을 때만 듣는다(입력 막대·맥락 도구 안은 아니다).
   * 보기만 문서면 그 이유만 알린다. 조합 중에 온 글쇠는 `isComposing`을 떼고 풀어 본다.
   */
  function formatShortcut(e: KeyboardEvent, composing: boolean): boolean {
    const k = { key: e.key, code: e.code, ctrlKey: e.ctrlKey, metaKey: e.metaKey, altKey: e.altKey, shiftKey: e.shiftKey, isComposing: false };
    const a = formatKey(k, isMac);
    const t = tab;
    if (!a || !t || t.status.state !== 'ready' || !docView?.canFormat()) return false;
    e.preventDefault();
    if (!t.status.editable.editable) {
      onbar();
      return true;
    }
    void runAction(a, composing);
    return true;
  }

  /** 글자 도구에서 고른 모양을 지금 선택에 입힌다. 그 사이 선택이 없어졌으면(커서만) 다음 글 모양으로 쌓는다. */
  async function onCharTool(props: CharProps) {
    const g = formatTarget(onlyMarks(props) ? '굵게' : '크기');
    if (!g) return;
    const say = charPropsSay(props);
    try {
      await applyFormat(g.ed, g.f, async (sel): Promise<BuildResult> =>
        isEmptySel(sel) ? { pending: props, say } : { cmd: { kind: 'FormatChars', start: sel.start, end: sel.end, props }, say },
      );
    } catch (e) {
      onerr(e);
    }
  }

  /** 숨긴 파일 칸에서 고른 그림들을 커서 자리에 넣는다. */
  function onPicturesPicked() {
    const input = pictureInput;
    if (!input) return;
    const files = [...(input.files ?? [])];
    input.value = '';
    if (files.length > 0) void docView?.insertAtCaret(files);
  }

  // ---- 바뀐 곳 보기 ----
  function changesDoc(docId: string): ChangesDoc | null {
    const t = store.tabs.find((x) => x.docId === docId);
    if (!t || t.status.state !== 'ready') return null;
    const s = t.status;
    return { docId, format: t.format, newDoc: !!t.newDoc, editable: s.editable.editable, originalKept: s.originalKept, revision: s.revision, save: s.save, outside: !!reloadable[docId] };
  }

  /** 저장 카드가 열려 있다. */
  let saveCard = $state(false);
  function onSaveCard(docId: string | null) {
    saveCard = docId !== null;
    if (docId === null) return changesSession.close();
    void changesSession.open(() => changesDoc(docId), settleFor(docId, false));
  }

  // ---- 기록 부채(M3g) ----
  /** 그 탭(지금 탭)의 기록 부채를 펼친다. 목록을 못 받아 접혔으면(알림은 부채가 냈다) 종이로 초점을 돌린다. */
  async function openFan(docId: string) {
    const f = store.fan(docId);
    if (!f || store.activeId !== docId) return;
    fanNow = Date.now();
    await f.openFan();
    if (!f.open && store.activeId === docId) focusViewSoon();
  }

  /** 부채를 접고 종이(편집면)로 초점을 돌린다(`닫기`·Esc·끌어 접기). */
  function closeFan() {
    void fan?.close();
    focusViewSoon();
  }

  /**
   * `이 모습으로 돌아가기`: 남은 고침을 보낸 뒤 돌아간다. 성공하면 부채가 접히고(저장소) 다시 연 종이에 초점, 알림은
   * `fanNotice`가 띄운다. 저장 상태 때문에 막혔으면(RESTORE_BLOCKED) 부채를 연 채 문구를 알리고 그 탭 저장 카드를 연다.
   */
  async function restoreFan(docId: string) {
    const f = store.fan(docId);
    const v = f?.selected ?? null;
    if (!f || v === null) return;
    try {
      await store.restoreTo(docId, v, settleFor(docId));
      // 돌아가면 문서를 다시 연다: 준비되어 쪽 보기가 다시 뜨면 종이에 초점(새 문서와 같은 길).
      if (store.activeId === docId) focusNewId = docId;
    } catch (e) {
      fanError(docId, e);
    }
  }

  /** 알림의 `되돌리기`와 돌아간 뒤 Ctrl/Cmd+Z: 마지막 돌아가기를 되돌린다. 되돌릴 것이 없으면 false. */
  function undoRestore(docId: string): boolean {
    if (!store.fan(docId)?.lastRestore) return false;
    notes.drop(docId, 'undo');
    void store
      .undoRestore(docId, settleFor(docId))
      .then((r) => {
        if (r && store.activeId === docId) focusNewId = docId;
      })
      .catch((e: unknown) => fanError(docId, e));
    return true;
  }

  function fanError(docId: string, e: unknown) {
    if (e instanceof BackendError && e.code === 'HISTORY_UNREADABLE') return say(ofDoc(docId, HISTORY_TEXT.unreadable), 5000);
    blockedNotice(docId, e, false);
  }

  /** 오류를 알리고, 저장 상태 때문에 막혔으면(RESTORE_BLOCKED) 그 탭 저장 카드를 연다. `afterCardClose`면 카드가 닫힌 다음 틱에 연다. */
  function blockedNotice(docId: string, e: unknown, afterCardClose: boolean) {
    onerr(e, docId);
    if (!(e instanceof BackendError && e.code === 'RESTORE_BLOCKED')) return;
    const open = () => {
      if (store.activeId === docId) pillsView?.openCard(docId, undefined, HISTORY_TEXT.blocked);
    };
    if (afterCardClose) setTimeout(open, 0);
    else void tick().then(open);
  }

  /** 부채가 알린 것: 돌아간 뒤는 `되돌리기` 단추가 달린 알림(8초), 그 밖은 글만. */
  function fanNotice(docId: string, n: FanNotice) {
    if (n.kind === 'restored') {
      notes.answer({ docId, kind: 'undo', stays: true, text: n.text, button: { text: HISTORY_TEXT.undo, run: () => undoRestore(docId) || say(ofDoc(docId, HISTORY_TEXT.editedSince), 6000) } });
    } else {
      say(ofDoc(docId, n.text), 5000);
    }
  }

  // 편집 세션에 Ctrl/Cmd+Z 이어 받기를 단다: 핵심부에 되돌릴 것이 없고 이 탭에 마지막 돌아가기가 있으면 그것을 되돌린다.
  $effect(() => {
    const ed = editorNow();
    const id = tab?.docId;
    if (!ed || !id) return;
    ed.onUndoEmpty = () => undoRestore(id);
  });

  // ODT를 열면 한 번 알린다(첫 바퀴 F3): 화면 배치는 다를 수 있어도 저장은 원본 그대로. 여기서 만든 문서에는 다른 원본이 없다.
  $effect(() => {
    for (const t of store.tabs) {
      if (t.status.state !== 'ready' || t.newDoc || !isOdtName(t.name)) continue;
      const id = t.docId;
      untrack(() => hint(id, 'odt', ODT_TEXT.openNotice, 6000));
    }
  });

  /** 묻지 않은 안내 글: 그 문서를 보고 있고 알림 자리가 비었을 때 뜬다. */
  function hint(docId: string, kind: NoteKind, msg: string, ms: number) {
    notes.hint({ docId, kind, text: keysFor(msg, isMac), ms });
  }

  /** 방금 한 일의 답: 늘 곧바로 뜬다(돌아간 뒤의 단추 알림을 밀어내도 Ctrl/Cmd+Z는 그대로 된다). */
  function say(msg: string, ms = 3000, tail?: boolean) {
    notes.say(keysFor(msg, isMac), ms, tail);
  }

  /** 기본 앱을 지금은 묻지 않는다: 녹음, 다른 알림·카드, 여는 중인 문서. */
  function askBlocked(): boolean {
    if (notice !== '' || actionNote !== null || exitAsk !== null || ai.shown || ai.asking || briefAi.waiting !== null || formAi.waiting !== null || rec.recording || recStarting) return true;
    if (Object.keys(closeAsks).length > 0 || store.tabs.some((t) => t.status.state === 'opening')) return true;
    return document.querySelector('[data-testid="update-pill"], [role="dialog"]') !== null;
  }

  /** `docId`를 주면 그 문서의 일로 알린다(보고 있지 않으면 이름과 함께). */
  function onerr(e: unknown, docId?: string) {
    const msg = e instanceof Error ? e.message : '문서를 열지 못했습니다.';
    say(docId === undefined ? msg : ofDoc(docId, msg), 6000);
  }

  /** 파일 고르는 창이 떠 있다: 단추·글쇠·맥의 메뉴를 거듭 눌러도 하나만 띄운다. */
  let picking = false;
  async function openDialog() {
    if (picking) return;
    picking = true;
    try {
      const before = store.tabs.length;
      await store.openDialog();
      // 브라우저에는 파일 선택 창이 없다(앱에서만 열린다).
      if (!isTauri() && store.tabs.length === before) say('파일 선택 창은 앱에서만 열립니다.');
    } catch (e) {
      onerr(e);
    } finally {
      picking = false;
    }
  }

  /** 막대에서 Enter로 낸 명령이 아직 종이로 돌아가지 않았다. */
  let barEntered = false;

  /** `entered`: 카드의 Enter로 돌아간다. */
  function focusViewSoon(entered = false) {
    void tick().then(() => {
      const guard = entered || (barEntered && !!bar?.hasFocus());
      docView?.focus();
      if (!guard) return;
      barEntered = false;
      docView?.guardEnter();
    });
  }

  /** 머리 줄의 알약이나 카드가 사라진 뒤의 초점: 문서가 있으면 종이, 첫 화면이면 그 단추. */
  const focusBack = (entered = false) => (tab ? focusViewSoon(entered) : welcome?.focus());

  // "모두 제거"를 막는 까닭(이름 없는 문서, 녹음)이 달라지면 설정이 다시 센다.
  const blockKey = $derived(JSON.stringify([rec.state, rec.recording, ...store.tabs.map((t) => [t.docId, t.name, t.status.state, t.status.state === 'ready' && t.status.save.state === 'saved', store.revisionOf(t.docId) > 0])]));
  let blockSeen: string | undefined;
  $effect(() => {
    const key = blockKey;
    if (blockSeen !== undefined && key !== blockSeen) untrack(dataChanged);
    blockSeen = key;
  });

  // 열어 둔 탭과 보던 쪽을 바뀔 때마다 적어 둔다(다시 켜면 돌아온다). 끝내기 흐름에 기대지 않는다.
  const sessionKey = $derived(store.sessionKey());
  $effect(() => {
    const key = sessionKey;
    if (!key) return;
    const timer = setTimeout(() => store.remember(key), 300);
    return () => clearTimeout(timer);
  });

  function onview(docId: string, v: ViewState) {
    const t = store.tabs.find((x) => x.docId === docId);
    if (!t) return;
    t.view.zoom = v.userZoom;
    t.view.scrollTop = v.scrollTop;
    t.view.page = v.page;
    pageNumbers[docId] = v.pageNumber;
  }

  // ---- 첫 바퀴 기능(P0) ----
  function featureCtx(): FeatureCtx {
    const at = { inputs, tab: store.activeId };
    return {
      tab: tab ? { docId: tab.docId, name: tab.name, status: tab.status, format: tab.format } : null,
      backend,
      view: docView,
      layer: featureLayer,
      rec,
      summary,
      check,
      memo,
      bookmarks,
      brief,
      source,
      form,
      hanjaWhy,
      convert: convertDeps,
      slot: toSlot,
      review: startReview,
      ai,
      newReadyDoc,
      inApp: isTauri(),
      isMac,
      say,
      missed: (docId, msg, ms) => say(ofDoc(docId, msg), ms, true),
      unmoved: () => inputs === at.inputs && store.activeId === at.tab,
      viewing: (docId) => store.activeId === docId,
      focusDoc: () => focusViewSoon(),
    };
  }

  /** `/채울곳`: 다음 빈 곳에 커서를 둔다. */
  async function toSlot(): Promise<boolean> {
    const ed = editorNow();
    return !!tab && !!ed && slots.next(tab.docId, ed);
  }

  /** 기능 명령 하나를 실행한다(막대·글쇠 공용). 마쳤으면 true. */
  async function feature(c: FeatureCommand): Promise<boolean> {
    try {
      return await runFeature(c, featureCtx());
    } catch (e) {
      onerr(e);
      return false;
    }
  }

  function run(a: KeyAction): boolean {
    // 기능 글쇠(Mod+Shift+E·Mod+P·Mod+Alt+R): 브라우저 인쇄 창 따위가 뜨지 않게 늘 기본 동작을 막는다.
    const fk = keyFeature(a);
    if (fk) {
      void feature(fk);
      return true;
    }
    if (a === 'next') { store.next(); focusViewSoon(); return store.tabs.length > 1; }
    if (a === 'prev') { store.prev(); focusViewSoon(); return store.tabs.length > 1; }
    if (a === 'open') {
      // 닫힌 자리에 둔 초점은 새로 여는 문서가 받게 비운다.
      restSpot?.blur();
      void openDialog();
      return true;
    }
    if (a === 'close') {
      if (!tab) return false;
      void requestClose(tab.docId);
      return true;
    }
    if (a === 'copy') {
      if (tab) void saveCopy(tab.docId);
      return true;
    }
    // 지금 저장: 브라우저 저장 창이 뜨지 않게 늘 기본 동작을 막는다.
    if (a === 'save') {
      void saveNow();
      return true;
    }
    // 찾기(Mod+F): 준비된 문서 화면에서는 브라우저 찾기 창을 늘 막는다. 막대가 보일 때만 막대로 간다.
    if (a === 'find') {
      if (tab?.status.state !== 'ready') return false;
      if (barShown) void startFind();
      return true;
    }
    if (a === 'goPage') {
      if (barShown) void openPageBar();
      return barShown;
    }
    // 새 문서(Mod+N·Alt+N): 브라우저의 새 창(Ctrl+N)·맥 Option+N 죽은 글쇠가 가지 않게 늘 기본 동작을 막는다.
    if (typeof a === 'object' && 'kind' in a) {
      void newDoc();
      return true;
    }
    if (typeof a === 'object') {
      if (store.tabs.length === 0) return false;
      store.activateIndex(a.index);
      focusViewSoon();
      return true;
    }
    // 확대·축소: 쪽 보기가 있을 때만.
    if (!docView) return false;
    if (a === 'zoomIn') docView.zoomIn();
    else if (a === 'zoomOut') docView.zoomOut();
    else void docView.zoomReset();
    return true;
  }

  /** 맥의 메뉴 막대에서 고른 일: 글쇠와 같은 길. 조합 중인 글은 먼저 확정한다. */
  function fromMenu(id: string): void {
    const a = menuAction(id);
    if (!a) return;
    void docView?.settle(true);
    if ('key' in a) run(a.key);
    else void feature(a.feature);
  }

  function onkeydown(e: KeyboardEvent) {
    // 쪽 보기 스크롤 상자가 초점을 받았을 때 스스로 처리한 키(확대·PageUp/Down)는 다시 하지 않는다.
    if (e.defaultPrevented) return;
    // 기록 부채가 펼쳐져 있으면 창 글쇠보다 먼저 부채가 받는다(입력 막대에 초점이 있으면 막대가 받는다).
    if (fan?.open && !barFocused && fanView?.handleKey(e)) return;
    if (e.isComposing) {
      // 조합 중 모양 단축키: 조합을 먼저 확정하고 입힌다(runAction).
      if (formatShortcut(e, true)) return;
      // 조합 중 Mod+S·Mod+W: 기본 동작(브라우저 저장 창·탭 닫기)을 막고 저장하거나 닫는다. 둘 다 먼저 조합을 확정한다(settleFor).
      const a = keyAction({ key: e.key, code: e.code, ctrlKey: e.ctrlKey, metaKey: e.metaKey, shiftKey: e.shiftKey, altKey: e.altKey, isComposing: false }, isMac);
      // 조합 중 Mod+N: 브라우저 새 창을 막고, 조합 글을 확정해 줄에 넣은 뒤(모양 단축키와 같은 길) 새 문서를 만든다.
      if (a !== null && typeof a === 'object' && 'kind' in a) {
        e.preventDefault();
        void docView?.settle(true);
        void newDoc();
        return;
      }
      // 조합 중 Mod+O도 같다.
      if (a === 'open') {
        e.preventDefault();
        void docView?.settle(true);
        run(a);
        return;
      }
      // 조합 중 Alt+G: 조합 글을 확정해 줄에 넣고 막대를 연다.
      if (a === 'goPage' && barShown) {
        e.preventDefault();
        void docView?.settle(true);
        void openPageBar();
        return;
      }
      // 조합 중 기능 글쇠: 끼어들지 않고(조합을 깨지 않음) 브라우저 기본 동작(인쇄 창 등)만 막는다.
      if (a !== null && keyFeature(a)) {
        e.preventDefault();
        return;
      }
      if (a === 'save' || a === 'copy' || (a === 'close' && tab)) {
        e.preventDefault();
        if (a === 'save') void saveNow();
        else if (a === 'copy') { if (tab) void saveCopy(tab.docId); }
        else if (tab) void requestClose(tab.docId);
      }
      return;
    }
    // 돌아간 뒤 알림이 떠 있는 동안 종이에서 Shift+Tab은 그 알림의 되돌리기 단추로 간다(Tab은 탭 글자·표 칸 이동이라 건드리지 않는다).
    // 표 칸 안 Shift+Tab(앞 칸)은 표 길이 먼저 받아 defaultPrevented로 위에서 걸러진다.
    if (e.key === 'Tab' && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && actionNote && !barFocused && docView?.hasFocus() && actionNoteView?.focus()) {
      e.preventDefault();
      return;
    }
    // 제안 카드의 단추에도 같은 글쇠로 간다.
    if (e.key === 'Tab' && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && aiCardUp && !barFocused && docView?.hasFocus() && featureLayer?.enterAi()) {
      e.preventDefault();
      return;
    }
    const a = keyAction(e, isMac);
    if (a !== null) {
      if (run(a)) e.preventDefault();
      return;
    }
    if (formatShortcut(e, false)) return;
    if (guard.stray(e, restSpot) && tab?.status.state === 'ready' && tab.status.editable.editable) say(CLOSE_TEXT.parked, 5000);
    if (!tab || e.ctrlKey || e.metaKey || e.altKey) return;
    const st = tab.status.state;
    if (e.key === 'Escape' && st === 'opening') {
      e.preventDefault();
      closeOpening(tab.docId);
    } else if (e.key === 'Escape' && st === 'failed') {
      // 열지 못한 탭 닫기도 잃지 않는 닫기 길로: 되살리다 열지 못한 이름 없는 문서면 버리기·취소를 묻는다.
      e.preventDefault();
      void requestClose(tab.docId);
    } else if (e.key === 'Enter' && st === 'failed') {
      // 단추나 입력칸에 초점이 있으면 그쪽 Enter가 먼저다. 초점이 비었을 때만 받는다.
      const t = e.target;
      if (t === document.body || t === document.documentElement || t === null) {
        e.preventDefault();
        void openDialog();
      }
    }
  }

  onMount(() => {
    appInfo().then(
      (v) => (info = v),
      () => (connError = true),
    );
    const offDrag = onDragHover((over) => (dragging = over));
    // 앱 끌어 놓기의 그림 묶음: 문서가 없거나 보기만이면 알리기만, 아니면 놓은 점에 넣는다.
    const offPictures = onPicturesDropped((p) => {
      void picturesDropped(p, store.active, backend, docView, (m) => say(m, 5000)).catch(onerr);
    });
    const offMenu = onAppMenu(fromMenu);
    // 앱 끝내기 전 마무리(Rust가 창이 살아 있을 때 묻는다): 조합 확정·줄 비우기, 숨은 보기와 내려간 세션이 하던 일을 다 하기.
    const offSettle = onExitSettle(() => [() => views.settleForExit()]);
    const offWaiting = onExitWaiting(() => views.owing());
    const offUpdate = updateSession.start();
    const offExit = onExitBlocked((p) => {
      if (p.docs.length === 0) {
        exitAsk = null;
        return;
      }
      const first = p.busy ? undefined : p.docs.find((d) => store.tabs.some((t) => t.docId === d.docId));
      if (first) store.activate(first.docId);
      exitAsk = p;
    });
    store
      .start()
      .catch(() => (connError = true))
      .finally(() => {
        started = true;
        // 브라우저 길(개발용): 개발 서버의 픽스처 폴더 안 파일을 연다. 앱(Tauri)에서는 화면이 경로를 보내지 않는다.
        if (!isTauri()) {
          for (const p of new URLSearchParams(location.search).getAll('open')) {
            backend.devOpenPath(p).then((s) => store.add([s]), onerr);
          }
        }
      });
    return () => {
      offDrag();
      offPictures();
      offExit();
      offMenu();
      offSettle();
      offWaiting();
      offUpdate();
      store.dispose();
      finds.dispose();
      for (const v of formats.values()) v.session.dispose();
      formats.clear();
      notes.dispose();
      pageWatch.dispose();
    };
  });
</script>

<!-- 앱 어디에 놓아도 브라우저가 파일을 따라 열지 않게 한다(앱에서는 Rust가 받는다). -->
<svelte:window
  onfocus={() => { notes.front(true); if (store.activeId) void checkOutside(store.activeId, notes.last); }}
  onblur={() => notes.front(false)}
  bind:innerWidth
  onkeydowncapture={oninputseen}
  onpointerdowncapture={oninputseen}
  onbeforeinputcapture={oninputseen}
  oncompositionstartcapture={oninputseen}
  onpastecapture={oninputseen}
  ondropcapture={oninputseen}
  oncopy={noteFieldCopy}
  oncut={noteFieldCopy}
  {onkeydown}
  ondragover={(e) => e.preventDefault()}
  ondrop={(e) => e.preventDefault()}
  oncontextmenu={(e) => { if (!keepsNativeMenu(e.target)) e.preventDefault(); }}
/>

<Stage
  {glyphs}
  docId={store.activeId}
  saved={tab?.status.state !== 'ready' || tab.status.save.state === 'saved'}
  busy={ai.asking || briefAi.waiting !== null || formAi.waiting !== null || summary.busy}
  recording={rec.recording}
  askVoice={() => voice.read()}
  askPower={() => backend.appPower().then((r) => r.power)}
/>

<!-- --strip: 보낼 글이나 명령 목록이 막대 위를 덮은 만큼 알림을 위로 올린다. -->
<div class="screen" data-state={!tab ? 'empty' : tab.status.state} style:--strip="{(aiPreview.tall && aiPreview.tall + 8) + barList}px">
  <span class="sr-only" tabindex="-1" bind:this={restSpot}></span>
  <header class="top">
    {#if tab}
      <div class="lead">
      <DocPills
        docs={pills}
        currentId={store.activeId}
        onselect={(id) => { store.activate(id); focusViewSoon(); }}
        onnew={() => void newDoc()}
        onopen={() => void openDialog().then(() => void (focusNewId = store.activeId))}
        openKeys={keysFor('Ctrl+O', isMac)}
        onclose={(id) => void requestClose(id)}
        bind:this={pillsView}
        onrevert={revertOriginal}
        onsaveas={saveAs}
        oncopy={saveCopy}
        hint="Ctrl + Tab으로 다음 문서"
        thumb={(id) => (store.tabs.some((t) => t.docId === id && t.status.state === 'ready') ? firstPage(backend, id) : Promise.resolve(null))}
        alwaysNew
        closeAsk={closeCard}
        onclosesaveas={closeSaveAs}
        onclosediscard={closeDiscard}
        onclosecancel={(id) => setCloseAsk(id, null)}
        oncard={onSaveCard}
      >
        {#snippet changes(docId: string)}
          {@const doc = changesDoc(docId)}
          {#if doc && changesSession.docId === docId}<ChangesList session={changesSession} {doc} />{/if}
        {/snippet}
      </DocPills>
      <!-- 마크다운은 글꼴이 파일에 없어 알리지 않는다. -->
      {#key tab.docId}<FontNote fonts={tab.format === 'md' ? [] : fontSubs.list(tab.docId)} />{/key}
      </div>
    {:else}
      <div class="pill glass" role="status"><span class="dot"></span><b>빛글</b><span>열린 문서가 없습니다</span></div>
    {/if}
    <!-- 새 버전 알약: 준비됐을 때만 오른쪽 위에. 누르면 앱 끝내기와 같은 마무리(조합 확정·편집 줄 비우기) 뒤에 깔고 다시 켠다. -->
    <UpdatePill
      session={updateSession}
      settle={() => views.finish()}
      restart={restartApp}
      recording={rec.recording || rec.state === 'starting'}
      say={(m) => say(m, 6000)}
      onfocusreturn={focusBack}
      onnotes={() => void feature({ kind: 'update', arg: '' })}
    />
    <!-- 기본 앱으로 쓸지 한 번 묻는 알약: 조용할 때만. -->
    <DefaultAskPill blocked={askBlocked} quiet={() => performance.now() - lastInputAt} say={(m) => say(m, 6000)} onfocusreturn={focusBack} />
  </header>

  <!-- 문서 보기. 탭을 바꿔도 하던 일이 남았으면 숨긴 채 두었다가 다 하면 내린다(DocViews). -->
  {#each views.shown as t (t.docId)}
    {@const on = t.docId === store.activeId}
    <DocView bind:this={views.live[t.docId]} hidden={!on} backend={viewBackend} tab={t} revision={() => store.revisionOf(t.docId)} onview={(v) => onview(t.docId, v)} onpageerror={(code) => void store.pageError(t.docId, code)} find={on ? find : null} onPageCount={(n) => { store.setPageCount(t.docId, n); pageWatch.note(t, n); }} onpagesvg={(node) => fontSubs.seen(t.docId, node)} historyCount={t.status.state === 'ready' ? t.status.historyCount : 0} fan={on ? fan : null} changes={on ? changesSession : null} onfanopen={() => void openFan(t.docId)} onrevision={(rev) => { store.noteRevision(t.docId, rev); ai.docChanged(t.docId, rev); }} onEdited={(rev) => { store.markEdited(t.docId, rev); finds.get(t.docId)?.docChanged(rev); check.docChanged(t.docId, rev); memo.docChanged(t.docId, rev); brief.docChanged(t.docId, rev); source.docChanged(t.docId, rev); form.docChanged(t.docId, rev); slots.docChanged(t.docId); }} onlink={(page, x, y) => void link.ask(t.docId, page, x, y)} onEditRejected={(e) => void onEditRejected(t.docId, e)} onnotice={(m) => say(ofDoc(t.docId, m), 5000)} fmt={on ? fmt : null} onformat={(p) => void onCharTool(p)} toolSuspended={barFocused} onopenbar={(text) => (text === HANJA_BAR ? askHanja(t) : void openTableBar(t, text, null))} ontablelist={(g) => void openTableBar(t, '/', g)} ai={on && aiCardUp ? ai : null} aiPreview={on ? aiPreview : null} aiMarks={on && !aiCardUp ? cardMarks([hanjaMark, memo, form, brief], t.docId) : []} {slots} check={on && check.docId === t.docId ? check : null} menuBlocked={ai.askingDoc === t.docId || ai.shown?.docId === t.docId} onpaperkey={paperAside} />
  {/each}
  {#if !tab}
    {#if started}<Welcome bind:this={welcome} onopen={() => void openDialog()} onnew={() => void newDoc()} onrecord={() => void feature({ kind: 'record', arg: '' })} recBusy={rec.recording || recStarting} pastCount={recordings.count} onpast={() => void feature({ kind: 'recordings', arg: '' })} {recent} onrecent={(id) => void openRecent(id)} onmorerecent={() => void feature({ kind: 'recent', arg: '' })} {dragging} />{/if}
  {:else}
    {@const st = tab.status}
    {#if st.state === 'opening'}
      <OpeningCard name={tab.name} elapsedMs={st.elapsedMs} stage={st.stage} oncancel={() => closeOpening(tab.docId)} />
    {:else if st.state === 'failed'}
      <OpenError name={tab.name} message={openErrorText(st.error.code, st.error.message)} onopen={() => void openDialog()} onclose={() => void requestClose(tab.docId)} />
    {:else if tab.pages}
      {#if fan?.open}
        <HistoryFanView bind:this={fanView} {fan} nowMs={fanNow} onrestore={() => void restoreFan(tab.docId)} onclose={closeFan} />
      {/if}
      <InputBar bind:this={bar} bind:value={tab.view.bar} bind:focused={barFocused} bind:listHeight={barList} items={barItems} scope={barScope} onpick={(it) => ((barEntered = true), void onpickItem(it))} listOnly={hanja !== null} onsubmit={(e) => (e.mode === 'find' ? void replaceEnter() : e.mode === 'command' ? ((barEntered = true), void runCommand(e.text)) : void aiEnter(e.text, e.at))} onlook={(text) => void aiEnter(text)} sending={sendChip} bind:composing={barComposing} busy={ai.askingDoc === tab.docId || briefAi.waiting === tab.docId || formAi.waiting === tab.docId} recording={rec.recording ? fmtClock(rec.ms) : ''} {recStarting} recKeys={keysFor(REC_TEXT.barKeys, isMac)} {voice} onrecord={() => void feature({ kind: 'record', arg: '' })} count={find?.countText ?? ''} note={aiPreview.off ? (notice === aiPreview.off ? '' : aiPreview.off) : detectMode(tab.view.bar) === 'find' ? (find?.whereText ?? '') : ''} live={find?.live ?? ''} {onstep} {onescape} {onblank} aside={barAside} />
      {@const shown = sendCard ?? strip}
      {#if shown}
        <SendCard bind:this={sendView} session={aiPreview} of={shown} onsend={() => void sendFromCard()} onlook={() => void aiEnter(stripPrefix(tab?.view.bar ?? '', 'edit'))} onback={() => (form.shown ? featureLayer?.focusForm() : brief.shown && featureLayer?.focusBrief())} inbar={(el) => el.closest('.bar') !== null} inpaper={(el) => el.matches('.scroller, .surface')} tobar={() => bar?.focus()} />
      {/if}
    {/if}
  {/if}

  {#if exitAsk}
    <ExitCard
      names={exitAsk.docs.map((d) => d.name)}
      waiting={!!exitAsk.busy}
      ondiscard={async () => {
        try {
          // 저장하지 않고 끝내기는 카드에 적힌 문서만 버린다.
          await confirmExit(exitAsk?.busy ? [] : (exitAsk?.docs.map((d) => d.docId) ?? []));
        } catch (e) {
          onerr(e);
        }
      }}
      oncancel={() => {
        void cancelExit().catch(onerr);
        exitAsk = null;
      }}
    />
  {/if}

  <!-- 첫 바퀴 기능의 카드·패널 층(설정 섬 등). -->
  <FeatureLayer bind:this={featureLayer} onfocusreturn={focusBack} onpaper={() => docView?.focus()} attext={atText} {say} {ai} {rec} {recordings} {summary} {player} {check} {memo} {form} {brief} {source} {link} {recent} onrecent={(id) => void openRecent(id)} oninsertsummary={(text, lines) => insertText(text, SUMMARY_TEXT.inserted, lines)} oninserttranscript={(text) => insertText(text, REC_TEXT.inserted)} onmicsettings={isTauri() && isMac ? () => void backend.micSettings().catch(() => say(REC_TEXT.micSettingsFailed, 6000)) : undefined} activeDocId={tab?.docId ?? null} ahead={exitAsk !== null || closeCard !== null || saveCard || !!fan?.open} />

  <input
    bind:this={pictureInput}
    type="file"
    multiple
    accept="image/png,image/jpeg,image/gif,image/bmp,image/webp,image/tiff,image/heic,image/heif,.png,.jpg,.jpeg,.gif,.bmp,.webp,.tif,.tiff,.heic,.heif"
    hidden
    data-testid="picture-input"
    onchange={onPicturesPicked}
  />

  <!-- 단추 알림은 하나뿐이고, 새 알림(id)이면 새로 그린다(8초를 다시 센다). -->
  {#each actionNote ? [actionNote] : [] as n (n.id)}
    <ActionNote bind:this={actionNoteView} text={n.docId === undefined ? n.text : ofDoc(n.docId, n.text)} action={n.action} ms={n.ms} since={n.since} above={barShown} onaction={() => notes.press(n.id)} ondone={() => notes.done(n.id)} onfocusreturn={() => focusViewSoon()} />
  {/each}
  <p class="note glass card" class:on={notice !== '' || working !== ''} class:above={barShown} class:onfan={!!fan?.open} role="status" aria-live="polite">{notice || working}</p>
  <p class="sr-only" aria-live="polite" data-testid="save-live">{live}</p>

  <footer class="ver" aria-label="백엔드 연결">
    {#if info}<span data-testid="version">{info.name} {info.version}</span>
    {:else if connError}<span data-testid="error">백엔드 연결 안 됨</span>{/if}
  </footer>
</div>

<style>
  .screen { position: fixed; inset: 0; z-index: 1; }
  /* 탭이 많아 한 줄에 다 들어가지 않으면 새 버전 알약이 아랫줄 오른쪽으로 내려간다(화면 밖으로 밀리지 않게).
     그때 늘어난 빈 곳은 종이를 누르는 데 걸리지 않는다. */
  .top { position: absolute; left: 29px; right: 29px; top: 29px; display: flex; flex-wrap: wrap; row-gap: 9px; justify-content: space-between; align-items: flex-start; z-index: 6; pointer-events: none; }
  .top > :global(*) { pointer-events: auto; }
  /* 알약 줄과 그 곁의 글(대체 글꼴). */
  .lead { display: flex; align-items: center; gap: 9px; min-width: 0; max-width: 100%; }
  .pill { height: 34px; padding: 0 17px 0 15px; border-radius: 17px; display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--sub); }
  .pill b { color: var(--text); font-size: 14px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--grad-diag); margin-right: 2px; }
  /* 알림: 가운데 아래의 작은 유리 알약. 문서가 열려 입력 막대가 있으면 그 위에 뜬다(종이 위에서도 읽히게 바탕을 둔다). */
  .note {
    position: absolute; left: 50%; bottom: 14px; transform: translateX(-50%);
    margin: 0; padding: 8px 16px; border-radius: 18px;
    max-width: min(720px, calc(100vw - 48px)); width: max-content;
    text-align: center; font-size: 13px; line-height: 1.45; color: var(--text);
    z-index: 5; pointer-events: none; opacity: 0; transition: opacity 0.16s;
  }
  .note.on { opacity: 1; }
  .note.above { bottom: calc(112px + var(--strip, 0px)); }
  /* 부채가 펼쳐진 동안은 받침판이 막대 바로 위까지 내려와 아래에서는 겹친다: 받침판 위 가장자리 위(탭 줄 높이)에 둔다.
     그 자리의 탭 줄(.top)보다 앞에, 비치지 않는 바탕으로 뜬다. 탭 줄 아래는 함께 열리는 저장 카드의 자리다. */
  .note.onfan { bottom: auto; top: 18px; z-index: 7; background: var(--glass-solid); }
  @media (prefers-reduced-motion: reduce) { .note { transition: none; } }
  .ver { position: absolute; right: 12px; bottom: 6px; font-size: 10px; color: var(--sub); opacity: 0.5; z-index: 1; pointer-events: none; }
</style>

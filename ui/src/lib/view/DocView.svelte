<script module lang="ts">
  export interface ViewState {
    /** 지금 쓰는 확대 배율. */
    zoom: number;
    /** 사용자가 정한 확대. null이면 창에 맞춘 기본 확대를 따라가는 중(탭의 `view.zoom`에 그대로 저장한다). */
    userZoom: number | null;
    /** 0부터 센 쪽 위치(PageBox.index). 탭에 저장하는 값. */
    page: number;
    /** 화면에 보이는 쪽 번호(PageBox.pageNumber). 무대 큰 글자에 쓴다. */
    pageNumber: number;
    scrollTop: number;
  }

  /** 탭의 쪽 정보(문서를 연 때의 것) → 고친 뒤 다시 받은 쪽 정보. 보기가 내려갔다 다시 떠도 지금 쪽으로 보인다. */
  const EDITED_PAGES = new WeakMap<PageBox[], PageBox[]>();
</script>

<script lang="ts">
  // 쪽 보기: 스크롤 상자 하나, 안에 전체 높이만큼의 자리. 보이는 쪽과 위아래 한 화면 여유분만 DOM에 두고,
  // 그릴 쪽은 RenderQueue가 순서·동시 수·보관 수를 지켜 가져온다. 확대(Ctrl+휠·키)와 쪽 번호를 알린다.
  import type { AnchorAsk, AnchorDone } from '../edit/intentQueue';
  import type { MemoAdd, MemoAsk, MemoChange, MemoTarget } from '../memo/memoSession.svelte';
  import { tick, untrack } from 'svelte';
  import type { DocTab } from '../docs/docs.svelte';
  import type { Backend, Caret, CaretZone, CellSel, ErrorCode, MarginKind, Memo, PageBox, PicCrop, PicItem, SelRect } from '../protocol';
  import type { BackendError } from '../backend';
  import { BOTTOM_PAD, TOP_PAD, clampZoom, currentPage, defaultZoom, layoutPages, visibleRange, ZOOM_STEP } from './layout';
  import { acceptsFormatKeys, fitRatio, nextMode, zoomForRatio, GRID_FIT_RATIO, TO_SINGLE, type ViewMode } from './viewMode';
  import PageSlot from './PageSlot.svelte';
  import { RenderQueue, wantOrder } from './renderQueue';
  import { Jobs } from './jobs';
  import { preloadDocFonts } from '../theme/preloadDocFonts';
  import { EditorSession } from '../edit/editor.svelte';
  import Overlay from '../edit/Overlay.svelte';
  import EditSurface from '../edit/EditSurface.svelte';
  import PaperMenu from '../edit/PaperMenu.svelte';
  import { PAGE_BREAK_TEXT } from '../edit/pageBreakText';
  import { TOC_TEXT, mdRefusal, parseToc, tocSaid } from '../toc/toc';
  import { RICH_TEXT } from '../edit/richText';
  import PageNumberTool from '../edit/PageNumberTool.svelte';
  import { nearSpot } from '../edit/pageNumber';
  import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
  import MarginLines from '../edit/MarginLines.svelte';
  import PageSetupTool from '../edit/PageSetupTool.svelte';
  import { PageSetupSession } from '../edit/pageSetupSession.svelte';
  import { PAGE_SETUP_TEXT } from '../edit/pageSetupText';
  import NoteBand from '../edit/NoteBand.svelte';
  import ZoneBand from '../edit/ZoneBand.svelte';
  import { keysFor } from '../keys';
  import { BOX_TEXT, ENDNOTE_TEXT, isMargin, noObjectsIn, NOTE_TEXT, refusedIn, ZONE_TEXT, zoneTools, type NoteKind, type ZoneToolId } from '../edit/zoneText';
  import { spotOf, topOf, type Spot } from './stayPut';
  import { docCaps } from '../format/docCaps';
  import FindOverlay from '../find/FindOverlay.svelte';
  import AiEdits from '../ai/AiEdits.svelte';
  import AiPaint from '../ai/AiPaint.svelte';
  import type { AiPreview } from '../ai/aiPreview.svelte';
  import AiMarks from '../ai/AiMarks.svelte';
  import type { AiSession } from '../ai/aiSession.svelte';
  import CheckMarks from '../check/CheckMarks.svelte';
  import type { CheckSession } from '../check/checkSession.svelte';
  import type { FindSession } from '../find/findSession.svelte';
  import { onEveryPage } from '../find/findText';
  import { caretBox, matchBoxes, nearestRects, placesFrom, scrollToReveal, toPage, type PagePlace } from '../edit/geometry';
  import type { TextPos } from '../protocol';
  import type { CellSpan } from '../format/cellFormat';
  import { PictureSession, samePicRef } from '../picture/pictureSession.svelte';
  import { CAPTION_TEXT, captionBar, captionSay, noCaption, parseCaption } from '../caption/caption';
  import PictureLayer from '../picture/PictureLayer.svelte';
  import { cellEdge } from '../picture/handles';
  import { guideAt } from '../slot/slotGuide';
  import type { SlotSession } from '../slot/slotSession.svelte';
  import CaretReader from '../a11y/CaretReader.svelte';
  import { pictureGate, type HeldCaret, type PictureSource } from '../picture/pictureRoutes';
  import { insertLate } from '../picture/lateInsert';
  import { isPictureCandidate } from '../picture/bytes';
  import { HANJA_BAR, HANJA_TEXT } from '../hanja/hanjaText';
  import { parseBoxLook } from '../picture/boxLook';
  import { noCrop, parseCrop, parseFlip, parseTurn, tooSmall } from '../picture/shape';
  import { BOX_LOOK_TEXT, BOX_MAKE_TEXT, PICTURE_CLOSED_TEXT, PICTURE_GRID_TEXT, PICTURE_LOST_TEXT, PICTURE_SLIPPED_TEXT, SHAPE_TEXT } from '../picture/pictureText';
  import CharTool from '../format/CharTool.svelte';
  import type { FormatSession } from '../format/formatSession.svelte';
  import type { CharProps } from '../protocol';
  import ContextTool from '../chrome/ContextTool.svelte';
  import { picBox } from '../edit/geometry';
  import { isDrag, opensLink } from '../edit/pointer';
  import { TableSession } from '../table/tableSession.svelte';
  import TableOverlay from '../table/TableOverlay.svelte';
  import { tableTools, pickTableTool, type ToolRow } from '../table/tableTools';
  import type { TableGroup } from '../table/tableCmds';
  import { TABLE_TEXT, announceText } from '../table/tableText';
  import { parseTableCmdParts } from '../table/tableCmds';
  import FanStack from '../history/FanStack.svelte';
  import ChangeMarks from '../history/ChangeMarks.svelte';
  import type { ChangesSession } from '../history/changes.svelte';
  import type { HistoryFan } from '../history/historyFan.svelte';
  import { CellClipboard } from '../table/cellClipboard';
  import { repeats } from '../heldKey';
  import { dropSpot } from '../table/dropSpot';
  import type { Listed } from '../table/lineDrag';
  import TableGrips from '../table/TableGrips.svelte';
  import { cellsIn, lineDrop, readCells, runBar, runTable, seatDrop, tableKey, toolAnchorPart, toolTarget, toolVisible, type TableHost } from '../table/tableRoutes';

  let {
    backend,
    tab,
    revision,
    onview,
    onpageerror,
    onEdited,
    onrevision,
    onPageCount,
    onpagesvg,
    onEditRejected,
    find = null,
    onnotice,
    fmt = null,
    onformat,
    toolSuspended = false,
    onopenbar,
    ontablelist,
    slots = null,
    historyCount = 0,
    fan = null,
    changes = null,
    onfanopen,
    aiMarks = [],
    ai = null,
    aiPreview = null,
    check = null,
    menuBlocked = false,
    onpaperkey,
    hidden = false,
    onlink,
  }: {
    backend: Backend;
    tab: DocTab;
    /** 이 문서의 지금 수정 번호(탭을 오가며 다시 띄운 편집 세션이 이어 센다). 없으면 0부터. */
    revision?: () => number;
    onview?: (v: ViewState) => void;
    /** 쪽을 그리다 난 오류의 코드. 엔진이 죽은 오류면 위쪽이 문서 상태를 다시 물어 탭을 실패로 바꾼다. */
    onpageerror?: (code: ErrorCode) => void;
    /** 편집으로 문서가 바뀔 때마다(커서 이동·선택·조합 갱신은 아님). 위쪽이 저장 상태를 "고치는 중"으로 둔다. */
    onEdited?: (revision: number) => void;
    /** 문서의 수정 번호가 바뀌었다(고침이 아닌 조합도). 다시 띄운 보기가 `revision`으로 이어 센다. */
    onrevision?: (revision: number) => void;
    /** 편집 응답이 알려 준 지금 쪽 수(쪽 수 표시용). */
    onPageCount?: (count: number) => void;
    /** 쪽 그림이 올 때마다(대체 글꼴 알림이 읽는다). */
    onpagesvg?: (node: SVGSVGElement) => void;
    /** 고침이 거절됐을 때(문서는 그대로, 핵심부 문구가 든 오류). 위쪽이 알림을 띄운다. */
    onEditRejected?: (e: BackendError) => void;
    /** 이 탭의 찾기 세션. 있으면 찾은 곳을 종이 위에 덧그린다(보기만 문서도). */
    find?: FindSession | null;
    /** 그림 넣기·고르기가 알릴 글(넣지 못한 그림, 잠긴 그림). 위쪽이 알림으로 띄운다. */
    onnotice?: (msg: string) => void;
    /** 이 탭의 지금 값 세션(M3d). 있으면 글을 고를 때 글자 도구를 띄운다. */
    fmt?: FormatSession | null;
    /** 글자 도구에서 고른 모양. 고른 범위에 입히는 것은 위쪽이 한다. */
    onformat?: (props: CharProps) => void;
    /** 입력 막대에 초점이 있어 글자 도구를 숨긴다. */
    toolSuspended?: boolean;
    /** 표 글쇠 S(여러 칸 나누기): 입력 막대를 명령 방식으로 열고 글을 채운다. */
    onopenbar?: (text: string) => void;
    /** Alt+Insert·Alt+Delete: 입력 막대를 명령 방식으로 열고 표 넣기·지우기 목록만 보인다. */
    ontablelist?: (group: TableGroup) => void;
    /** 받은 양식의 채울 곳. 있으면 그런 양식에서 Tab이 채울 곳 사이를 옮긴다. */
    slots?: SlotSession | null;
    /** 이 문서의 지난 모습 수(M3g). 0보다 크면 지금 쪽 뒤에 겹친 종이(최대 3장)를 그린다. */
    historyCount?: number;
    /** 이 탭의 기록 부채 상태. 펼쳐져 있으면 겹친 종이 대신, 고른 모습과 다른 곳을 쪽 왼쪽 바깥 빛 띠로 그린다. */
    fan?: HistoryFan | null;
    /** 바뀐 곳 보기(저장 카드가 연다). 부채가 펼쳐져 있으면 부채의 것이 먼저다. */
    changes?: ChangesSession | null;
    /** 겹친 종이 가장자리를 누르거나 끌었다(펼치기는 위쪽이 한다). */
    onfanopen?: () => void;
    /** 메모가 가리키는 곳의 네모(찾기 덧그림과 같은 자리 계산). */
    aiMarks?: SelRect[][];
    /** 이 탭에 띄운 AI 제안(첫 바퀴 D3). 있으면 바뀔 글자를 덧그린다. */
    ai?: AiSession | null;
    /** 막대에 적은 말로 AI에 보낼 문단(이 탭의 것). 있으면 종이에 옅게 칠한다. */
    aiPreview?: AiPreview | null;
    /** 이 탭의 표기 검사(K1). 있으면 찾은 곳을 덧그린다. */
    check?: CheckSession | null;
    /** 종이를 막는 것(AI 카드)이 떠 있어 오른쪽 단추 메뉴를 띄우지 않는다. */
    menuBlocked?: boolean;
    /** 종이에서 친 글쇠를 먼저 본다(`EditSurface`의 `aside`. 모두 보기에서는 쪽 보기 상자가 묻는다). */
    onpaperkey?: (e: KeyboardEvent) => boolean;
    /** 다른 탭을 보고 있다: 그리지 않고 초점과 글쇠를 받지 않으며, 하던 일만 마친다(DocViews가 띄우고 내린다). */
    hidden?: boolean;
    /** Ctrl(맥은 ⌘)을 누른 채 종이를 눌렀다(쪽 좌표). 링크인지는 위쪽이 묻는다. */
    onlink?: (page: number, x: number, y: number) => void;
  } = $props();

  /** 알린다. 숨어 있는 동안에는 못 한 일만 알린다(`done`: 한 일을 알리는 글). */
  function say(msg: string, done = false): void {
    if (!hidden || !done) onnotice?.(msg);
  }
  /** 편집 줄 밖에서 도는 일. */
  const jobs = new Jobs();

  let scroller = $state<HTMLDivElement>();
  let vw = $state(0);
  let vh = $state(0);
  let scrollTop = $state(untrack(() => tab.view.scrollTop));
  let scrollLeft = $state(0);

  // 편집으로 쪽 수가 바뀌면 여기서 다시 받은 쪽 정보를 쓴다(탭의 쪽 정보는 위쪽 소유라 고치지 않는다).
  const knownPages = (): PageBox[] | null => (tab.pages && EDITED_PAGES.get(tab.pages)) ?? null;
  let livePages = $state.raw<PageBox[] | null>(untrack(knownPages));
  const pages = $derived<PageBox[]>(livePages ?? tab.pages ?? []);
  function gotPages(now: PageBox[]): void {
    livePages = now;
    if (tab.pages) EDITED_PAGES.set(tab.pages, now);
  }
  // 탭의 쪽 정보가 새로 오거나 비면(받은 원본으로 되돌려 다시 열 때) 편집으로 받아 둔 쪽 정보는 버린다.
  $effect(() => {
    livePages = knownPages();
  });
  // 사용자가 정한 확대(null이면 창 너비에 맞춘 기본 확대를 따라간다). 탭에는 쓰지 않고 onview로 알린다(탭은 위쪽 소유).
  let userZoom = $state<number | null>(untrack(() => tab.view.zoom));
  const zoom = $derived(userZoom ?? (pages.length > 0 && vw > 0 ? defaultZoom(pages[0], vw) : 1));
  // 보기 방식(한 쪽·두 쪽·모두 보기): 확대와 창 너비의 비로 저절로 정해진다(단추 없음). 탭에는 따로 두지 않는다 —
  // 확대(`tab.view.zoom`)가 탭마다 기억되므로 탭으로 돌아오면 같은 확대에서 같은 방식이 다시 정해진다.
  let mode = $state<ViewMode>('single');
  /** 모두 보기에 들어서기 직전의 한 쪽 보기 확대(쪽을 눌러 돌아올 때 되돌린다). 없으면 창에 맞춘다. */
  let lastSingleZoom: number | null = null;
  const layout = $derived(layoutPages(pages, zoom, vw, mode));
  const ratio = $derived(fitRatio(pages, zoom, vw));
  const range = $derived(vw > 0 && vh > 0 ? visibleRange(layout.slots, scrollTop, vh, 1) : null);
  const positions = $derived(range ? Array.from({ length: range.last - range.first + 1 }, (_, i) => range.first + i) : []);
  const wantKey = $derived(range ? wantOrder(layout.slots, range.first, range.last, scrollTop, vh).join(',') : '');
  const curIndex = $derived(vw > 0 && vh > 0 ? currentPage(layout.slots, scrollTop, vh) : 0);
  /** 덧그림·누르기가 쓰는 쪽 자리(스크롤 내용 좌표). */
  const places = $derived<PagePlace[]>(placesFrom(layout.slots, zoom));
  const curNumber = $derived((pages[curIndex]?.index === curIndex ? pages[curIndex] : pages.find((p) => p.index === curIndex))?.pageNumber ?? curIndex + 1);

  // ---- 기록 부채(M3g) ----
  /** 겹친 종이를 놓을 지금 쪽 상자. 부채가 펼쳐져 있거나 지난 모습이 없으면 null. */
  const stackPlace = $derived(mode === 'single' && historyCount > 0 && !fan?.open ? (places.find((p) => p.page === curIndex) ?? null) : null);
  /** 겹친 종이가 쪽 밖으로 삐져나오는 여유(쪽 폭 비율). 이 밖은 잘라 스크롤 폭을 늘리지 않는다. */
  const STACK_ROOM = 0.25;
  /** 바뀐 곳 빛 띠: 펼친 부채에서 고른 모습의 견주기 답이 지금 수정 번호와 같을 때만. 보이는 쪽 것만. */
  const markDiff = $derived.by(() => {
    const d = fan?.open ? (fan.selected === fan.diff?.version ? fan.diff : null) : changes?.docId === tab.docId ? changes.diff : null;
    if (!d) return null;
    // 지금 수정 번호: 편집 세션이 아는 것과 탭 상태가 아는 것 가운데 새것(편집 세션은 첫 편집 전까지 0이다).
    const st = tab.status;
    const now = Math.max(editor?.revision ?? -1, st.state === 'ready' ? st.revision : -1);
    if (now >= 0 && (fan?.open ? d.revision !== now : d.revision < now)) return null;
    return d;
  });
  // 바뀐 곳 보기에서 옮겨 간 곳이 보이게 굴린다.
  $effect(() => {
    const m = changes?.docId === tab.docId ? changes.current : null;
    if (!m) return;
    untrack(() => {
      const pl = places.find((p) => p.page === m.page);
      if (!pl || !scroller) return;
      dropPicks();
      const next = scrollToReveal(scroller.scrollTop, vh, pl.top + m.y * pl.scale, m.height * pl.scale, BOTTOM_PAD);
      if (next === null) return;
      scroller.scrollTop = next;
      scrollTop = scroller.scrollTop;
    });
  });
  const visiblePlaces = $derived(positions.map((pos) => places[pos]).filter((p) => p !== undefined));

  /** 보기 방식을 바꾼다. */
  function setMode(next: ViewMode): void {
    if (next === mode) return;
    mode = next;
  }
  $effect(() => {
    const r = ratio;
    const user = userZoom;
    const z = zoom;
    untrack(() => {
      // 창에 맞춘 기본 확대를 따라가는 중이면 늘 한 쪽 보기(기본 확대는 쪽 너비가 창의 56%라서 원래 한 쪽이다).
      const next = user === null ? 'single' : nextMode(mode, r);
      if (next === 'grid' && mode !== 'grid' && lastSingleZoom === null) lastSingleZoom = z;
      if (mode === 'single' && next === 'single') lastSingleZoom = z;
      setMode(next);
    });
  });

  // 문서 글꼴을 쪽 그림이 오기 전에 읽기 시작한다(종이가 뜨는 때. 이미 읽혔으면 아무 일도 없다).
  preloadDocFonts();

  // ---- 쪽 그림 ----
  let queue = $state.raw<RenderQueue | null>(null);
  let version = $state(0); // 그림이 도착하거나 빠질 때마다 올려 화면이 다시 읽게 한다
  let errors = $state<Record<number, true>>({});
  let introPage = $state<number | null>(null);
  let introShown = false;
  // 문서 보기가 처음 나타났을 때 이미 자리 잡은 쪽들(종이가 한 번 떠오른다). 스크롤로 들어오는 쪽은 넣지 않는다.
  let risePages = $state<number[]>([]);
  let riseDone = false;
  let riseTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const docId = tab.docId;
    const be = backend;
    errors = {};
    introShown = false;
    introPage = null;
    risePages = [];
    riseDone = false;
    let introTimer: ReturnType<typeof setTimeout> | undefined;
    const q = new RenderQueue(
      (page) => be.pageSvg(docId, page),
      (page, node) => {
        version++;
        if (errors[page]) errors = Object.fromEntries(Object.entries(errors).filter(([p]) => Number(p) !== page));
        onpagesvg?.(node);
        if (!introShown) {
          introShown = true;
          introPage = page;
          introTimer = setTimeout(() => (introPage = null), 600);
        }
      },
      (page, e) => {
        // 고침으로 없어진 쪽이다: 쪽 목록이 오면 자리도 없어진다.
        if (e.code !== 'PAGE_OUT_OF_RANGE') errors = { ...errors, [page]: true };
        onpageerror?.(e.code);
      },
      (page, rev) => editor?.setPaperRevision(page, rev),
    );
    queue = q;
    return () => {
      clearTimeout(introTimer);
      clearTimeout(riseTimer);
      q.dispose();
      queue = null;
    };
  });

  // ---- 편집 ----
  // 편집할 수 있는 준비된 문서에서만 세션을 만든다. 글쇠·숨은 입력칸은 T16이 붙인다.
  const editable = $derived(tab.status.state === 'ready' && tab.status.editable.editable);
  /** 파일을 확인하거나 다시 읽는 동안에는 글을 받지 않는다. */
  const held = $derived(!!tab.reloading || !!tab.asking);
  let editor = $state.raw<EditorSession | null>(null);
  /** 이 탭의 그림 고르기(편집 세션과 함께 생기고 내려간다). */
  let pictures = $state.raw<PictureSession | null>(null);
  /** 이 탭의 표 목록과 칸 선택(편집 세션과 함께 생기고 내려간다). */
  let tables = $state.raw<TableSession | null>(null);
  /** 이 탭의 용지와 여백(편집 세션과 함께 생기고 내려간다). */
  let setups = $state.raw<PageSetupSession | null>(null);
  let editFocused = $state(false);
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

  $effect(() => {
    if (!editable) return;
    const docId = tab.docId;
    const be = backend;
    let pagesAsked = 0;
    /**
     * 용지가 바뀌었다: 쪽 정보와 커서 네모를 모두 받은 뒤 한 번에 놓고, 보던 자리가 그대로이게 스크롤을 맞춘다. 끝나기 전에 또
     * 바뀌면 처음 자리를 지킨다. 그사이 글을 쳤으면(`typed`) 끝난 뒤 커서를 따라간다.
     */
    const keepPlace = async (ready: Promise<void>, typed: boolean) => {
      const ask = ++pagesAsked;
      untrack(() => (staying ??= { spot: spotOf(layout.slots, caretNow(), scroller?.scrollTop ?? 0, vh), typed: false }));
      if (staying && typed) staying.typed = true;
      const [info] = await Promise.all([be.docPages(docId).catch(() => null), ready]);
      if (ask !== pagesAsked) return;
      if (editor === s && info) gotPages(info.pages);
      await tick();
      if (ask !== pagesAsked) return;
      const was = staying;
      staying = null;
      if (editor !== s || !was) return;
      if (was.typed) return revealCaret();
      const top = was.spot && topOf(was.spot, layout.slots, caretNow(), vh);
      if (scroller && top !== null && Math.abs(top - scroller.scrollTop) >= 0.5) {
        scroller.scrollTop = top;
        scrollTop = settledTop = scroller.scrollTop;
      }
    };
    const s = new EditorSession(be, docId, (rev, pageCount, edited, stay) => {
      queue?.invalidateAll(rev);
      onPageCount?.(pageCount);
      pg.revised(pageCount);
      if (stay || staying) void jobs.track(keepPlace(stay ?? Promise.resolve(), !stay), true);
      else if (pageCount !== untrack(() => pages.length)) {
        const ask = ++pagesAsked;
        void jobs.track(
          be.docPages(docId).then(
            (info) => {
              if (ask === pagesAsked && editor === s) gotPages(info.pages);
            },
            () => {},
          ),
          true,
        );
      }
      onrevision?.(rev);
      if (edited) onEdited?.(rev);
    }, undefined, (e) => onEditRejected?.(e));
    s.revision = untrack(() => revision?.() ?? 0);
    ({ blocks: s.blocks, lists: s.lists, breaks: s.breaks, format: s.formats } = untrack(() => docCaps(tab.format)));
    s.onNote = (m) => {
      // 만들기가 거절돼 막 나왔다: Esc로 나온 것처럼 보던 곳도 되돌린다.
      if (zoneSpot && !s.zone) void backTo(zoneSpot, s);
      say(keysFor(m, isMac), m === PAGE_BREAK_TEXT.movedUp || m === NOTE_TEXT.dropped || m === ENDNOTE_TEXT.dropped);
    };
    editor = s;
    const pg = new PageSetupSession(be, docId, s, say, (e) => {
      // 보기만으로 바뀌었을 수 있다: 위쪽이 탭 상태를 다시 묻는다.
      if (e.code === 'NOT_EDITABLE') onEditRejected?.(e);
    });
    setups = pg;
    const ps = new PictureSession(be, docId, docCaps(tab.format).pictureLooks ? 'all' : docCaps(tab.format).pictureSize ? 'size' : 'drop');
    pictures = ps;
    const ts = new TableSession(be, docId);
    tables = ts;
    s.onShift = (shift) => {
      ps.shift(shift);
      ts.shift(shift);
    };
    s.onSent = (cmds, r) => ts.follow(cmds, r);
    s.onTurned = () => {
      ps.forget();
      ts.forget();
    };
    // 처음 커서는 문서 처음. 세션 상태를 읽으므로 이 효과가 그것에 매이지 않게 한다.
    untrack(() => s.dispatch({ kind: 'move', motion: 'docStart', extend: false }));
    return () => {
      ps.select(null);
      if (pictures === ps) pictures = null;
      ts.clear();
      if (tables === ts) tables = null;
      if (setups === pg) setups = null;
      setupOpen = false;
      staying = null;
      s.dispose();
      if (editor === s) editor = null;
    };
  });

  // ---- 그림 ----
  // 보이는 쪽이 바뀌거나 문서가 고쳐지면(수정 번호) 그 둘레 쪽의 그림 목록을 묻는다.
  $effect(() => {
    const ps = pictures;
    const ed = editor;
    if (!ps || !ed || !range || mode === 'grid') return;
    const rev = ed.revision;
    const visible: number[] = [];
    for (let pos = range.first; pos <= range.last; pos++) {
      const idx = layout.slots[pos]?.index;
      if (idx !== undefined) visible.push(idx);
    }
    untrack(() => ps.want(visible, rev));
  });

  // 커서가 글상자 안이면 그 상자의 테와 손잡이를 보인다.
  $effect(() => {
    const c = editor?.caret;
    const at = c?.zone === 'textBox' ? (editor?.boxAt ?? null) : null;
    const ps = pictures;
    untrack(() => {
      if (ps && !(at && ps.inside ? samePicRef(at, ps.inside) : at === ps.inside)) ps.inside = at;
    });
  });

  // ---- 표 ----
  // 그림과 같이: 보이는 쪽이 바뀌거나 문서가 고쳐지면 그 둘레 쪽의 표 목록을 묻는다.
  $effect(() => {
    const ts = tables;
    const ed = editor;
    if (!ts || !ed || !range || mode === 'grid') return;
    const rev = ed.revision;
    const visible: number[] = [];
    for (let pos = range.first; pos <= range.last; pos++) {
      const idx = layout.slots[pos]?.index;
      if (idx !== undefined) visible.push(idx);
    }
    untrack(() => ts.want(visible, rev));
  });

  /** 표 갈래가 쓰는 것(편집 세션·표 세션과 알림 고리). */
  const tableHost = $derived<TableHost | null>(
    editor && tables
      ? {
          editor,
          tables,
          say,
          rejected: (e) => onEditRejected?.(e),
          openBar: (t) => onopenbar?.(t),
          openList: (g) => ontablelist?.(g),
        }
      : null,
  );
  /** 칸의 복사·붙여넣기(편집면이 쓴다). */
  const cellClipboard = $derived(tableHost ? new CellClipboard(tableHost, backend, tab.docId) : null);
  const TABLE_LABELS = { chosen: announceText.selected, cleared: announceText.selectionCleared };

  /** 입력 막대의 표 명령(`/표 3x4` 따위). 실행했으면 true. 편집할 수 없으면 false. */
  export async function runTableCommand(name: string, arg: string): Promise<boolean> {
    const h = tableHost;
    if (h && mode === 'grid' && parseTableCmdParts(name, arg) !== null) {
      say(TABLE_TEXT.grid);
      return false;
    }
    return h ? jobs.track(runBar(h, name, arg)) : false;
  }

  let tableTool = $state<ReturnType<typeof ContextTool>>();
  /** 표 도구의 둘째 줄(배경·테두리). 다룰 표나 칸 선택이 바뀌면 첫 줄로. */
  let tableOpen = $state<ToolRow>('main');
  const tableTarget = $derived(tables && editor ? toolTarget(tables, editor.zoneKind && !editor.inCell ? null : (editor.caret?.pos ?? null)) : null);
  const tableTargetKey = $derived(tableTarget ? JSON.stringify([tableTarget.table.at, tableTarget.selection?.range ?? null]) : '');
  $effect(() => {
    void tableTargetKey;
    untrack(() => (tableOpen = 'main'));
  });
  /** 도구 띠의 닻: 표 네모(쪽 넘는 표는 칸 선택의 닻 칸이나 커서 칸이 실린 쪽 조각). 화면 밖이면 null. */
  const tableAnchor = $derived.by(() => {
    const tgt = tableTarget;
    const ts = tables;
    if (!tgt || !ts) return null;
    const caret = editor?.caret?.pos ?? null;
    const at = tgt.selection ? ts.anchor : caret ? (ts.cellOf(caret)?.at ?? null) : null;
    const part = toolAnchorPart(ts, tgt.table.at, at);
    const box = part ? picBox(places, { page: part.page, x: part.x, y: part.y, width: part.w, height: part.h }) : null;
    if (!box) return null;
    const v = viewRect;
    const seen = box.left < v.left + v.width && box.left + box.width > v.left && box.top < v.top + v.height && box.top + box.height > v.top;
    return seen ? box : null;
  });
  const tableToolShown = $derived.by(
    () =>
      docCaps(tab.format).tables &&
      tableAnchor !== null &&
      toolVisible({
        picture: !!pictures?.selected,
        textSel: !!editor?.hasSelection,
        typing,
        dragging,
        suspended: toolSuspended || menuOpen,
        target: tableTarget !== null,
      }),
  );
  const tableToolItems = $derived(
    tableTarget
      ? tableTools({ table: tableTarget.table, selection: tableTarget.selection, caret: editor?.caret?.pos ?? null, open: tableOpen, plain: docCaps(tab.format).tableLooks ? undefined : { lines: docCaps(tab.format).columnAlign, drop: docCaps(tab.format).tableMake } })
      : { items: [], sub: [] },
  );

  /** 손잡이를 보일 표의 쪽 조각들: 다룰 수 있는 표가 있고 글을 치거나 그림을 고르지 않은 때. */
  const tableGrips = $derived.by(() =>
    docCaps(tab.format).tableLooks && tableTarget && tables && !tableTarget.table.locked && !tableTarget.table.inBox && !typing && !pictures?.selected && !editor?.hasSelection ? tables.byRef(tableTarget.table.at) : [],
  );
  const gripTables = (): Listed => ({ revision: tables?.revision ?? -1, items: tables?.items ?? new Map() });

  function onTablePick(id: string) {
    const h = tableHost;
    if (!h || id === 'locked') return;
    const a = pickTableTool(id);
    if ('open' in a) tableOpen = tableOpen === a.open ? 'main' : a.open;
    else {
      tableOpen = 'main';
      if ('write' in a) h.openBar?.(captionBar(tableTarget?.table.caption));
      else if ('bar' in a) h.openBar?.(a.bar);
      else void jobs.track(runTable(h, a));
    }
  }

  /** 도구 띠를 둘 보이는 영역(스크롤 내용 px). */
  const viewRect = $derived({ left: scrollLeft, top: scrollTop, width: vw, height: vh });

  const DOC_START: TextPos = { section: 0, para: 0, offset: 0, cell: [] };

  /**
   * 그림을 넣는다(`picture/lateInsert.ts`: 줄은 붙들지 않는다). `spot`은 붙인 때의 제 차례에 넣을 자리를 정한다.
   */
  function insertSrc(ed: EditorSession, src: PictureSource, spot: (here: TextPos | null) => Promise<TextPos | null>): Promise<void> {
    const session = pictures;
    const host = {
      say,
      shown: () => editor === ed,
      select: (p: Parameters<PictureSession['select']>[0]) => void session?.select(p),
    };
    surface?.commitComposition(true);
    dropPicks();
    return insertLate(host, ed, backend, tab.docId, src, spot, quitting.signal);
  }

  /** 내려갔다: 그림을 넣을 편집 세션이 없다. */
  export function gone(): boolean {
    return editor === null;
  }

  /** 넣을 수 없는 때(내려갔거나 모두 보기) 받은 그림은 까닭을 알리고 놓는다. */
  function turnAway(src: PictureSource): void {
    if (!Array.isArray(src)) src.done();
    say(editor ? PICTURE_GRID_TEXT : PICTURE_CLOSED_TEXT);
  }

  /** 모두 보기인가. 커서가 보이지 않으니 막대의 모양 명령과 기호를 받지 않는다. */
  export function inGrid(): boolean { return mode === 'grid'; }

  /** 지금 사진을 받지 못하는 까닭(모두 보기). */
  export function refuses(): string | null { return mode === 'grid' ? PICTURE_GRID_TEXT : null; }

  /** 창 좌표(논리 px)의 점에 그림을 넣는다: 그 점의 글 자리(못 찾으면 커서 자리)에 차례로. */
  export function dropAt(clientX: number, clientY: number, src: PictureSource): Promise<void> {
    return jobs.trackPicture(dropHere(clientX, clientY, src));
  }
  async function dropHere(clientX: number, clientY: number, src: PictureSource): Promise<void> {
    const ed = editor;
    if (!ed || !scroller || mode === 'grid') return turnAway(src);
    const r = scroller.getBoundingClientRect();
    const p = toPage(places, clientX - r.left + scroller.scrollLeft, clientY - r.top + scroller.scrollTop);
    await insertSrc(ed, src, async (here) => {
      const hit = p ? await ed.peek(p.page, p.x, p.y) : null;
      const inside = hit?.zone ?? (hit?.shut && 'endnote');
      if (inside && inside !== 'textBox') return refused(inside);
      if (ed.zoneKind && !inside) {
        // 위아래 여백에 놓았으면 머리말에 넣으려는 것이다(핵심부는 거기서도 가까운 본문을 답한다). 본문의 글 위에 놓았으면 나와서 거기에 넣는다.
        const margin = p && isMargin(ed.zoneKind) ? zones?.at(p.page, p.y) : null;
        if (!hit && ed.zoneKind === 'textBox') return here;
        if (ed.zoneKind !== 'textBox' && (!hit || (margin && !onLine(hit, p!.page, p!.y)))) return refused(ed.zoneKind);
        void ed.leaveZone();
      } else if (ed.zoneKind && ed.zoneKind !== 'textBox') void ed.leaveZone(); // 머리말을 고치다 글상자 위에 놓았다.
      return hit?.pos ?? here ?? DOC_START;
    });
  }

  function refused(zone: Exclude<CaretZone, 'textBox'>): null {
    say(noObjectsIn(zone, 'picture'));
    return null;
  }

  /** 그림을 고르는 동안 다른 탭에 다녀와도 넣을 수 있게 커서 자리를 적어 둔다. */
  export function holdCaret(): HeldCaret | null {
    return editor?.caret ? { pos: editor.caret.pos, revision: editor.revision, load: tab.load ?? 0 } : null;
  }

  /** 커서 자리에 그림을 넣는다(붙여 넣기·/그림). `held`가 있으면 그 자리에 넣고, 그 뒤로 문서가 바뀌었으면 넣지 않는다. */
  export function insertAtCaret(src: PictureSource, held?: HeldCaret | null): Promise<void> {
    return jobs.trackPicture(insertHere(src, held));
  }
  async function insertHere(src: PictureSource, held?: HeldCaret | null): Promise<void> {
    const ed = editor;
    if (!ed || mode === 'grid') return turnAway(src);
    await insertSrc(ed, src, async (here) => {
      if (held && (held.revision !== ed.revision || held.load !== (tab.load ?? 0))) {
        say(PICTURE_LOST_TEXT);
        return null;
      }
      return ed.zoneKind && ed.zoneKind !== 'textBox' ? refused(ed.zoneKind) : (held?.pos ?? here ?? DOC_START);
    });
  }

  /** 웹 끌어 놓기(개발 길): 종이 위에 놓은 파일 가운데 그림 후보가 있으면 받는다. 앱에서는 Rust가 받아 이 사건이 오지 않는다. */
  function ondragover(e: DragEvent) {
    if (!e.dataTransfer?.types?.includes('Files')) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = editor && mode !== 'grid' ? 'copy' : 'none';
  }

  function ondrop(e: DragEvent) {
    const files = [...(e.dataTransfer?.files ?? [])];
    if (!files.some((f) => isPictureCandidate(f.name, f.type))) return;
    e.preventDefault();
    if (mode === 'grid') return;
    const g = pictureGate(tab);
    if ('notice' in g) return void say(g.notice);
    void dropAt(e.clientX, e.clientY, files);
  }

  /** 커서 자리에서 쪽을 나눈다(막대 `/쪽나누기`. 글쇠와 같은 길). 나눴으면 true. 모두 보기·편집할 수 없는 문서면 false. */
  export async function pageBreak(): Promise<boolean> {
    if (mode === 'grid') {
      say(PAGE_BREAK_TEXT.grid);
      return false;
    }
    surface?.commitComposition(true);
    dropPicks();
    return (await editor?.pageBreak()) ?? false;
  }

  /** 한자로 바꿀 글(막대 `/한자`, F9). 바꿀 수 없으면 그 까닭. 초점은 있던 곳에 둔다. */
  export async function hanjaSpot(): Promise<Exclude<Awaited<ReturnType<EditorSession['wordSpot']>>, 'many' | null> | string> {
    if (mode === 'grid') return HANJA_TEXT.grid;
    commitHere();
    if (pickedCells() || pictures?.selected) return HANJA_TEXT.pick;
    const r = (await editor?.wordSpot()) ?? null;
    return r === 'many' ? HANJA_TEXT.many : (r ?? HANJA_TEXT.noWord);
  }

  /** 고칠 수 있는 그림을 골라 둔 동안인가(명령 목록에 자르기와 돌리기, 뒤집기를 보인다). */
  export function pickedPicture(): boolean {
    return !pictures?.plain && !!pictures?.selected?.shape && !pictures.selected.locked;
  }

  /** 고른 그림을 자르거나 돌리거나 뒤집는다(막대 `/그림 자르기`, `/그림 돌리기`, `/그림 뒤집기`). 자르기에 `arg`가 없으면 테를 끌어 자르게 한다. 했으면 true. */
  export async function pictureShape(what: 'crop' | 'turn' | 'flip', arg: string): Promise<boolean> {
    const refuse = (why: string) => {
      say(why);
      return false;
    };
    if (mode === 'grid') return refuse(SHAPE_TEXT.grid);
    const [ed, it] = [editor, pictures?.selected];
    if (!ed || !it?.shape) return refuse(SHAPE_TEXT.pick);
    if (it.locked) return refuse(SHAPE_TEXT.locked);
    if (what === 'flip') {
      const way = parseFlip(arg);
      if (typeof way !== 'string') return refuse(way.error);
      const done = way === 'none' ? await pictures!.setShape(ed, { flip: { horz: false, vert: false } }) : await pictures!.flip(ed, way);
      if (done === 'same') say(SHAPE_TEXT.unchanged, true);
      return done !== 'failed';
    }
    let change: { crop?: PicCrop; angle?: number };
    if (what === 'turn') {
      const angle = parseTurn(arg, pictures!.angle);
      if (typeof angle !== 'number') return refuse(angle.error);
      change = { angle };
    } else {
      if (!it.shape.crop) return refuse(SHAPE_TEXT.unknown);
      if (arg.trim() === '') {
        if (noCrop(it)) return refuse(SHAPE_TEXT.tilted);
        pictures!.crop(true);
        surface?.focusInput();
        return true;
      }
      const crop = parseCrop(arg, it.shape.crop);
      if ('error' in crop) return refuse(crop.error);
      if (tooSmall(it, crop)) return refuse(SHAPE_TEXT.small);
      change = { crop };
    }
    const done = await pictures!.setShape(ed, change);
    if (done === 'same') say(SHAPE_TEXT.unchanged, true);
    return done === 'small' ? refuse(SHAPE_TEXT.small) : done !== 'failed';
  }

  /** 캡션을 달 것: 고른 그림, 없으면 커서나 고른 칸이 든 표. */
  const captionOf = () => (pictures?.selected ? { picture: pictures.selected } : tableTarget ? { table: tableTarget.table } : null);

  /** 막대에 채울 `/캡션`: 지금 글이 있으면 이어서 고치게 한다. */
  export function captionText(): string {
    const on = captionOf();
    return captionBar(on?.picture?.caption ?? on?.table?.caption);
  }

  /** 고른 그림이나 커서가 든 표의 캡션을 달고 고치고 없앤다(막대 `/캡션`). 했으면 true. */
  export async function caption(arg: string): Promise<boolean> {
    const refuse = (why: string) => {
      say(why);
      return false;
    };
    if (mode === 'grid') return refuse(CAPTION_TEXT.grid);
    const set = parseCaption(arg);
    if (set && 'error' in set) return refuse(set.error);
    const [ed, on] = [editor, captionOf()];
    if (!ed || !on) return refuse(CAPTION_TEXT.pick);
    if (on.table?.inBox) return refuse(BOX_TEXT.tableSeat);
    if (on.table) return tableHost && !on.table.locked ? jobs.track(runTable(tableHost, { name: '캡션', caption: set })) : refuse(CAPTION_TEXT.locked);
    const it = on.picture;
    const why = it.box ? CAPTION_TEXT.box : it.inBox ? BOX_TEXT.pictureSeat : it.locked ? CAPTION_TEXT.locked : noCaption(set, it.caption);
    if (why) return refuse(why);
    const text = captionSay(set, it.caption);
    if ((await pictures!.setCaption(ed, set)) === 'failed') return false;
    say(text, true);
    return true;
  }

  /** 커서 자리에 차례를 넣거나 있는 차례를 새로 고친다(막대 `/차례`). 했으면 true. */
  export async function toc(arg: string): Promise<boolean> {
    const refuse = (why: string) => {
      say(why);
      return false;
    };
    if (mode === 'grid') return refuse(TOC_TEXT.grid);
    const want = parseToc(arg);
    if (!want) return refuse(TOC_TEXT.unreadable);
    commitHere();
    dropPicks();
    const ed = editor;
    await ed?.idle();
    const at = ed?.caret?.pos;
    if (!ed || !at) return false;
    if (at.cell.length > 0 && !want.refresh) return refuse(TOC_TEXT.outside);
    const was = ed.revision;
    // 칸이나 머리말에 있어도 있는 차례는 고칠 수 있다. 커서는 그 자리에 남는다.
    const { result: r, error } = await ed.tryBatch([{ kind: 'MakeToc', at, ...want }]);
    if (error) {
      const why = tab.format === 'md' ? mdRefusal(error.code) : null;
      if (why) say(why);
      else ed.tell(error);
    }
    if (!r) return false;
    say(tocSaid(tab.format, want, r.revision === was), true);
    return true;
  }

  /** 새 글상자의 크기: 60mm × 25mm. */
  const NEW_BOX = { width: 17_008, height: 7_087 };

  /**
   * 커서 자리에 글상자를 넣고 그 안에 커서를 둔다(막대 `/글상자`). 그림처럼 글자처럼 놓는다. 했으면 true. 이미 글상자 안이면 새로 넣지 않고
   * 그 상자를 고른다(글쇠로 크기와 놓는 법에 닿는 길). 넣을 수 없는 자리면 까닭을 말한다. `arg`가 있으면(`선 점선`·`배경 노랑`) 넣지 않고, 고르거나
   * 글을 쓰고 있는 글상자의 선이나 배경을 바꾼다.
   */
  export async function textBox(arg = ''): Promise<boolean> {
    if (mode === 'grid') {
      say(BOX_MAKE_TEXT.grid);
      return false;
    }
    const ed = editor;
    if (!ed) return false;
    surface?.commitComposition(true);
    const look = parseBoxLook(arg);
    const here = pictures?.shown;
    if (look) {
      const why = 'error' in look ? look.error : !here?.box ? BOX_LOOK_TEXT.pick : here.locked ? BOX_LOOK_TEXT.locked : null;
      if (why || 'error' in look) {
        say(why ?? '');
        return false;
      }
      const done = await pictures!.setLook(ed, look);
      if (done === 'same') say(BOX_LOOK_TEXT.unchanged, true);
      return done !== 'failed';
    }
    if (here?.box && ed.zoneKind === 'textBox') {
      pictures?.select(here.at);
      return true;
    }
    dropPicks();
    let why: string | null = null;
    const r = await ed.insertLate(() => {
      const at = ed.caret?.pos ?? DOC_START;
      why = ed.zoneKind ? refusedIn(ed.zoneKind, 'textBox') : null;
      return why ? [] : [{ kind: 'InsertBox', at, ...NEW_BOX, placement: 'inline' }];
    }, () => false);
    if (why) say(why);
    if (!r) return false;
    say(BOX_MAKE_TEXT.made, true);
    return true;
  }

  /** 복사한 글을 서식까지 붙인다(막대 `/서식까지 붙이기`. 글쇠와 같은 길). 맡았으면 true. 모두 보기·편집할 수 없는 문서면 false. */
  export function pasteRich(): boolean {
    if (mode === 'grid') {
      say(RICH_TEXT.grid);
      return false;
    }
    if (!surface) return false;
    surface.pasteRich();
    return true;
  }

  // ---- 쪽 번호(N2) ----
  /** 열린 쪽 번호 판: 누른 쪽과 쪽 좌표. 연 편집 세션이 내려가거나 모두 보기로 가면 보이지 않는다. */
  let numberTool = $state.raw<{ editor: EditorSession; page: number; x: number; y: number } | null>(null);
  const boxOf = (page: number) => pages.find((p) => p.index === page);
  const footer = $derived(
    docCaps(tab.format).format
      ? {
          has: (page: number, y: number) => y > (boxOf(page)?.footerTop ?? Infinity),
          open: (page: number, x: number, y: number) => void jobs.track(openNumberTool(page, x, y)),
        }
      : null,
  );
  const numberAnchor = $derived.by(() => {
    const n = numberTool;
    const p = n && n.editor === editor ? places.find((q) => q.page === n.page) : undefined;
    const b = n && boxOf(n.page);
    if (!n || !p || !b) return null;
    // 누른 점이 아니라 아래 여백 전체를 비켜 선다: 넣은 번호가 판에 가리지 않는다.
    const top = Math.min(b.footerTop ?? n.y, n.y);
    return { left: p.left + n.x * p.scale, top: p.top + top * p.scale, width: 0, height: (b.height - top) * p.scale };
  });

  /** 두 번 누르기가 앞선 한 번 누르기를 덮을 때마다 오른다. */
  let numberTurn = 0;
  /** 종이를 누르거나 다른 탭으로 갈 때마다 오른다: 그 앞에 누른 판은 답이 늦게 와도 띄우지 않는다. */
  let presses = 0;
  /** 아직 끝나지 않은 한 번 누르기의 물음(`docHit`)들. 답은 마지막 것이다. */
  let numberAsks: Promise<Caret | null> = Promise.resolve(null);

  /** 그 높이에 `at`의 글줄이 있는가(본문이 여백까지 넘친 쪽). 핵심부는 글이 없는 여백을 물어도 가까운 본문을 답한다. */
  const onLine = ({ rect }: Caret, page: number, y: number): boolean => !!rect && rect.page === page && y >= rect.y && y <= rect.y + rect.height;

  /** 아래 여백을 눌렀다: 판을 연다. 본문이 여백까지 넘친 쪽의 글이나 여백에 놓인 글상자를 눌렀으면 커서를 놓는다. */
  async function openNumberTool(page: number, x: number, y: number): Promise<void> {
    const ed = editor;
    if (!ed) return;
    const turn = numberTurn;
    const at = presses;
    let last: Caret | null = null;
    const ask = ed.pressTurn(page, x, y, (hit) => {
      last = hit;
      // 그사이 두 번 누르기로 머리말·꼬리말에 들어갔으면 이 누름은 덮였다. 다른 탭에 갔으면(그새 돌아왔어도) 커서만 놓는다.
      if (ed !== editor || turn !== numberTurn) return;
      if ((hit && onLine(hit, page, y)) || hit?.zone === 'textBox') ed.dispatch({ kind: 'place', page, x, y, extend: false });
      else if (at === presses) numberTool = { editor: ed, page, x, y };
    });
    numberAsks = Promise.all([numberAsks, ask]).then(() => last);
    await ask;
  }

  /**
   * 지금 쪽의 아래 여백에 쪽 번호 판을 연다(막대 `/쪽번호`). 열었으면 true. 모두 보기·편집할 수 없는 문서면 false.
   * 머리말·꼬리말 안이면 판 대신 커서 자리에 쪽 번호를 넣고, 각주나 미주, 글상자 안이면 까닭을 말한다.
   */
  export function pageNumber(): boolean | Promise<boolean> {
    if (mode === 'grid') {
      say(PAGE_NUMBER_TEXT.grid);
      return false;
    }
    const inside = inZone();
    if (isMargin(inside)) return zoneTool('page');
    if (inside) {
      say((inside === 'footnote' ? NOTE_TEXT : inside === 'endnote' ? ENDNOTE_TEXT : BOX_TEXT).pageNumber);
      return false;
    }
    const b = boxOf(curIndex);
    if (!editor || !b) return false;
    surface?.commitComposition(true);
    numberTool = { editor, page: b.index, x: b.width / 2, y: ((b.footerTop ?? b.height) + b.height) / 2 };
    // 고른 것이 바로 보이게 종이 끝이 입력 막대 위로 오도록 내린다.
    const pl = places.find((q) => q.page === b.index);
    const next =
      pl && scroller ? scrollToReveal(scroller.scrollTop, vh, pl.top + numberTool.y * pl.scale, (b.height - numberTool.y) * pl.scale, BOTTOM_PAD) : null;
    if (scroller && next !== null) {
      scroller.scrollTop = next;
      scrollTop = scroller.scrollTop;
    }
    return true;
  }

  function closeNumberTool(refocus: boolean): void {
    numberTool = null;
    if (refocus) surface?.focusInput();
  }

  // ---- 머리말·꼬리말에 들어가 고치기(N5) ----
  const zone = $derived(editor?.zone ?? null);
  /** 커서가 든 머리말·꼬리말·각주·미주·글상자. 거기서 안 되는 명령을 끄거나 까닭을 말하는 데 쓴다. */
  export function inZone(): CaretZone | null { return editor?.zoneKind ?? null; }
  /** 들어오기 전에 보던 곳(Esc가 되돌린다). */
  let zoneSpot: Spot | null = null;
  $effect(() => {
    if (!zone) zoneSpot = null;
  });
  /** 여백을 아는 쪽에서만 들어간다(md·odt는 여백 자리를 보내지 않는다). */
  const zones = $derived(
    docCaps(tab.format).format
      ? {
          at: (page: number, y: number): MarginKind | null => {
            const b = boxOf(page);
            return y < (b?.headerBottom ?? 0) ? 'header' : y > (b?.footerTop ?? Infinity) ? 'footer' : null;
          },
          enter: (page: number, which: MarginKind, x: number, y: number) => void enterZone(page, which, { x, y }),
        }
      : null,
  );

  /** `page`쪽의 머리말·꼬리말에 들어간다(없으면 만들기 전 모습으로 선다). 들어갈 수 없으면 알리고 false. 떠 있던 판과 고르기는 걷는다. */
  async function enterZone(page: number, which: MarginKind, at?: { x: number; y: number }): Promise<boolean> {
    const ed = editor;
    if (!ed) return false;
    numberTurn++;
    numberTool = null;
    if (setupOpen) closeSetupTool(false);
    dropPicks();
    surface?.commitComposition(true);
    surface?.focusInput();
    const spot = isMargin(inZone()) ? zoneSpot : spotOf(layout.slots, caretNow(), scroller?.scrollTop ?? 0, vh);
    const r = await ed.enterZone(page, which, at, numberAsks);
    if (ed !== editor || r === 'box') return false;
    const ok = r === 'in' || r === 'draft';
    if (ok) zoneSpot = spot;
    else say(ZONE_TEXT[r](which));
    return ok;
  }

  /** 지금 보는 쪽의 머리말·꼬리말에 들어간다(막대 `/머리말`·`/꼬리말`). 모두 보기·편집할 수 없는 문서면 false. */
  export async function enterMargin(which: MarginKind): Promise<boolean> {
    if (mode === 'grid') {
      say(ZONE_TEXT.grid);
      return false;
    }
    const b = boxOf(curIndex);
    return b ? enterZone(b.index, which) : false;
  }

  /** Esc: 머리말·꼬리말이면 들어오기 전 본문 자리와 보던 곳으로, 각주와 미주, 글상자면 그것이 달린 자리로(안 보이면 보이게). */
  async function leaveZone(): Promise<void> {
    const ed = editor;
    const was = zoneSpot;
    const margin = isMargin(inZone());
    await ed?.leaveZone();
    if (margin) return backTo(was, ed);
    await tick();
    if (ed && ed === editor && ed.caret === ed.returned) revealCaret();
  }

  /** 머리말에서 나와 커서를 들어오기 전 자리에 두었으면, 보던 곳도 되돌린다. */
  async function backTo(was: Spot | null, ed: EditorSession | null): Promise<void> {
    await tick();
    if (!was || !scroller || !ed || ed !== editor || ed.caret !== ed.returned) return;
    const top = topOf(was, layout.slots, caretNow(), vh);
    if (top === null) return;
    scroller.scrollTop = top;
    scrollTop = scroller.scrollTop;
  }

  /**
   * 띠의 단추와 막대의 같은 이름 명령. 했으면 true. 들어가 있지 않거나(`which`: 그것에) 꺼진 것이면 까닭을 알린다. 핵심부가
   * 거절한 까닭은 편집 세션이 알린다. `on`은 켜고 끄는 단추를 뒤집지 않고 그 값으로(이미 그 값이면 그대로 둔다).
   */
  export async function zoneTool(id: ZoneToolId, which?: MarginKind, on?: boolean): Promise<boolean> {
    const ed = editor;
    const z = ed?.zone;
    if (!ed || !z || (which && which !== z.which)) {
      say(ZONE_TEXT.outside(which));
      return false;
    }
    const tool = zoneTools(z).find((t) => t.id === id);
    if (tool?.why) {
      say(tool.why);
      return false;
    }
    if (on !== undefined && tool?.pressed === on) return true;
    const was = zoneSpot;
    surface?.commitComposition(true);
    surface?.focusInput();
    if (!(await ed.zoneTool(id))) return false;
    if (id === 'drop') {
      await backTo(was, ed);
      say(keysFor(ZONE_TEXT.dropped(z.which, z.inherited), isMac), true);
    } else if (id === 'oddEven' && z.oddEven) say(keysFor(ZONE_TEXT.joined(z.which), isMac), true);
    return true;
  }

  /**
   * 커서 자리에 각주를 넣거나(막대 `/각주`) 들어가 있는 각주를 지운다(띠의 단추, `/각주지우기`). 했으면 true. 못 한 까닭과 지웠다는
   * 말은 편집 세션이 알린다.
   */
  export const footnote = (act: 'make' | 'drop'): Promise<boolean> => changeNote(act, 'footnote');
  /** 미주도 같다(막대 `/미주`, `/미주지우기`). */
  export const endnote = (act: 'make' | 'drop'): Promise<boolean> => changeNote(act, 'endnote');
  async function changeNote(act: 'make' | 'drop', kind: NoteKind): Promise<boolean> {
    if (mode === 'grid') {
      say((kind === 'endnote' ? ENDNOTE_TEXT : NOTE_TEXT).grid);
      return false;
    }
    surface?.commitComposition(true);
    surface?.focusInput();
    dropPicks();
    return (await (act === 'make' ? editor?.makeNote(kind) : editor?.dropNote(kind))) ?? false;
  }

  /** 조합을 끝맺되 초점은 있던 곳(막대·카드의 글 칸)에 둔다. */
  function commitHere(): void {
    const at = document.activeElement;
    surface?.commitComposition(true);
    if (at instanceof HTMLElement && at !== document.body && document.activeElement !== at) at.focus({ preventScroll: true });
  }

  /**
   * 메모를 단다(막대 `/메모 내용`, 메모 카드). 초점은 옮기지 않고(달았는지는 부른 쪽이 안다) 고른 것은 그대로다. 막대의 달기는
   * 고른 칸이나 그림에는 하지 않는다.
   */
  export async function memo(text: string, author: string, target: MemoTarget): Promise<MemoAdd> {
    if (mode === 'grid') return 'grid';
    commitHere();
    if (target === 'word' && (pickedCells() || pictures?.selected)) return 'pick';
    return (await editor?.addMemo(text, author, target)) ?? 'failed';
  }

  /** 링크를 걸고 떼거나 책갈피를 달고 지운다(막대 `/링크`, `/책갈피`). 초점과 고른 것은 그대로다. 고른 칸이나 그림에는 하지 않는다. */
  export async function anchor(ask: AnchorAsk): Promise<AnchorDone> {
    if (mode === 'grid') return 'grid';
    commitHere();
    if (ask.act !== 'unmark' && (pickedCells() || pictures?.selected)) return ask.act === 'link' ? 'pick' : 'spot';
    return (await editor?.anchor(ask)) ?? 'failed';
  }

  /** 단 메모를 고치거나 지운다(메모 카드). 초점과 고른 것은 그대로다. */
  export async function memoChange(memo: Memo, text: string | null): Promise<MemoChange> {
    if (mode === 'grid') return 'grid';
    commitHere();
    return editor ? editor.changeMemo(memo, text) : 'readonly';
  }

  /** 고른 글에 메모를 달 수 있나(`/메모`, 카드의 글이 바뀌었을 때). 고른 글이 없거나 편집할 수 없으면 null. */
  export async function memoTarget(): Promise<MemoAsk | null> {
    if (mode === 'grid' || pickedCells() || pictures?.selected) return null;
    commitHere();
    return (await editor?.memoTarget()) ?? null;
  }

  /** 막대의 Enter로 종이에 왔다: 곧바로 온 Enter 하나가 고른 글을 지우지 않게 한다. */
  export function guardEnter(): void {
    surface?.guardEnter();
  }

  /** 이 보기의 편집 세션(편집할 수 없는 문서면 null). */
  export function editSession(): EditorSession | null { return editor; }
  /** 고른 그림과 칸을 푼다(글쇠를 거치지 않고 커서를 옮기거나 글을 넣기 전에). */
  export function dropPicks(): void {
    pictures?.select(null);
    tables?.clear();
  }
  /** `sel`의 칸들의 글 범위(줄 우선)를 지금 문서대로 읽는다. 읽지 못하면 null. */
  async function spansOf(h: TableHost, sel: CellSel): Promise<CellSpan[] | null> {
    const known = await readCells(h, sel);
    return known && cellsIn(known.grid, sel.range).map((c) => ({ from: c.start, to: c.end }));
  }
  /** 고른 칸들과 그 글 범위를 읽는 길(명령이 제 차례에 읽는 것과 같다). 칸을 고르지 않았으면 null. */
  export function pickedCells(): { cells: CellSel; read: () => Promise<CellSpan[] | null> } | null {
    const h = tableHost;
    const cells = h?.tables.selection;
    return h && cells ? { cells, read: () => spansOf(h, cells) } : null;
  }
  /**
   * 고른 칸들(앞선 일이 곧 고를 수 있으면 그것까지)에 할 일을 줄에 세운다. 제 차례에 그 칸들의 글 범위를 지금 문서대로 읽어 `act`에
   * 준다. 그 차례에 칸이 골라져 있지 않으면 `null`, 고른 칸을 다시 읽지 못했거나 고르기가 사라졌으면 'lost'. 칸을 고르지 않았으면
   * 줄에 세우지 않고 그 자리에서 false(부르는 쪽이 이어서 줄에 세운다). `ready`는 칸들을 읽은 뒤 `act`에 앞서 기다릴 일이다.
   */
  export function withPicked(act: (cells: CellSpan[] | 'lost' | null) => void, ready?: (cells: CellSpan[]) => Promise<unknown>): Promise<void> | false {
    const h = tableHost;
    if (!h || (!h.tables.selection && !h.tables.coming)) return false;
    const n = h.tables.moment();
    let cells: CellSpan[] | 'lost' | null = null;
    return h.editor.inTurn(
      async () => {
        const sel = h.tables.seen(n);
        cells = (sel && (await spansOf(h, sel))) ?? (sel || h.tables.lostAt(n) ? 'lost' : null);
        if (Array.isArray(cells)) await ready?.(cells);
      },
      () => act(cells),
    );
  }

  let surface = $state<ReturnType<typeof EditSurface>>();
  /** 오른쪽 단추 메뉴가 떠 있다(다른 도구 띠를 숨긴다). */
  let menuOpen = $state(false);
  /** 칸 안의 그림을 키울 때 갈 수 있는 왼쪽과 위의 끝. */
  function pictureEdge(it: PicItem): ReturnType<typeof cellEdge> {
    const c = tables?.cellOf(it.anchor);
    const cells = c ? (tables?.byRef(c.table) ?? []).filter((t) => t.page === it.page).flatMap((t) => t.cells) : [];
    return cellEdge(cells.find((b) => b.row === c?.at.row && b.col === c.at.col), it.anchor.cell.at(-1)?.para ?? 0);
  }
  let pictureLayer = $state<ReturnType<typeof PictureLayer>>();
  let charTool = $state<ReturnType<typeof CharTool>>();
  /** 편집면이 알리는 끌기·치기·선택 끝 네모(글자 도구가 쓴다). */
  let dragging = $state(false);
  let typing = $state(false);
  let selectionEnd = $state<{ left: number; top: number; width: number; height: number } | null>(null);

  // ---- 용지와 여백(N4) ----
  /** `/용지` 판이 열려 있다. 다루는 쪽은 `setups.panel`. */
  let setupOpen = $state(false);
  /** 포인터가 있는 쪽(여백이 0인 변도 잡히게 종이 밖 8px까지). */
  let hoverPage = $state<number | null>(null);
  const marginsOn = $derived(
    !!editor && mode !== 'grid' && docCaps(tab.format).format && aiMarks.length === 0 && !ai && editor.composing === '' && !dragging && !fan?.open && !zone,
  );
  /** 여백 금을 둘 쪽: 포인터가 있는 쪽, 판이 열려 있으면 보이는 쪽 모두. */
  const linePages = $derived(setupOpen ? visiblePlaces.map((p) => p.page) : hoverPage === null ? [] : [hoverPage]);
  // 글을 치는 동안에는 묻지 않는다: 금은 사라졌다가 포인터가 다시 움직이면 그때의 값으로 돌아온다(onpointermove).
  $effect(() => {
    const ps = setups;
    const wanted = linePages;
    if (ps && marginsOn) untrack(() => void ps.want(wanted));
  });

  function onpointermove(e: PointerEvent): void {
    // 무언가 끄는 중이면 그대로 둔다(여백을 끌다가 다른 쪽 위로 가도 그 금이 남는다).
    if (!marginsOn || e.buttons !== 0 || !scroller) return;
    const r = scroller.getBoundingClientRect();
    const x = e.clientX - r.left + scroller.scrollLeft;
    const y = e.clientY - r.top + scroller.scrollTop;
    const by = 8;
    hoverPage =
      visiblePlaces.find((p) => x >= p.left - by && x <= p.left + (p.width ?? 0) + by && y >= p.top - by && y <= p.top + (p.height ?? 0) + by)?.page ?? null;
    if (hoverPage !== null && !setups?.at(hoverPage)) void setups?.want(linePages);
  }

  /** 지금 쪽이 든 구역의 용지 판을 연다(막대 `/용지`·`/여백`). 열었으면 true. 모두 보기·편집할 수 없는 문서면 false. */
  export async function pageSetup(): Promise<boolean> {
    if (mode === 'grid') {
      say(PAGE_SETUP_TEXT.grid);
      return false;
    }
    const inside = inZone();
    if (inside) {
      say(refusedIn(inside, 'pageSetup'));
      return false;
    }
    const ps = setups;
    const b = boxOf(curIndex);
    if (!ps || !b) return false;
    surface?.commitComposition(true);
    await editor?.idle();
    if (hidden || !(await ps.open(b.index)) || ps !== setups || hidden) return false;
    numberTool = null;
    setupOpen = true;
    return true;
  }

  function closeSetupTool(refocus: boolean): void {
    setupOpen = false;
    void setups?.open(null);
    if (refocus) surface?.focusInput();
  }

  // 모두 보기로 가면 판은 닫힌다(돌아왔을 때 저절로 다시 뜨지 않게).
  $effect(() => {
    if (mode === 'grid' && setupOpen) untrack(() => closeSetupTool(false));
    // 머리말·꼬리말에서도 나온다: 모두 보기에는 입력칸이 없다.
    if (mode === 'grid' && zone) untrack(() => void editor?.leaveZone());
  });

  /** 용지가 바뀌는 동안 지킬 자리. 있으면 커서를 따라 넘기지 않는다. */
  let staying: { spot: Spot | null; typed: boolean } | null = null;
  /** 보던 자리를 지키느라 스스로 맞춘 스크롤 자리(사람이 넘긴 것과 가른다). */
  let settledTop = -1;
  function caretNow(): { top: number; height: number } | null {
    const c = editor?.overlayCaret;
    return c ? caretBox(places, c) : null;
  }

  /** Alt+L: 맥락 도구로 들어간다. 표 도구가 떠 있으면 그것, 아니면 글자 도구(뜰 수 없으면 아무 일도 없다). */
  export function focusCharTool(): void {
    if (tableToolShown && tableTool) tableTool.focusFirst();
    else charTool?.focusFirst();
  }

  /** 초점이 이 문서 보기(편집면·쪽 보기) 안에 있고 맥락 도구 안은 아니다. 모양 단축키는 이때만 듣는다. */
  export function hasFocus(): boolean {
    const a = document.activeElement;
    return !!scroller && !!a && scroller.contains(a) && !a.closest('[role="toolbar"]');
  }
  /** 모양 단축키를 받을 수 있나: 문서 보기에 초점이 있고 모두 보기(보기 전용)가 아닐 때. */
  export function canFormat(): boolean {
    return acceptsFormatKeys(mode) && hasFocus();
  }
  /** 앱 끝내기 마무리에서 입력이 그쳤다고 볼 시간과 기다리는 한도(Rust는 마무리 답을 5초까지 기다린다). */
  const EXIT_INPUT_QUIET_MS = 300;
  const EXIT_INPUT_MAX_MS = 3000;

  /**
   * 저장·닫기 전에: 입력기 조합을 확정하게 하고 편집 대기 줄이 빌 때까지 기다린다. 만들고 비워 둔 머리말은 치운다.
   * `force`(닫기·되돌리기·앱 끝내기): 입력기가 확정을 보내지 않아도 조합 글을 확정으로 넣는다(EditSurface.commitComposition).
   * `commit`이 false면 조합은 그대로 둔다.
   */
  export async function settle(force = false, commit = true): Promise<void> {
    if (commit) surface?.commitComposition(force);
    for (;;) {
      await editor?.tidy();
      await editor?.idle();
      if (!force || !holds()) return;
      // 줄 밖의 일(표 명령, 복사)이 끝나면 고침을 줄에 넣을 수 있다.
      await new Promise((r) => setTimeout(r, 10));
    }
  }

  // ---- 숨기(다른 탭을 볼 때) ----
  // 새로 뜨는 보기가 초점을 살피기 전에 조합을 확정하고 초점을 내놓는다. 떠 있던 판은 닫는다.
  $effect.pre(() => {
    if (hidden) untrack(stepAside);
  });
  function stepAside(): void {
    surface?.stepAside();
    presses++;
    numberTool = null;
    hoverPage = null;
    if (setupOpen) closeSetupTool(false);
    const at = document.activeElement;
    if (at instanceof HTMLElement && scroller?.contains(at)) at.blur();
  }

  /** 하는 일이 없다: 지금 내려도 잃는 것이 없다. 머리말 안이면 비워 둔 것을 치우는 일이 남았다. */
  export function atRest(): boolean {
    return jobs.quiet && !setups?.busy && (!editor || (editor.quiet && !editor.zone));
  }

  /** 하던 일을 다 하면 풀린다. 만들고 비워 둔 머리말은 치운다. */
  export async function rest(): Promise<void> {
    for (;;) {
      await jobs.idle();
      await editor?.tidy();
      await editor?.idle();
      // 줄의 답을 받은 쪽이 이어서 일을 넣는다: 한 박자 뒤에도 조용해야 끝이다.
      await new Promise((r) => setTimeout(r, 10));
      if (jobs.quiet && !setups?.busy && (editor?.quiet ?? true)) return;
    }
  }

  /** 사용자가 시킨 일이 남았다(새로 뜨며 커서를 놓는 것은 치지 않는다). */
  export function owes(): boolean {
    return jobs.owes || !!setups?.busy || !!editor?.owes;
  }

  /** 닫기 전에 끝나야 하는 일이 남았다: 바꾸는 중인 사진 말고 모두. */
  export function holds(): boolean {
    return jobs.holds || !!setups?.busy || !!editor?.owes;
  }

  /** 바꾸는 중인 사진을 그만둔다(앱 끝내기는 기다리지 않는다). 못 넣은 것은 알린다. */
  let quitting = new AbortController();
  export function quitPictures(): void {
    quitting.abort();
    quitting = new AbortController();
  }

  /** 앱을 끝내기 전 마무리: 입력기가 늦게 넘기는 글쇠가 그칠 때까지(길어도 3초) 기다린 뒤 힘준 settle. */
  export async function settleForExit(): Promise<void> {
    await surface?.waitInputQuiet(EXIT_INPUT_QUIET_MS, EXIT_INPUT_MAX_MS);
    await settle(true);
  }

  // 편집 쪽의 치명 오류(엔진이 멈춤·문서가 없어짐)는 쪽 오류와 같은 길로 올려 탭을 실패 카드로 바꾸게 한다.
  $effect(() => {
    const code = editor?.error?.code;
    if (code === 'ENGINE_GONE' || code === 'ENGINE_PANIC' || code === 'UNKNOWN_DOC') untrack(() => onpageerror?.(code));
  });

  // 커서가 화면 밖이면 따라 넘긴다. 처음 놓인 커서는 보던 자리를 지키려고 넘기지 않는다.
  let revealArmed = false;
  /** 마지막으로 본 미리 보이는 글. */
  let seen = '';
  /** 마지막으로 커서를 따라갔을 때의 스크롤 자리. 지금과 다르면 그 뒤에 사람이 화면을 넘겼다. */
  let followTop = 0;
  /** 커서의 쪽이 아직 놓이지 않아 따라가지 못했다(새로 생긴 쪽). 그때의 스크롤 자리. 없으면 null. */
  let owed: number | null = null;
  $effect(() => {
    const c = editor?.overlayCaret ?? null;
    const text = editor?.preview ?? '';
    void editor?.moves; // 커서가 이미 그 자리여도 옮기는 글쇠에는 따라간다
    // 앞의 글이 종이에 그려져 짧아진 것은 친 것이 아니다.
    const typed = text !== '' && !seen.endsWith(text);
    seen = text;
    if (!c) return;
    if (!revealArmed) {
      revealArmed = true;
      return;
    }
    if (!staying && !untrack(() => holdsView(typed))) untrack(revealCaret);
  });
  // 쪽이 놓이면 못 따라간 커서를 따라간다. 그사이 화면을 넘겼으면 그만둔다.
  $effect(() => {
    void places;
    untrack(() => {
      if (owed === null || !caretNow()) return;
      const stayed = !!scroller && Math.abs(scroller.scrollTop - owed) < 1;
      owed = null;
      if (stayed && !staying) revealCaret();
    });
  });
  /** 종이를 누른 순간의 스크롤 자리. */
  let pressTop = 0;
  /**
   * 커서를 따라 넘기지 않을 때: 머리말에서 막 나왔거나(보던 곳을 지킨다), 감춘 쪽에 막 들어갔거나(커서는 다른 쪽에 있다),
   * 눌러 놓은 커서의 자리가 늦게 왔는데 그사이 화면을 넘겼거나(큰 문서에서 넘긴 화면이 되돌아가지 않게), 화면을 넘긴 뒤 조합하던
   * 글이 끝맺기만 했다(종이를 누르면 입력기가 먼저 끝맺는다. 따라가면 누른 곳이 달라진다). `typed`: 글을 막 쳤다.
   */
  function holdsView(typed: boolean): boolean {
    const c = editor?.caret;
    // 아직 없는 머리말의 커서는 `caret`이 아니라 그 여백에 있다.
    if (!c || zone?.exists === false) return false;
    const since = (top: number) => !!scroller && Math.abs(scroller.scrollTop - top) >= 1;
    if (editor?.settled && since(followTop)) return true;
    // 치기 시작했으면 그 자리를 보인다(글은 옛 화면이 아니라 커서에 들어간다).
    if (typed) return false;
    return (c === editor?.placed && since(pressTop)) || c === editor?.returned || (!!zone?.hidden && c === zone.caret);
  }
  function revealCaret(): void {
    const box = caretNow();
    owed = null;
    if (!scroller) return;
    // 각주는 쪽 맨 아래, 미주는 문서의 끝이라 그냥 두면 치는 글이 입력 막대에 가린다.
    const low = inZone() === 'footnote' || inZone() === 'endnote';
    const next = box && scrollToReveal(scroller.scrollTop, vh, box.top, box.height, low ? BOTTOM_PAD : undefined);
    if (next !== null) {
      scroller.scrollTop = next;
      scrollTop = scroller.scrollTop;
    }
    followTop = scroller.scrollTop;
    if (!box && editor?.overlayCaret) owed = followTop;
  }

  $effect(() => {
    if (riseDone || positions.length === 0) return;
    riseDone = true;
    risePages = positions.map((pos) => layout.slots[pos].index);
    riseTimer = setTimeout(() => (risePages = []), 600);
  });

  $effect(() => {
    const k = wantKey;
    queue?.want(k === '' || hidden ? [] : k.split(',').map(Number));
  });
  // 숨은 동안 온 그림은 붙들어 두기만 했다(RenderQueue): 다시 보일 때 화면에 올린다.
  $effect(() => {
    if (hidden) return;
    untrack(() => {
      version++;
      for (const pos of positions) {
        const page = layout.slots[pos].index;
        const rev = queue?.get(page) && queue.drawnRev(page);
        if (rev !== undefined) editor?.setPaperRevision(page, rev);
      }
    });
  });

  function nodeFor(index: number): SVGSVGElement | undefined {
    void version;
    return queue?.get(index);
  }

  /** 이 높이가 알약 줄과 입력 막대에 가리지 않고 보이게 스크롤한다. */
  function revealArea(top: number, height: number): void {
    if (!scroller) return;
    const next = scrollToReveal(scroller.scrollTop, vh, top, height, BOTTOM_PAD);
    if (next === null) return;
    scroller.scrollTop = next;
    scrollTop = scroller.scrollTop;
  }

  // ---- 찾기 ----
  // 보이는 쪽 범위가 바뀌면(결과가 새로 와도) 그 둘레 찾은 곳의 네모를 묻는다.
  $effect(() => {
    const f = find;
    if (!f || !range) return;
    void f.result;
    const first = layout.slots[range.first]?.index ?? 0;
    const last = layout.slots[range.last]?.index ?? first;
    const seen = visibleRange(layout.slots, scrollTop, vh, 0);
    untrack(() => {
      if (seen) f.see(layout.slots[seen.first]?.index ?? 0, layout.slots[seen.last]?.index ?? 0);
      f.want(first, last);
    });
  });

  // 표기 검사(K1)도 보이는 쪽 둘레의 네모만 묻는다.
  $effect(() => {
    const c = check;
    if (!c?.shown || !range) return;
    const first = layout.slots[range.first]?.index ?? 0;
    const last = layout.slots[range.last]?.index ?? first;
    untrack(() => c.want(first, last));
  });

  /** 네모를 기다리는 사이 다른 곳으로 갔으면 늦게 온 것이 화면을 도로 끌고 가지 않게 센다. */
  let reveals = 0;

  /**
   * i번째 찾은 곳이 보이게 스크롤한다(막대가 차례를 옮긴 뒤 부른다). 네모를 모르면 그 하나만 물어 온다. 머리말·꼬리말은 가장 가까운 쪽의
   * 것을 보인다. 네모가 없는 곳(캡션 따위)은 그것이 달린 쪽을 보인다.
   */
  export async function revealMatch(i: number): Promise<void> {
    const f = find;
    const m = f?.result?.matches[i];
    if (!f || !m) return;
    const ask = ++reveals;
    const rects = await f.rectsFor(i);
    if (ask !== reveals || f !== find || f.result?.matches[i] !== m) return;
    if (rects.length > 0) return revealRects(onEveryPage(m) && scroller ? nearestRects(places, rects, scroller.scrollTop, vh, BOTTOM_PAD) : rects);
    const [first, last] = f.view ?? [0, -1];
    if (m.page !== null && (m.page < first || m.page > last)) await centerPage(layout, m.page);
  }

  /** 그 네모(찾은 곳 하나)가 보이게 스크롤한다. `keep`이면 고른 칸 안의 것일 때 칸을 고른 채 둔다: 이어 하는 부탁도 그 칸들의 것이다. */
  export function revealRects(rects: SelRect[], keep = false): void {
    reveals += 1;
    if (!scroller) return;
    const box = matchBoxes(places, rects).boxes[0];
    if (!box) return;
    // 다른 곳으로 옮겨 갔다: 앞서 고른 것이 보이지 않는 채 글쇠를 받지 않게 푼다.
    const { page, x, y } = rects[0];
    if (!keep || !tables?.boxes().some((b) => b.page === page && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)) dropPicks();
    // 쪽 아래의 각주가 입력 막대에 가리지 않게 한다.
    const next = scrollToReveal(scroller.scrollTop, vh, box.top, box.height, BOTTOM_PAD);
    if (next !== null) {
      scroller.scrollTop = next;
      scrollTop = scroller.scrollTop;
    }
  }

  // ---- 스크롤 ----
  let restored = false;
  $effect(() => {
    // 탭으로 돌아왔을 때 보던 자리로. 쪽 정보와 창 크기가 생긴 첫 때에 한 번.
    if (restored || !scroller || layout.totalHeight <= 0 || vh <= 0 || pages.length === 0) return;
    restored = true;
    const top = untrack(() => tab.view.scrollTop);
    if (top > 0) {
      void tick().then(() => {
        if (scroller) scroller.scrollTop = top;
        scrollTop = scroller?.scrollTop ?? top;
      });
    }
  });

  // 다시 켜서 되살린 탭: 보던 쪽으로(쪽 정보와 창 크기가 생긴 뒤 한 번).
  $effect(() => {
    const page = tab.view.restorePage;
    if (page === undefined || !scroller || layout.totalHeight <= 0 || vh <= 0 || pages.length === 0) return;
    const at = Math.min(page, pages.length - 1);
    void tick().then(() => {
      const slot = untrack(() => layout.slots.find((s) => s.index === at));
      delete tab.view.restorePage;
      if (!scroller || !slot) return;
      scroller.scrollTop = Math.max(0, slot.top - TOP_PAD);
      scrollTop = scroller.scrollTop;
      emit();
    });
  });

  let idleTimer: ReturnType<typeof setTimeout> | undefined;
  function emit() {
    if (pages.length === 0) return;
    onview?.({ zoom, userZoom, page: curIndex, pageNumber: curNumber, scrollTop });
  }

  function onscroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    scrollLeft = scroller.scrollLeft;
    // 용지 판은 보이는 쪽을 따라간다(다른 구역으로 넘기면 그 구역의 값).
    if (setupOpen && !staying && Math.abs(scrollTop - settledTop) >= 1 && curIndex < pages.length) void setups?.open(curIndex);
    // 스크롤이 멈추면 한 번 더 알려 탭이 보던 자리를 기억하게 한다.
    clearTimeout(idleTimer);
    idleTimer = setTimeout(emit, 150);
  }

  // 쪽이 바뀌거나 확대가 바뀔 때 바로 알린다.
  $effect(() => {
    void [zoom, curIndex, pages.length];
    untrack(emit);
  });
  $effect(() => () => clearTimeout(idleTimer));

  const reducedMotion = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

  /** 한 화면 가까이 넘긴다(1: 아래, -1: 위). */
  export function scrollByPage(dir: 1 | -1): void {
    if (!scroller) return;
    scroller.scrollTo({ top: scroller.scrollTop + dir * vh * 0.9, behavior: reducedMotion() ? 'auto' : 'smooth' });
  }

  // ---- 확대 ----
  /** 앵커(스크롤 상자 안 좌표) 아래의 문서 점이 제자리에 남게 확대를 바꾼다. */
  async function setZoom(next: number, anchor?: { x: number; y: number }): Promise<void> {
    if (!scroller || pages.length === 0) return;
    const to = clampZoom(next);
    const from = zoom;
    if (Math.abs(to - from) < 1e-9) return;
    const a = anchor ?? { x: vw / 2, y: vh / 2 };
    const oldTop = scroller.scrollTop;
    const oldLeft = scroller.scrollLeft;
    // 이 확대에서의 보기 방식. 확대를 직접 정했으니 창에 맞춤을 벗어난 것으로 본다.
    const oldMode = mode;
    const newMode = nextMode(oldMode, fitRatio(pages, to, vw));
    const newLayout = layoutPages(pages, to, vw, newMode);
    let newTop: number;
    let newLeft: number;
    if (oldMode === 'single' && newMode === 'single') {
      // 한 쪽 보기 안의 확대(기존 계산 그대로).
      // 세로: 앵커가 놓인 쪽 안의 비율을 지킨다(쪽 사이 틈과 위아래 여백은 확대와 무관한 상수라서 단순 비례로는 어긋난다).
      const docY = oldTop + a.y;
      const slots = layout.slots;
      let k = 0;
      for (let i = 0; i < slots.length; i++) {
        if (slots[i].top <= docY) k = i;
        else break;
      }
      const frac = slots[k].height > 0 ? (docY - slots[k].top) / slots[k].height : 0;
      const next2 = newLayout.slots[k];
      newTop = Math.max(0, next2.top + frac * next2.height - a.y);
      // 가로: 쪽은 가운데 정렬이라 문서 가운데로부터의 거리가 확대에 비례한다.
      const midX = oldLeft + a.x - (layout.totalWidth / 2);
      newLeft = Math.max(0, newLayout.totalWidth / 2 + (midX * to) / from - a.x);
    } else {
      // 보기 방식이 바뀌거나 두 쪽·모두 보기 안의 확대: 앵커 아래의 쪽 점이 제자리에 남게 한다.
      const at = toPage(places, oldLeft + a.x, oldTop + a.y);
      const slot = at ? newLayout.slots.find((s) => s.index === at.page) : undefined;
      if (at && slot) {
        newTop = Math.max(0, slot.top + at.y * to - a.y);
        newLeft = Math.max(0, slot.left + at.x * to - a.x);
      } else {
        newTop = 0;
        newLeft = 0;
      }
    }
    if (oldMode === 'single') lastSingleZoom = from;
    mode = newMode;
    userZoom = to;
    await tick();
    if (!scroller) return;
    scroller.scrollTop = newTop;
    scroller.scrollLeft = newLeft;
    scrollTop = scroller.scrollTop;
    emit();
  }

  export function zoomIn(): void { void setZoom(zoom * ZOOM_STEP); }
  export function zoomOut(): void { void setZoom(zoom / ZOOM_STEP); }
  export async function zoomReset(): Promise<void> {
    if (pages.length === 0 || vw <= 0) return;
    await setZoom(defaultZoom(pages[0], vw));
    userZoom = null; // 다시 창에 맞춤(창 크기가 바뀌면 따라간다)
    mode = 'single';
    emit();
  }
  export function focus(): void { if (!hidden) scroller?.focus({ preventScroll: true }); }

  // ---- 모두 보기 ----
  /** `index`쪽이 화면 가운데에 오게 스크롤한다(쪽이 화면보다 크면 위쪽을 맞춘다). 배치는 `lay`(새 확대·방식의 것)를 쓴다. */
  async function centerPage(lay: ReturnType<typeof layoutPages>, index: number): Promise<void> {
    await tick();
    const slot = lay.slots.find((s) => s.index === index);
    if (!scroller || !slot) return;
    const top = slot.height >= vh - 48 ? slot.top - 24 : slot.top + slot.height / 2 - vh / 2;
    scroller.scrollTop = Math.max(0, top);
    scroller.scrollLeft = Math.max(0, slot.left + slot.width / 2 - vw / 2);
    scrollTop = scroller.scrollTop;
    scrollLeft = scroller.scrollLeft;
    emit();
  }

  /** 모두 보기로 간다(`/쪽`·큰 쪽 번호). 보던 쪽이 격자에서 화면 가운데에 온다. 이미 모두 보기면 아무 일도 없다. */
  export async function showAll(): Promise<void> {
    if (pages.length === 0 || vw <= 0 || mode === 'grid') return;
    // 한글 조합 중이던 글을 먼저 확정해 줄에 넣는다(모두 보기에는 입력칸이 없어 조합이 끊기기 때문).
    await settle(true);
    if (pages.length === 0 || vw <= 0 || (mode as ViewMode) === 'grid') return;
    dropPicks();
    const here = curIndex;
    lastSingleZoom = mode === 'single' ? zoom : (lastSingleZoom ?? zoom);
    const to = clampZoom(zoomForRatio(pages, vw, GRID_FIT_RATIO));
    mode = 'grid';
    userZoom = to;
    await centerPage(layoutPages(pages, to, vw, 'grid'), here);
  }

  /** 모두 보기에서 쪽을 눌렀다: 그 쪽을 한 쪽 보기로 화면 가운데에 놓는다. 확대는 모두 보기에 들어오기 전 값(없거나 너무 작으면 창에 맞춘 값). */
  async function leaveGrid(index: number): Promise<void> {
    if (pages.length === 0 || vw <= 0) return;
    dropPicks();
    // 한 쪽 보기가 유지되려면 쪽 너비가 창의 TO_SINGLE 넘게 차지해야 한다. 모자라면 창에 맞춘 확대로 간다.
    const fit = defaultZoom(pages[0], vw);
    const keep = lastSingleZoom !== null && fitRatio(pages, lastSingleZoom, vw) > TO_SINGLE;
    const to = keep ? clampZoom(lastSingleZoom as number) : fit;
    mode = 'single';
    userZoom = keep ? to : null;
    await centerPage(layoutPages(pages, to, vw, 'single'), index);
  }

  /**
   * 문서 차례로 `n`번째 쪽(1부터)의 머리를 보이고 커서를 거기에 둔다(`/쪽 12`). 갔으면 null, 없는 쪽이면 전체 쪽 수.
   * 모두 보기에서는 한 쪽 보기로 돌아온다. 머리말·꼬리말·각주·미주·글상자 안이거나 그 쪽의 머리가 본문이 아니면(미주만 있는 쪽)
   * 커서는 두고 보기만 옮긴다.
   */
  export async function goToPage(n: number): Promise<number | null> {
    const page = pages[n - 1];
    if (!page) return pages.length;
    await settle(true);
    if (mode === 'grid') await leaveGrid(page.index);
    const slot = layout.slots.find((s) => s.index === page.index);
    if (!scroller || !slot) return null;
    // 보던 곳에서 눌러 놓은 것으로 기억해, 늦게 온 커서 자리를 따라 화면이 다시 움직이지 않게 한다(holdsView).
    pressTop = scroller.scrollTop;
    scroller.scrollTop = Math.max(0, slot.top - TOP_PAD);
    scrollTop = scroller.scrollTop;
    dropPicks();
    if (editor && !inZone()) editor.dispatch({ kind: 'place', page: page.index, x: 0, y: (page.headerBottom ?? page.height * 0.1) + 4, extend: false, body: true });
    emit();
    return null;
  }

  /** 모두 보기에서 누른 곳의 쪽. 쪽 밖(틈·여백)이면 null. */
  function pageAt(e: MouseEvent): number | null {
    if (!scroller) return null;
    const r = scroller.getBoundingClientRect();
    const x = e.clientX - r.left + scroller.scrollLeft;
    const y = e.clientY - r.top + scroller.scrollTop;
    for (const p of places) {
      if (x >= p.left && x <= p.left + (p.width ?? 0) && y >= p.top && y <= p.top + (p.height ?? 0)) return p.page;
    }
    return null;
  }

  /** 종이 쪽이 아닌 바탕을 눌렀는데 그 자리가 뒤 무대의 큰 쪽 번호("1/3") 안인가. */
  function onBigPageNumber(e: MouseEvent): boolean {
    const t = e.target as HTMLElement | null;
    if (t !== scroller && !t?.classList.contains('canvas')) return false;
    const g = document.querySelector('.stage .glyph:not(.vertical)')?.getBoundingClientRect();
    return !!g && e.clientX >= g.left && e.clientX <= g.right && e.clientY >= g.top && e.clientY <= g.bottom;
  }

  /** 종이를 누른 자리(창 좌표). 끌기 시작했으면 null. */
  let press: { x: number; y: number } | null = null;
  $effect(() => {
    if (dragging) press = null;
  });
  function onpointerdowncapture(e: PointerEvent) {
    presses++;
    pressTop = scroller?.scrollTop ?? 0;
    press = { x: e.clientX, y: e.clientY };
  }

  /**
   * 링크를 누른 것일 수 있다: 누른 쪽 자리를 위쪽에 알린다. 끌어서 고르다 뗀 것이면 아니다. 고른 글이 있는지는 보지 않는다:
   * 이번 누름이 앞서 고른 글을 거두는 것은 답이 온 뒤이고, 머리말·꼬리말을 누르면 거두지도 않는다.
   */
  function pressLink(e: MouseEvent) {
    if (!onlink || !scroller || !press || isDrag(press, e.clientX, e.clientY)) return;
    const r = scroller.getBoundingClientRect();
    const p = toPage(places, e.clientX - r.left + scroller.scrollLeft, e.clientY - r.top + scroller.scrollTop);
    if (p) onlink(p.page, p.x, p.y);
  }

  function onclick(e: MouseEvent) {
    if (e.button !== 0) return;
    // 화면 아래 큰 쪽 번호를 누르면 `/쪽`과 같이 모두 보기로 간다.
    if (mode !== 'grid') {
      if (onBigPageNumber(e)) void showAll();
      else if (opensLink(e, isMac) && !fan?.open) pressLink(e);
      return;
    }
    const hit = pageAt(e);
    if (hit !== null) void leaveGrid(hit);
  }

  // Ctrl(맥은 Meta)+휠. 트랙패드 핀치도 ctrlKey가 붙은 wheel로 온다(WebKitGTK는 T16에서 확인).
  $effect(() => {
    const el = scroller;
    if (!el) return;
    const h = (e: WheelEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      const unit = e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 400 : 1;
      // 휠 한 칸(±100)이 ZOOM_STEP 한 번, 핀치의 작은 값은 그에 비례해 부드럽게.
      const steps = Math.max(-1, Math.min(1, (-e.deltaY * unit) / 100));
      if (steps === 0) return;
      const r = el.getBoundingClientRect();
      void setZoom(zoom * ZOOM_STEP ** steps, { x: e.clientX - r.left, y: e.clientY - r.top });
    };
    el.addEventListener('wheel', h, { passive: false });
    return () => el.removeEventListener('wheel', h);
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    // 모두 보기에는 편집면이 없어 여기서 제안 카드에 먼저 묻는다.
    if (mode === 'grid' && onpaperkey?.(e)) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    // Esc: 글자 도구의 색 줄이 열려 있으면 그것만 닫는다(선택과 도구 첫 줄은 그대로).
    if (e.key === 'Escape' && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && charTool?.closeColorRow()) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey) {
      if (e.key === '=' || e.key === '+') { e.preventDefault(); zoomIn(); }
      else if (e.key === '-' || e.key === '_') { e.preventDefault(); zoomOut(); }
      else if (e.key === '0') { e.preventDefault(); void zoomReset(); }
      return;
    }
    if (e.altKey) return;
    // 모두 보기에서는 글쇠 입력을 받지 않는다. Enter만 지금 쪽으로 돌아가는 길로 쓴다(마우스 없이도 돌아올 수 있게).
    if (mode === 'grid' && e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      // 다른 곳(막대, 제안 카드)에서 누른 채로 온 되풀이로는 나가지 않는다.
      if (!repeats(e)) void leaveGrid(curIndex);
      return;
    }
    if (e.key === 'PageDown') { e.preventDefault(); scrollByPage(1); }
    else if (e.key === 'PageUp') { e.preventDefault(); scrollByPage(-1); }
  }

  // 처음 뜨거나 다시 보일 때, 모두 보기로 가며 편집면이 사라졌을 때 다른 곳에 초점이 없으면 이 상자가 받아 PageUp/PageDown이 바로 듣게 한다.
  $effect(() => {
    void mode;
    if (!hidden && scroller && (document.activeElement === document.body || document.activeElement === null)) scroller.focus({ preventScroll: true });
  });
</script>

<!-- 스크롤 상자는 키보드로 넘길 수 있어야 하므로 초점을 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="scroller"
  class:hidden
  inert={hidden}
  bind:this={scroller}
  bind:clientWidth={vw}
  bind:clientHeight={vh}
  {onscroll}
  {onkeydown}
  {onpointerdowncapture}
  {onclick}
  {onpointermove}
  onpointerleave={(e) => { if (e.buttons === 0) hoverPage = null; }}
  {ondragover}
  {ondrop}
  tabindex="0"
  role="document"
  aria-label="문서 쪽 보기"
  data-view-mode={mode}
>
  <div class="canvas" style:width="{layout.totalWidth}px" style:height="{layout.totalHeight}px">
    {#if stackPlace && stackPlace.width && stackPlace.height}
      {@const room = stackPlace.width * STACK_ROOM}
      <!-- 지금 쪽 뒤의 겹친 종이(쪽보다 먼저 두어 쪽 뒤에 그려진다). 바깥 상자는 삐져나온 만큼만 보이게 자른다. -->
      <div
        class="fan-clip"
        style:left="{stackPlace.left}px"
        style:top="{stackPlace.top - room}px"
        style:width="{Math.max(0, Math.min(stackPlace.width + room, layout.totalWidth - stackPlace.left))}px"
        style:height="{stackPlace.height + room * 2}px"
      >
        <div class="fan-page" style:top="{room}px" style:width="{stackPlace.width}px" style:height="{stackPlace.height}px">
          <FanStack count={historyCount} onopen={() => onfanopen?.()} />
        </div>
      </div>
    {/if}
    {#each positions as pos (layout.slots[pos].index)}
      {@const slot = layout.slots[pos]}
      <PageSlot
        {slot}
        node={nodeFor(slot.index)}
        error={errors[slot.index] ? '이 쪽을 그리지 못했습니다.' : undefined}
        pageNumber={pages[pos]?.pageNumber}
        rise={risePages.includes(slot.index)}
        fade={introPage === slot.index}
      />
    {/each}
    {#if find}
      <FindOverlay {places} session={find} />
    {/if}
    {#if aiPreview?.painted?.docId === tab.docId && mode !== 'grid' && !fan?.open}
      <AiPaint {places} view={viewRect} session={aiPreview!} onreveal={revealArea} />
    {/if}
    {#if aiMarks.length > 0}
      <AiMarks {places} rects={aiMarks} />
    {/if}
    {#if ai}
      <AiEdits {places} session={ai} />
    {/if}
    {#if check?.shown}
      <CheckMarks session={check} {places} {zoom} bars={mode !== 'grid' && !markDiff} />
    {/if}
    {#if markDiff && mode !== 'grid'}
      <ChangeMarks marks={markDiff.marks} places={visiblePlaces} {zoom} current={fan?.open ? null : (changes?.current ?? null)} right={!fan?.open} />
    {/if}
    <PaperMenu
      {editor}
      docId={tab.docId}
      {places}
      {scroller}
      view={viewRect}
      surface={() => surface}
      {isMac}
      enabled={mode !== 'grid' && !hidden}
      blocked={!!fan?.open || menuBlocked || held}
      {pictures}
      {tables}
      {zones}
      {say}
      onopen={() => closeNumberTool(false)}
      bind:open={menuOpen}
    />
    {#if editor && mode !== 'grid' && !hidden}
      <Overlay
        {places}
        caret={editor.overlayCaret}
        selection={editor.selection?.rects ?? []}
        preview={editor.preview}
        left={editor.leftRuns}
        showCaret={!editor.hasSelection && editFocused}
        guide={guideAt(editor.caret?.rect ? nodeFor(editor.caret.rect.page) : undefined, editor.caret)}
      />
      {#if !fan?.open}
        <ZoneBand places={visiblePlaces} {pages} {zone} page={editor.zonePage} slow={editor.zoneSlow} ontool={(id) => void zoneTool(id)} />
        <NoteBand places={visiblePlaces} {editor} {backend} docId={tab.docId} ondrop={() => void footnote('drop')} />
      {/if}
      {#if setups && marginsOn}
        <!-- 표의 금과 그림이 위에 온다: 겹치는 자리에서는 그것들이 먼저 잡힌다. -->
        <MarginLines {places} pages={linePages} session={setups} view={viewRect} all={setupOpen} />
      {/if}
      {#if tables && !zone}
        <TableOverlay
          {places}
          session={tables}
          labels={TABLE_LABELS}
          onLineDrop={docCaps(tab.format).tableLooks
            ? (c, was) => {
                if (tableHost) void jobs.track(lineDrop(tableHost, c, was));
              }
            : undefined}
          covered={(page, x, y) => !!pictures?.pick(page, x, y)}
        />
        {#if tableGrips.length > 0 && tableHost}
          <TableGrips
            {places}
            parts={tableGrips}
            listed={gripTables}
            spotAt={(page, x, y) => dropSpot({ backend, docId: tab.docId, on: (p) => gripTables().items.get(p) ?? [] }, tableGrips[0].at, page, x, y)}
            ondrop={(c, was) => {
              if (tableHost) void jobs.track(seatDrop(tableHost, c, was));
            }}
          />
        {/if}
        {#if tableToolShown && tableAnchor}
          <ContextTool
            bind:this={tableTool}
            anchor={tableAnchor}
            view={viewRect}
            label={TABLE_TEXT.toolLabel}
            items={tableToolItems.items}
            sub={tableToolItems.sub}
            keepFocus
            onpick={onTablePick}
            onexit={() => surface?.focusInput()}
          />
        {/if}
      {/if}
      {#if pictures && !zone}
        <PictureLayer
          bind:this={pictureLayer}
          {places}
          session={pictures}
          {editor}
          view={viewRect}
          edge={pictureEdge}
          onlost={() => say(PICTURE_SLIPPED_TEXT)}
          onexit={() => surface?.focusInput()}
          onlocked={say}
          onopenbar={(text) => onopenbar?.(text)}
        />
      {/if}
      <!-- 미주는 글만 고친다: 하나도 듣지 않는 도구를 띄우지 않는다. -->
      {#if fmt && onformat && !pictures?.selected && editor.zoneKind !== 'endnote'}
        <CharTool
          bind:this={charTool}
          state={fmt.state}
          catalog={fmt.catalog}
          anchor={selectionEnd}
          view={viewRect}
          {dragging}
          {typing}
          {editable}
          suspended={toolSuspended || menuOpen || !!ai}
          marks={docCaps(tab.format).marks}
          {onformat}
          onfont={() => onopenbar?.('/글꼴 ')}
          onexit={() => surface?.focusInput()}
        />
      {/if}
      <CaretReader ed={editor} {backend} docId={tab.docId} />
    {/if}
    {#if editor && mode !== 'grid'}
      <EditSurface
        bind:this={surface}
        bind:dragging
        bind:typing
        bind:selectionEnd
        {editor}
        {backend}
        docId={tab.docId}
        {places}
        {scroller}
        view={viewRect}
        {isMac}
        bind:focused={editFocused}
        {pictures}
        {tables}
        cells={cellClipboard}
        ontablekey={(it) => {
          const p = tableHost ? tableKey(tableHost, it) : false;
          return p && jobs.track(p);
        }}
        ontablelate={() => say(TABLE_TEXT.late)}
        onslotkey={slots?.isForm(tab.docId) ? (back, miss) => editor && void jobs.track(slots.step(tab.docId, editor, back, miss)) : null}
        onhanja={() => onopenbar?.(HANJA_BAR)}
        ontool={() => pictureLayer?.focusTool()}
        onpictures={(files) => void insertAtCaret(files)}
        aside={onpaperkey}
        blocked={!!fan?.open || held}
        frozen={held}
        {hidden}
        {jobs}
        {footer}
        {zones}
        onleave={() => void leaveZone()}
      />
      {#if numberTool && numberAnchor}
        {#key numberTool}
          <PageNumberTool
            {backend}
            docId={tab.docId}
            {editor}
            page={numberTool.page}
            near={nearSpot(numberTool.x / (boxOf(numberTool.page)?.width ?? 1))}
            anchor={numberAnchor}
            view={viewRect}
            onclose={closeNumberTool}
          />
        {/key}
      {/if}
      {#if setupOpen && setups?.panel}
        <PageSetupTool session={setups} {editor} width={vw} onclose={closeSetupTool} />
      {/if}
    {/if}
  </div>
</div>

<style>
  .scroller {
    position: absolute;
    inset: 0;
    z-index: 2;
    overflow: auto;
    outline: none;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: rgba(255, 255, 255, 0.35) transparent;
  }
  .hidden { visibility: hidden; }
  .canvas { position: relative; }
  .fan-clip { position: absolute; overflow: clip; pointer-events: none; }
  .fan-page { position: absolute; left: 0; }
</style>

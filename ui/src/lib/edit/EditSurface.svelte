<script lang="ts">
  // 숨은 입력칸: 글쇠·입력기·복사·붙여넣기를 받아 편집 의도로 바꾸고, 종이 누르기·끌기를 의도로 보낸다.
  // 입력기 사건 규칙은 imeMachine(docs/dev/M2-조사.md 7.3), 글쇠는 editKeys가 정한다.
  import type { Backend, DocId, MarginKind, TextPos } from '../protocol';
  import { samePos, type EditorSession } from './editor.svelte';
  import { clipboardPictures, clipboardText, writeSelection, type Copied } from './clipboard';
  import { editIntent } from './editKeys';
  import { caretBox, withinView, toPage, type PagePlace } from './geometry';
  import type { PictureSession } from '../picture/pictureSession.svelte';
  import { initialIme, settles, stepIme, type ImeOut, type InputEv } from './imeMachine';
  import type { Intent } from './intentQueue';
  import { shortcutLetter } from '../keys';
  import { opensLink, PointerTracker, type PointerIntent } from './pointer';
  import { copyInFlight, fromBoard, lastCopy, LateCopy, noteCopy, sawClipboard, wordless } from './copies';
  import type { CellClipboard } from '../table/cellClipboard';
  import { sameCell, type Point, type TableSession } from '../table/tableSession.svelte';
  import { BY_LIST, tableIntent, type TableIntent } from '../table/tableKeys';
  import { heldOutside, repeats } from '../heldKey';
  import { webkitGtk } from '../platform';
  import { untrack } from 'svelte';

  let {
    editor,
    backend,
    docId,
    places,
    scroller,
    view = null,
    isMac,
    focused = $bindable(false),
    pictures = null,
    onhanja,
    ontool,
    onpictures,
    dragging = $bindable(false),
    typing = $bindable(false),
    selectionEnd = $bindable(null),
    tables = null,
    cells = null,
    ontablekey,
    ontablelate,
    onslotkey = null,
    aside,
    blocked = false,
    frozen = false,
    hidden = false,
    jobs = null,
    footer = null,
    zones = null,
    onleave,
  }: {
    editor: EditorSession;
    backend: Backend;
    docId: DocId;
    places: PagePlace[];
    /** 종이를 누르는 사건을 듣는 스크롤 상자. */
    scroller: HTMLElement | undefined;
    /** 보이는 칸(스크롤 내용 px). 입력칸은 이 안에 둔다. */
    view?: { top: number; height: number } | null;
    isMac: boolean;
    /** 입력칸에 초점이 있는가(커서를 보일지 정하는 데 쓴다). */
    focused?: boolean;
    /** 그림 고르기(편집 가능한 문서). 있으면 누른 점이 그림이면 고르고, 골라졌을 때 Delete·Esc·Tab을 받는다. */
    pictures?: PictureSession | null;
    /** F9나 한자 글쇠: 막대에 한자 목록을 연다. */
    onhanja?: () => void;
    /** 그림이 골라졌을 때 Tab: 맥락 도구로 초점을 옮긴다. */
    ontool?: () => void;
    /** 글 없이 그림 파일만 붙여 넣었을 때. 커서 자리에 넣는 것은 부르는 쪽이 한다. */
    onpictures?: (files: File[]) => void;
    /** 종이 위를 끌어 고르는 중(누른 채 움직였다). 글자 도구가 숨는다. */
    dragging?: boolean;
    /** 글을 치는 중(글·조합·붙여넣기·지우기). 커서를 옮기거나 누르면 풀린다. 글자 도구가 숨는다. */
    typing?: boolean;
    /** 선택이 있을 때 그 끝(focus) 자리의 네모(스크롤 내용 px). 글자 도구의 닻. 선택이 없으면 null. */
    selectionEnd?: { left: number; top: number; width: number; height: number } | null;
    /** 표 칸 고르기(편집 가능한 문서). 있으면 칸을 넘는 끌기가 칸 선택이 되고, 한컴 표 글쇠를 `ontablekey`로 넘긴다. */
    tables?: TableSession | null;
    /** 칸의 복사·붙여넣기. 있으면 고른 칸의 복사와 칸 묶음 붙여넣기를 맡긴다. */
    cells?: CellClipboard | null;
    /** 표 글쇠 의도. 받았으면 그 일이 끝나는 약속, 받지 않았으면 false(지금 길로 간다). */
    ontablekey?: (it: TableIntent) => Promise<void> | false;
    /** 채울 곳이 있는 양식의 Tab(`back`이면 Shift+Tab). 커서가 채울 곳 밖이면 `miss`를 부른다. 그런 양식이 아니면 null. */
    onslotkey?: ((back: boolean, miss: () => void) => void) | null;
    /** 바뀐 표를 제때 읽지 못해 끈 칸을 고르지 못했다. */
    ontablelate?: () => void;
    /** 글쇠를 편집보다 먼저 보는 쪽(떠 있는 제안 카드). true면 그쪽이 받은 것이라 문서를 고치지 않는다. 조합 중에는 묻지 않는다. */
    aside?: (e: KeyboardEvent) => boolean;
    /**
     * 기록 부채가 펼쳐져 있다(M3g): 글자 넣기·조합·붙여넣기·잘라내기·끌어 놓기·종이 누르기를 문서로 보내지 않는다.
     * 글쇠는 막지 않고 그대로 올려 보낸다(창 글쇠 처리 앞에서 부채가 받는다).
     */
    blocked?: boolean;
    /** 파일을 다시 읽는 중: 입력칸을 읽기 전용으로 둬 입력기가 조합을 시작하지 않게 한다. */
    frozen?: boolean;
    /** 문서 보기가 숨어 하던 일만 마친다: 초점을 가져오지 않는다. */
    hidden?: boolean;
    /** 줄 밖에서 도는 일(클립보드에 쓰기)을 알린다. */
    jobs?: { track<T>(p: Promise<T>, aside?: boolean): Promise<T> } | null;
    /** 종이의 아래 여백(쪽 px). 여백을 눌렀다 그대로 떼면 커서를 옮기지 않고 `open`을 부른다. 끌면 지금처럼 글을 고른다. */
    footer?: { has: (page: number, y: number) => boolean; open: (page: number, x: number, y: number) => void } | null;
    /** 머리말·꼬리말이 놓이는 여백(쪽 px). 두 번 누르면 `enter`를 부르고, 들어가 있는 동안 그 여백의 누름은 그 안의 커서 놓기다. */
    zones?: { at: (page: number, y: number) => MarginKind | null; enter: (page: number, which: MarginKind, x: number, y: number) => void } | null;
    /** 머리말·꼬리말 안의 Esc: 본문으로 나온다. 없으면 편집 세션에 바로 시킨다. */
    onleave?: () => void;
  } = $props();

  let ta = $state<HTMLTextAreaElement>();
  let ime = initialIme();
  const tracker = new PointerTracker();
  /** 아래 여백을 누른 채 아직 떼지도 끌지도 않은 누름. */
  let footerPress: Extract<ReturnType<PointerTracker['down']>, { kind: 'place' }> | null = null;

  const box = $derived(editor.caretRect ? caretBox(places, editor.caretRect) : null);
  // 조합이 들어오면 웹뷰가 입력칸을 제 손으로 화면에 끌어온다. 커서 자리의 답을 기다리는 동안(`/쪽 3` 바로 뒤) 옛 커서에 두면
  // 보던 화면이 옛 쪽으로 튄다. 커서를 따라 넘기는 것은 문서 보기가 한다.
  const boxTop = $derived(withinView(box?.top ?? 0, box?.height ?? 16, view));
  $effect(() => {
    const b = editor.hasSelection ? box : null;
    selectionEnd = b ? { left: b.left, top: b.top, width: 1, height: b.height } : null;
  });

  /** 확정 글이 들어간 횟수(commitComposition이 입력기가 확정을 보냈는지 보는 데 쓴다). */
  let commits = 0;
  /** 힘준 확정이 입력기의 끝을 기다린다: 지금까지 안 조합 글과, 정해진 글을 줄에 넘기는 길. */
  let ending: { text: string; end: (text: string) => void } | null = null;
  /** 끝을 기다리는 시간: 입력 사건이 앞의 값만큼 그치거나 뒤의 값이 지나면 아는 글로 끝낸다. 누르기는 입력기의 확정이 꼭 오므로 더 기다린다. */
  const END_MS = [500, 1500] as const;
  const END_PRESSED_MS = [1500, 5000] as const;
  const onGtk = webkitGtk();
  /**
   * 끝을 기다리다 못해 넣은 글과 그 뒤 커서 자리. 조합은 아직 살아 있을 수 있다(기계가 붐벼 입력기의 답이 늦다). 이어진 조합 글이 오면
   * 뒤에 덧붙이지 않고 이 글을 고쳐 쓴다.
   */
  let guess: { text: string; at: TextPos | null } | null = null;

  /** 조합이 글 없이 끝난 때. ibus는 확정을 빈 끝과 확정 글로 나눠 보내고, 붐비면 그 사이로 누르기가 끼어든다. */
  let emptied = -Infinity;
  const SPLIT_MS = 500;
  /** 다른 칸(방금 숨은 문서)에서 끝나지 않은 조합의 글쇠가 이 칸으로 왔다. 웹킷은 그 조합을 마저 처리하면서 초점을 거둬 간다. */
  let stray = false;
  /** 마지막 입력 사건(글쇠·입력기·붙여넣기)이 온 때. */
  let lastInputAt = -Infinity;
  /** 입력이 그쳤는지 살피는 걸음. */
  const QUIET_STEP_MS = 50;

  /** 누르고 있으면 문서를 거듭 고치는 글쇠. */
  const HOLDS: ReadonlySet<string> = new Set(['Enter', 'Backspace', 'Delete']);
  /**
   * 그 가운데 종이가 누름부터 받은 것. 입력기가 쓴 누름은 이름을 믿을 수 없어 'ime'로만 적는다. 다른 곳(막대, 제안 카드, 앞 탭)에서
   * 누른 채 초점만 종이로 왔으면 이것과 다르므로 그 되풀이를 버린다.
   */
  let mine: string | null = null;

  /**
   * 입력 사건이 `quietMs` 동안 오지 않을 때까지(길어도 `maxMs`) 기다린다. 앱 끝내기 마무리가 쓴다: 실제 입력기(ibus)는 글쇠를
   * 늦게 넘겨서, 빠르게 친 직후 창을 닫으면 끝 글자들이 아직 입력기 쪽에 있다(check-ime S11·S12). 화면이 바쁘면 글쇠도 줄에 서 있으므로
   * 짧은 걸음으로 세고, 늦게 돌아온 걸음도 한 걸음만 친다. 한동안 아무것도 치지 않았으면 기다리지 않는다.
   */
  export async function waitInputQuiet(quietMs: number, maxMs: number): Promise<void> {
    const start = performance.now();
    if (start - lastInputAt > maxMs) return;
    let seen = lastInputAt;
    for (let quiet = 0; quiet < quietMs && performance.now() - start < maxMs; quiet += QUIET_STEP_MS) {
      await new Promise((r) => setTimeout(r, Math.min(QUIET_STEP_MS, quietMs - quiet)));
      if (lastInputAt === seen) continue;
      seen = lastInputAt;
      quiet = -QUIET_STEP_MS;
    }
  }

  /** 이때까지 온 첫 Enter는 고른 글이 있으면 삼킨다(`guardEnter`). 0이면 없다. */
  let guardUntil = 0;
  /** 막대의 Enter를 두 번 누른 둘째가 고른 글을 지우지 않게, 잠깐 동안 첫 Enter 하나를 지킨다. 다른 글쇠나 누르기가 오면 푼다. */
  export function guardEnter(): void {
    guardUntil = performance.now() + 500;
  }

  /** 숨은 입력칸에 초점을 준다(맥락 도구에서 나올 때). */
  export function focusInput(): void {
    if (!hidden) ta?.focus({ preventScroll: true });
  }

  /** 문서 보기가 숨는다: 조합 글을 확정해 줄에 넣고, 끌기를 놓고, 초점을 내놓는다. */
  export function stepAside(): void {
    commitComposition(true);
    ta?.blur();
    letGo();
  }

  /** 꾸밈 글쇠를 붙인 이동·지우기(낱말, 줄, 문서)면 그 의도. */
  function farKey(e: KeyboardEvent): Extract<Intent, { kind: 'move' | 'backspace' | 'delete' }> | null {
    if (!e.ctrlKey && !e.metaKey && !e.altKey) return null;
    const it = editIntent(e, isMac, { inCell: editor.inCell });
    return it !== null && typeof it === 'object' && (it.kind === 'move' || it.kind === 'backspace' || it.kind === 'delete') ? it : null;
  }

  /** 제 차례에 다시 듣는 글쇠(`listenLater`)를 듣는 중이다. */
  let turning = false;
  /** 조합 중인가. 다시 듣는 글쇠는 조합이 없을 때 누른 것이다(지금의 조합은 그 뒤에 시작했다). */
  const inIme = (e: KeyboardEvent): boolean => !turning && (e.isComposing || ime.composing);

  /** 글을 치거나 커서를 옮기면 그림 고르기를 푼다(그 글쇠는 지금처럼 커서 자리로 간다). */
  function dropPicture(): void {
    if (pictures?.selected) pictures.select(null);
  }

  /**
   * 그림이 골라졌을 때의 글쇠. 받았으면 true. Delete·Backspace = 지우기, Esc = 고르기 풀고 커서를 그림의 글 자리로,
   * Tab = 맥락 도구. 꾸밈 글쇠만 누른 것과 Ctrl/Cmd 조합(되돌리기·저장 따위)은 고르기를 그대로 두고, 나머지는 고르기를 푼다.
   * 낱말·줄 지우기는 Delete·Backspace와 같고(보이지 않는 커서 자리의 글을 지우지 않는다), 낱말·줄 이동은 고르기를 푼다.
   */
  function pictureKey(e: KeyboardEvent): boolean {
    const it = pictures?.selected;
    if (!pictures || !it || inIme(e)) return false;
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    const far = farKey(e);
    if ((plain && (e.key === 'Delete' || e.key === 'Backspace')) || (far && far.kind !== 'move')) {
      e.preventDefault();
      if (!it.locked) void pictures.remove(editor);
      return true;
    }
    // 자르는 중이면 Esc와 Enter는 자르기만 끝낸다.
    if (plain && !e.shiftKey && pictures.cropping && (e.key === 'Escape' || e.key === 'Enter')) {
      e.preventDefault();
      e.stopPropagation();
      pictures.crop(false);
      return true;
    }
    if (plain && !e.shiftKey && e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      pictures.select(null);
      void editor.caretAt(it.anchor);
      return true;
    }
    if (plain && !e.shiftKey && e.key === 'Tab' && !it.locked && ontool) {
      e.preventDefault();
      ontool();
      return true;
    }
    if (!far && (['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'].includes(e.key) || e.ctrlKey || e.metaKey)) return false;
    dropPicture();
    return false;
  }

  /** 칸을 넘는 끌기로 칸 선택을 만드는 중. */
  let cellDragging = false;
  /** 표 목록을 기다리는 이번 끌기의 마지막 점(`dragLater`). */
  let awaited: { to: PointerIntent } | null = null;
  /**
   * 앞선 일(칸 붙이기, 표 명령, 종이 누르기)이 끝나야 무엇을 할지 아는 글쇠다: 칸이 골라져 있으면 칸을 지우고, 아니면 글자를 지운다
   * 따위. 고른 표의 새 목록이 아직이면 가진 목록으로 칸을 옮기는 글쇠도 그렇다. 그런 글쇠면 막아 두고 제 차례에 처음부터 다시
   * 듣는다(true). 입력기가 쓰는 글쇠는 미루지 않는다(조합이 끊긴다).
   */
  function listenLater(e: KeyboardEvent): boolean {
    const ts = tables;
    if (!ts || turning || inIme(e) || e.keyCode === 229) return false;
    const [plain, picked] = [false, true].map((cellSel) => tableIntent(e, { inCell: true, cellSel, composing: false })?.kind);
    const list = plain === 'openInsertList' || plain === 'openDeleteList';
    const unsure = ts.coming
      ? !list && (plain !== undefined || (picked !== undefined && picked !== 'releaseAndType') || farKey(e) !== null)
      : (!editor.quiet && (plain === 'selectCell' || plain === 'insertRowBelow')) ||
        (picked === 'clearSel' && editor.landing) ||
        (ts.selection !== null && ts.stale && BY_LIST.has(picked));
    if (!unsure) return false;
    e.preventDefault();
    e.stopPropagation();
    const n = ts.moment();
    // 끝내 오지 않으면 무엇을 할지는 글쇠마다 정한다: 옛 목록이 필요한 것은 하지 않고 알린다(`tableKey`, `runTable`).
    const table = () => {
      const sel = ts.seen(n);
      return sel ? ts.whenTable(sel.table, editor.revision) : Promise.resolve();
    };
    const moves = plain === 'nextCell' || plain === 'prevCell' || plain === 'insertRowBelow' || farKey(e)?.kind === 'move';
    void ts.comes(editor.inTurn(table, () => ts.asOf(n, () => listen(e, ts.lostAt(n))), { moves }));
    return true;
  }

  /**
   * 미뤄 둔 글쇠를 제 차례에 듣는다. `lost`면 갈음할 칸이 누른 뒤에 사라졌다(`TableSession.lostAt`). `asked`면 채울 곳으로 갈 Tab이 아님을 이미
   * 물었다(`slotKey`).
   */
  function listen(e: KeyboardEvent, lost: boolean, asked = false): void {
    turning = true;
    try {
      if (!lost && !asked && slotKey(e)) return;
      const far = farKey(e);
      const erases = e.key === 'Delete' || e.key === 'Backspace' || (far !== null && far.kind !== 'move');
      const kind = lost && tableIntent(e, { inCell: true, cellSel: true, composing: false })?.kind;
      // 지우거나 합치려던 칸이 사라졌다: 커서 자리의 글을 대신 지우거나 글자를 넣지 않고 알린다.
      if (lost && (erases || kind === 'merge' || kind === 'split')) void ontablekey?.({ kind: 'clearCells' });
      else if (!tableKey(e) && !leaveKey(e)) {
        const letter = e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey;
        run(letter ? { o: 'type', text: e.key } : { o: 'key', e: { key: e.key, keyCode: e.keyCode } }, e);
      }
    } finally {
      turning = false;
    }
  }

  /** 칸 선택으로 바뀐 끌기의 글 선택을 거두는 중(줄에 남은 끌기 의도가 늦게 글 선택을 만들어도 칸 선택을 풀지 않는다). */
  let collapsing = 0;

  /**
   * 한컴 표 글쇠(`tableIntent`). 받았으면 true. 칸 선택 중에는 칸 안으로 친다(Alt+Insert·Alt+Delete).
   * 글자로 선택을 푸는 경우(`releaseAndType`)는 false라 그 글쇠는 지금 길로 들어간다.
   * 커서가 칸 안이면 표 세션이 그 표를 아직 몰라도(줄을 막 넣어 표 정보를 다시 읽는 중 따위) 받는다: 그 글쇠는 줄에서 제
   * 차례에 표 정보가 실리기를 기다렸다가 그때의 표 정보로 돈다(tableRoutes). 끝내 오지 않으면 조용히 버린다.
   */
  function tableKey(e: KeyboardEvent): boolean {
    if (!tables || !ontablekey) return false;
    if (listenLater(e)) return true;
    const cellSel = tables.selection !== null;
    const inCell = editor.inCell || editor.inMarginCell;
    const composing = inIme(e);
    let it = tableIntent(e, { inCell: cellSel || inCell, cellSel, composing, moving: !editor.quiet });
    // 칸을 골랐을 때 표 글쇠가 아닌 낱말·줄 글쇠: 지우기는 Delete·Backspace와 같고, 이동은 칸 고르기를 풀고 커서에서 옮긴다.
    const far = !it && cellSel && !composing ? farKey(e) : null;
    if (far?.kind === 'move') tables.clear();
    else if (far) it = { kind: 'clearCells' };
    if (!it) return false;
    const r = ontablekey(it);
    if (r === false) return false;
    e.preventDefault();
    e.stopPropagation();
    typing = it.kind === 'clearCells';
    void r;
    return true;
  }

  /**
   * 양식의 Tab: 채울 곳 사이를 옮긴다. 채울 곳 안인지는 제 차례의 커서로 핵심부가 답하므로, 밖이면 그 글쇠를 제 차례에 다시 듣는다(칸이면
   * 다음 칸, 본문이면 탭 글자). 칸을 골랐거나 머리말·꼬리말·각주 안이면 받지 않는다. 입력기가 쓴 글쇠(229)는 확정한 뒤 제 이름으로 다시 온다.
   */
  function slotKey(e: KeyboardEvent): boolean {
    if (!onslotkey || e.key !== 'Tab' || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey) return false;
    if (tables?.selection || tables?.coming || (editor.quiet && editor.zoneKind && editor.zoneKind !== 'textBox')) return false;
    e.preventDefault();
    e.stopPropagation();
    // 다시 듣는 중이면 지금의 조합은 이 Tab 뒤에 시작한 것이라 두어야 한다.
    if (!turning) commitComposition(true);
    typing = false;
    onslotkey(e.shiftKey, () => listen(e, false, true));
    return true;
  }

  // 글 선택이 새로 생기면(누르기·Shift+화살표·모두 고르기 따위) 칸 선택을 푼다. 칸을 넘는 끌기 중에 남은 글 선택은 그대로 둔다.
  let hadTextSel = false;
  $effect(() => {
    const now = editor.hasSelection;
    untrack(() => {
      if (now && !hadTextSel && !cellDragging && collapsing === 0 && tables?.selection) tables.clear();
    });
    hadTextSel = now;
  });

  // 고른 칸의 글을 미리 읽어 둔다(복사 사건 안에서 표까지 바로 쓰려고).
  $effect(() => {
    const c = cells;
    void [tables?.selection, editor.revision];
    untrack(() => c?.watch());
    return () => c?.stop();
  });

  /** 입력기 사건 하나를 상태 기계에 넣고 나온 일을 한다. */
  function feed(ev: InputEv, native?: Event): void {
    if (ev.t !== 'blur') lastInputAt = performance.now();
    if (ev.t === 'compositionend') emptied = ime.composing && ev.data === '' ? performance.now() : -Infinity;
    // 끝이 오지 않은 채 다음 조합이 시작됐다.
    if (ev.t === 'compositionstart') {
      endWith();
      guess = null;
    }
    // 다른 문서로 가 숨은 칸에는 끝(compositionend)이 오지 않고 확정 글만 온다.
    if ((ending || guess) && ev.t === 'beforeinput' && ev.inputType === 'insertFromComposition' && ev.data && document.activeElement !== ta) {
      ime = { ...initialIme(), again: ev.data };
      return ending || !guess ? endWith(ev.data) : amend(guess, ev.data, true);
    }
    const r = stepIme(ime, ev, isMac);
    ime = r.s;
    if (r.preventDefault) native?.preventDefault();
    for (const o of r.out) run(o, native instanceof KeyboardEvent ? native : undefined);
  }

  /** 힘준 확정이 기다리던 글을 정한다. */
  function endWith(text = ending?.text ?? ''): void {
    const e = ending;
    ending = null;
    e?.end(text);
  }

  /** 줄의 이 차례에 선 커서 자리를 `g`에 적는다. */
  function mark(g: { at: TextPos | null }): void {
    void editor.inTurn(() => Promise.resolve(), (here) => (g.at = here));
  }

  /** 넣어 둔 글(`guess`)을 이어진 조합의 글로 고쳐 쓴다. 그사이 커서가 옮겨 갔으면 그 글은 두고, 확정한 글만 커서 자리에 넣는다. */
  function amend(g: { text: string; at: TextPos | null }, text: string, last: boolean): void {
    if (last) guess = null;
    if (text === '' || text === g.text) return;
    const old = g.text;
    g.text = text;
    void editor.inTurn(() => Promise.resolve(), (here) => {
      const there = here !== null && g.at !== null && samePos(here, g.at) && !editor.turnSpot.held;
      if (there) for (const _ of old) editor.dispatch({ kind: 'backspace' });
      if (!there && !last) return;
      editor.dispatch({ kind: 'type', text });
      mark(g);
    });
  }

  function run(o: ImeOut, key?: KeyboardEvent): void {
    if (guess && (o.o === 'compose' || o.o === 'commit')) return amend(guess, o.text, o.o === 'commit');
    if (ending && o.o !== 'clear') {
      if (o.o === 'compose') {
        if (o.text !== '') ending.text = o.text;
        return;
      }
      if (o.o === 'commit') return endWith(o.text);
      endWith();
    }
    if (o.o === 'compose' || o.o === 'commit' || o.o === 'type' || o.o === 'paste') {
      if (!turning) dropPicture();
      typing = true;
      // 앞선 붙이기가 칸을 고르더라도 뒤에 친 글이 그것을 푼다.
      if (o.o !== 'paste' && tables?.coming) tables.clear();
    }
    switch (o.o) {
      case 'compose': editor.dispatch({ kind: 'compose', text: o.text, ...(o.erased && { erased: true }) }); break;
      case 'commit':
      case 'type': commits++; editor.dispatch({ kind: 'type', text: o.text }); break;
      case 'paste': if (!cells?.paste({ text: o.text, html: pastedHtml })) editor.dispatch({ kind: 'paste', text: o.text }); break;
      case 'clear': if (ta) ta.value = ''; break;
      case 'key': {
        if (!key) break;
        const it = editIntent(key, isMac, { inCell: editor.inCell });
        // 복사·잘라내기는 copy·cut 사건이 클립보드에 넣는다(여기서 막으면 사건이 오지 않는다).
        if (it === null || it === 'copy') break;
        if (it === 'swallow') {
          key.preventDefault();
          key.stopPropagation();
          break;
        }
        if (it.kind === 'cut') break;
        key.preventDefault();
        key.stopPropagation();
        typing = !['move', 'selectAll', 'undo', 'redo'].includes(it.kind);
        if (it.kind === 'selectAll') tables?.clear();
        editor.dispatch(it);
        break;
      }
    }
  }

  /**
   * 입력기가 조합 중이면 확정하게 한다(입력칸에서 초점을 뺐다가 돌려준다. 확정 글은 compositionend로 들어온다).
   * `force`(닫기·앱 끝내기·누르기): 그 자리에서 확정이 오지 않으면(WebKitGTK는 초점이 나갔다 와도 조합을 끝내지 않는다)
   * 조합 글의 차례를 줄에 잡아 두고 입력기의 끝을 기다린다. 글이 밀렸으면 확정이 이 부름보다 늦게 온다. 끝내 오지 않으면 아는 글을
   * 넣고, 입력기가 같은 글로 늦게 보내는 확정은 버린다. 그동안 칸은 비우지 않는다: 조합이 살아 있는 칸을 비우면 웹킷이 고를 곳을
   * 잃어, 초점을 옮길 때까지 뒤에 치는 글이 모두 사라진다. 지금 저장(Ctrl+S)은 힘주지 않는다(그 글쇠에서 입력기가 먼저 확정하고,
   * 조합이 이어지는 입력기에서 글이 두 번 들어갈 수 있어서).
   * `pressed`: 종이를 누른 때. WebKitGTK에서는 입력기가 누르기 앞에 이미 확정했으므로(src-tauri의 ime.rs) 초점을 빼지 않는다. 빼면
   * 그사이 시작한 다음 글자가 끊긴다.
   */
  export function commitComposition(force = false, pressed = false): void {
    const split = force && onGtk && performance.now() - emptied < SPLIT_MS;
    if ((!ime.composing && ime.held === '' && !split) || !ta || ending) return;
    const pending = split ? '' : editor.composing;
    const before = commits;
    if (!pressed || !onGtk) {
      // 초점은 바로 돌아온다: 누르고 있는 글쇠는 그대로 종이의 것이다.
      const key = mine;
      ta.blur();
      focusInput();
      mine = key;
    }
    if (!force || commits !== before || (pending === '' && !split)) return;
    let end!: (text: string) => void;
    const later = new Promise<string>((r) => (end = r));
    const wait = (ending = { text: pending, end });
    commits++;
    editor.dispatch({ kind: 'type', text: pending, later });
    lastInputAt = performance.now();
    const [quiet, max] = pressed && !split ? END_PRESSED_MS : END_MS;
    const spot: { at: TextPos | null } = { at: null };
    mark(spot);
    void waitInputQuiet(quiet, max).then(() => {
      if (ending !== wait) return;
      ime = { ...initialIme(), again: wait.text };
      if (wait.text !== '') guess = Object.assign(spot, { text: wait.text });
      endWith();
    });
  }

  /** 머리말·꼬리말 안의 Esc는 본문으로 나온다. 조합 중이면 입력기의 몫이다(조합만 풀린다). */
  function leaveKey(e: KeyboardEvent): boolean {
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
    if (e.key !== 'Escape' || !plain || !editor.zoneKind || inIme(e) || e.keyCode === 229) return false;
    e.preventDefault();
    e.stopPropagation();
    typing = false;
    if (onleave) onleave();
    else void editor.leaveZone();
    return true;
  }

  /** 남의 조합이 거둬 간 초점을 되찾는다(두면 뒤에 치는 글이 갈 곳을 잃는다). */
  function onblur(): void {
    focused = false;
    mine = null;
    feed({ t: 'blur' });
    if (!stray) return;
    stray = false;
    setTimeout(() => document.activeElement === document.body && focusInput());
  }

  /**
   * 글쇠. 한글 입력 상태에서는 Ctrl/Cmd를 누른 글쇠도 `keyCode` 229('Process')로 올 수 있다. 상태 기계는 229를
   * 입력기 몫으로 버리므로, 조합 중이 아니고 Ctrl/Cmd가 눌린 229는 곧바로 글쇠 의도로 읽는다(글자는 e.code로).
   */
  function onkeydown(e: KeyboardEvent): void {
    lastInputAt = performance.now();
    stray = e.isComposing && !ime.composing && !ending;
    const byIme = inIme(e) || e.keyCode === 229;
    // 입력기가 놓은 글쇠가 왔으면 앞의 빈 끝은 나뉜 확정이 아니라 조합을 지운 것이다.
    if (!inIme(e) && settles(e)) emptied = -Infinity;
    if (heldOutside(e)) mine = null;
    else if (!repeats(e) && (byIme || HOLDS.has(e.key))) mine = blocked ? null : byIme ? 'ime' : e.key;
    if (blocked) return;
    if (guardUntil !== 0) {
      const until = guardUntil;
      guardUntil = 0;
      const bare = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
      if (e.key === 'Enter' && bare && !byIme && performance.now() < until && editor.hasSelection) {
        // 삼킨 누름은 종이의 것이 아니다: 누르고 있는 되풀이도 버린다.
        mine = null;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
    }
    const taken = !byIme && ime.held === '' && !!aside?.(e);
    if (taken) mine = null;
    // 입력기가 쥔 글쇠는 버리지 않는다(조합이 깨진다).
    if (taken || (repeats(e) && !byIme && HOLDS.has(e.key) && mine !== e.key && mine !== 'ime')) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    // 맥의 고쳐 쓰기: 입력기가 놓은 글쇠면 들고 있던 글자부터 끝맺는다. Backspace는 그 글자를 지우는 것으로 끝난다.
    if (ime.held !== '' && settles(e)) {
      feed({ t: 'settle', erase: e.key === 'Backspace' && !e.ctrlKey && !e.metaKey && !e.altKey }, e);
      if (e.defaultPrevented) return void e.stopPropagation();
    }
    // 글자만 붙이기: Ctrl+Shift+V(맥은 Cmd+Shift+V). 브라우저의 붙여넣기 사건으로 이어지지 않게 여기서 막는다.
    if (e.shiftKey && !e.altKey && (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && (e.code === 'KeyV' || e.key.toLowerCase() === 'v')) {
      e.preventDefault();
      e.stopPropagation();
      return pastePlain();
    }
    // 서식까지 붙이기: Ctrl+Alt+V(맥은 Cmd+Option+V). 맥의 Option은 `key`를 바꾸므로 글자는 `code`로도 읽는다.
    if (e.altKey && !e.shiftKey && (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && shortcutLetter(e) === 'v') {
      e.preventDefault();
      e.stopPropagation();
      return pasteRich();
    }
    // 한자 바꾸기: 한글의 F9와 자판의 한자 글쇠. 입력기가 제 한자 목록을 띄우는 조합 중에는 넘긴다.
    if (!inIme(e) && onhanja && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && (e.key === 'F9' || e.key === 'HanjaMode')) {
      e.preventDefault();
      e.stopPropagation();
      return void onhanja();
    }
    if (pictureKey(e)) return;
    if (slotKey(e)) return;
    if (tableKey(e)) return;
    if (leaveKey(e)) return;
    // 조합 중 쪽 나누기: 입력기가 먼저 확정하지 않고 글쇠를 넘긴 때다. 조합을 확정해 줄에 넣은 뒤 나눈다(모양 단축키와 같은 길).
    // 확정 뒤 같은 글쇠가 한 번 더 와도 이미 나뉜 문단 맨 앞이라 아무 일도 없다.
    if (e.isComposing || ime.composing) {
      const it = editIntent(e, isMac, { inCell: editor.inCell });
      if (it !== null && typeof it === 'object' && it.kind === 'pageBreak') {
        e.preventDefault();
        e.stopPropagation();
        commitComposition(true);
        editor.dispatch(it);
        return;
      }
      // 낱말·줄 이동과 지우기도 조합 글부터 넣는다. 입력기가 쓴 글쇠(229)는 확정한 뒤 제 이름으로 다시 오므로 그때 듣는다.
      const far = e.keyCode === 229 ? null : farKey(e);
      if (far) {
        e.preventDefault();
        e.stopPropagation();
        commitComposition(true);
        typing = far.kind !== 'move';
        editor.dispatch(far);
        return;
      }
    }
    if (!e.isComposing && !ime.composing && e.keyCode === 229 && (e.ctrlKey || e.metaKey)) {
      run({ o: 'key', e: { key: e.key, keyCode: e.keyCode } }, e);
      return;
    }
    feed({ t: 'keydown', key: e.key, keyCode: e.keyCode, isComposing: e.isComposing }, e);
  }

  function oninput(e: Event): void {
    const { inputType, isComposing } = e as unknown as InputEvent;
    if (blocked) {
      // 조합이 끝나면 비운다(`commitComposition`: 살아 있는 조합의 칸을 비우면 막힘이 풀린 뒤의 글이 사라진다).
      if (ta && !isComposing) ta.value = '';
      return;
    }
    feed({ t: 'input', inputType, isComposing }, e);
  }

  /**
   * 복사·잘라내기. 줄이 비었고 선택 글을 이미 갖고 있으면 사건 안에서 바로 넣는다(동기 길). 선택 넓히기가 아직 줄에 있거나
   * 날고 있으면(Shift+→ 직후 Ctrl+C) 지금 가진 글은 옛 선택의 것이므로, 줄이 빈 뒤의 선택 글을 비동기 길
   * (navigator.clipboard)로 쓴다. 잘라내기는 복사가 끝난 뒤, 그동안 선택이 바뀌지 않았을 때만 지운다.
   */
  function onclip(e: ClipboardEvent, cut: boolean): void {
    // 부채가 펼쳐진 동안 잘라내기는 문서를 고치므로 막는다(복사는 그대로).
    if (blocked && cut) return void e.preventDefault();
    // 칸을 골랐으면 칸의 글이다(글 선택과 배타). 읽어 둔 것이 있으면 바로, 없으면 아래 비동기 길로 쓴다.
    const inCells = !!cells && !!tables?.selection;
    if (inCells && e.clipboardData && cells?.copyNow(e.clipboardData, cut)) return void e.preventDefault();
    const now = inCells ? null : editor.copyTextNow();
    if (now !== null && e.clipboardData) {
      e.preventDefault();
      e.clipboardData.setData('text/plain', now);
      noteCopy(now, false, { rich: editor.copyRich() });
      if (cut) editor.dispatch({ kind: 'cut' });
      return;
    }
    // 줄이 비었는데 선택이 없으면 복사할 것이 없다.
    if (editor.quiet && !editor.hasSelection && !inCells) return;
    e.preventDefault();
    void copyLater(cut, (t) => navigator.clipboard.writeText(t)).catch(() => cells?.failed());
  }

  /** 줄이 빈 뒤의 선택 글이나 고른 칸의 글을 `write`로 쓰는 비동기 길(사건 길과 오른쪽 단추 메뉴가 함께 쓴다). */
  function copyLater(cut: boolean, write: (t: string) => Promise<void>): Promise<boolean> {
    const done = cells?.copies ? cells.copyLater(cut, write).done : copySelection(cut, write);
    return jobs ? jobs.track(done) : done;
  }

  function copySelection(cut: boolean, write: (t: string) => Promise<void>): Promise<boolean> {
    const copy = new LateCopy(write);
    const text = editor.copyText();
    copy.rich = editor.copyRich();
    return copy.follow(text, writeSelection(editor, text, copy.write, cut), editor.whenLeft());
  }

  // ---- 오른쪽 단추 메뉴(PaperMenu) ----
  /** 커서를 옮기거나 모두 고른다: 치는 중 표시를 풀고 줄에 넣는다. */
  export function moveFromMenu(i: Intent): void {
    typing = false;
    editor.dispatch(i);
  }

  /** 메뉴의 복사·잘라내기. 쓸 글이 없었으면 false, 쓰지 못하면 던진다(그때는 지우지 않는다). */
  export function copyFromMenu(cut: boolean, write: (t: string) => Promise<void>): Promise<boolean> {
    if (cut) typing = true;
    return copyLater(cut, write);
  }

  /** 메뉴의 붙여넣기. 뒤에 친 글은 그 뒤에 들어간다. 붙일 글이 없으면 `none`을 부른다. */
  export function pasteFromMenu(none: () => void): void {
    const later = fromBoard(notReady, none);
    lastInputAt = performance.now();
    dropPicture();
    typing = true;
    if (!cells?.paste({ text: '', html: '' }, later)) editor.dispatch({ kind: 'paste', text: '', later });
  }

  /** 글자만 붙이기: 칸 묶음이어도 글로 커서 자리에 넣는다(칸 고르기는 푼다). */
  function pastePlain(rich?: { known: Copied | null }): void {
    commitComposition(true);
    dropPicture();
    tables?.clear();
    typing = true;
    editor.dispatch({ kind: 'paste', text: '', later: fromBoard(notReady, noText, true), rich });
  }

  /**
   * 서식까지 붙이기: 이 앱이 마지막으로 복사한 글이면 글자·문단 모양까지 넣는다(`pasteRich`). 표의 칸을 복사했으면 여느 붙여넣기다.
   * 그 복사가 아직 쓰는 중이면 무엇을 복사했는지는 제 차례에 온 것이 안다.
   */
  export function pasteRich(): void {
    const later = cells && copyInFlight(notReady, noText);
    if (later) {
      commitComposition(true);
      dropPicture();
      typing = true;
      cells?.paste({ text: '', html: '' }, later, true);
      return;
    }
    const known = lastCopy();
    if (!known?.cells) return pastePlain({ known });
    commitComposition(true);
    pasteFromMenu(noText);
  }
  const noText = (): void => cells?.noText(isMac);
  const notReady = (): void => cells?.notReady();

  /** 붙여넣기 사건의 HTML(표가 있는지만 본다. 문서나 화면에 넣지 않는다). */
  let pastedHtml = '';

  /**
   * 붙여넣기. 앞선 복사가 아직 클립보드에 쓰는 중이면(Ctrl+C 곧바로 Ctrl+V) 체계 클립보드는 옛 글이므로, 그 복사의 글을
   * 붙인다(복사 물음이 줄에서 앞서므로 차례가 지켜진다). 그 글이 없으면 사건의 글.
   */
  function onpaste(e: ClipboardEvent): void {
    if (blocked) return void e.preventDefault();
    // 글 없이 그림 파일만 있으면 그림으로 넣는다(글이 있으면 지금처럼 글).
    const files = pictures && onpictures ? clipboardPictures(e) : [];
    if (files.length > 0) {
      e.preventDefault();
      lastInputAt = performance.now();
      dropPicture();
      onpictures?.(files);
      return;
    }
    const text = clipboardText(e);
    const later = copyInFlight(notReady, text);
    sawClipboard(text);
    const html = cells ? (e.clipboardData?.getData('text/html') ?? '') : '';
    if (!later && text === '' && cells && wordless()) {
      // 그림만 든 칸처럼 글이 없는 칸을 복사했다.
      commitComposition(true);
      dropPicture();
      typing = true;
      e.preventDefault();
      cells.paste({ text, html });
      return;
    }
    if (!later) {
      pastedHtml = html;
      feed({ t: 'paste', text }, e);
      pastedHtml = '';
      return;
    }
    e.preventDefault();
    if (!cells?.paste({ text, html }, later)) editor.dispatch({ kind: 'paste', text, later });
  }

  // ---- 종이 누르기·끌기 ----
  /** 스크롤바 위가 아닌가. */
  function onPaper(e: MouseEvent, el: HTMLElement): boolean {
    const r = el.getBoundingClientRect();
    const sbV = el.offsetWidth - el.clientWidth;
    const sbH = el.offsetHeight - el.clientHeight;
    return !((sbV > 0 && e.clientX > r.right - sbV) || (sbH > 0 && e.clientY > r.bottom - sbH));
  }

  function content(e: MouseEvent, el: HTMLElement): { x: number; y: number } {
    const r = el.getBoundingClientRect();
    return { x: e.clientX - r.left + el.scrollLeft, y: e.clientY - r.top + el.scrollTop };
  }

  /** 누르기·끌기를 끝낸다. */
  function letGo(): void {
    footerPress = null;
    tracker.up();
    tables?.release();
    awaited = null;
    cellDragging = false;
    dragging = false;
  }

  $effect(() => {
    const el = scroller;
    if (!el) return;
    /** 이 점이 든 쪽과 쪽 좌표. `toPage`는 쪽 밖의 점을 가장 가까운 쪽 끝으로 당기므로, 쪽 밖이면 null로 가른다. */
    const pageAt = (p: { x: number; y: number }) => {
      const at = toPage(places, p.x, p.y);
      const pl = at ? places.find((q) => q.page === at.page) : undefined;
      const inside =
        !!pl && p.x >= pl.left && p.x <= pl.left + (pl.width ?? Infinity) && p.y >= pl.top && p.y <= pl.top + (pl.height ?? Infinity);
      return inside ? at : null;
    };
    /** 마지막으로 종이를 누른 자리(창 좌표). 도구가 가져간 누름과 끌기는 두 번 누르기로 치지 않는다. */
    let pressed: { x: number; y: number } | null = null;
    const forget = () => (pressed = null);
    const down = (e: PointerEvent) => {
      // 부채가 펼쳐진 동안은 종이를 눌러도 커서·고르기를 바꾸지 않는다. 겹친 종이 손잡이(data-fan-handle)는 종이가 아니다. 다른 단추(맥락 도구 등)는 스스로 pointerdown을 멈춘다.
      if (blocked || (e.target instanceof Element && e.target.closest('[data-fan-handle]'))) return;
      if (!onPaper(e, el)) return;
      // 오른쪽·가운데 단추는 글을 이어 칠 수 있게 초점만 둔다(커서와 고른 글은 그대로, 조합도 끊지 않는다). 맥의 Ctrl+누르기도 오른쪽 단추다.
      if (e.button !== 0 || (isMac && e.ctrlKey)) return void focusInput();
      // 조합 중이면 누르기 앞에 확정한다. 초점은 입력칸에 둔다.
      guardUntil = 0;
      commitComposition(true, true);
      focusInput();
      const p = content(e, el);
      const on = pageAt(p);
      const at = e.shiftKey ? null : on;
      const margin = (on && zones?.at(on.page, on.y)) ?? null;
      /** 들어가 있는 머리말·꼬리말의 여백을 눌렀다: 그림·표·쪽 번호 판을 거치지 않고 그 안에 커서를 놓는다. */
      const within = margin !== null && editor.zoneKind === margin;
      // 링크를 여는 누름이면 여백의 다른 일(쪽 번호 판, 두 번 눌러 들어가기)은 하지 않는다: 초점이 링크 카드에 있어야 한다.
      const opening = opensLink(e, isMac);
      pressed = opening ? null : at && { x: e.clientX, y: e.clientY };
      // 누른 점을 덮는 그림이 있으면 고르고 글 자리로 가지 않는다. 아니면 고르기를 풀고 지금처럼.
      if (pictures) {
        const hit = at && !within ? pictures.pick(at.page, at.x, at.y) : null;
        if (hit) {
          if (editor.zoneKind) void editor.leaveZone();
          pictures.select(hit.at);
          return;
        }
        dropPicture();
      }
      typing = false;
      const i = tracker.down(p.x, p.y, e.shiftKey, places);
      // 글 커서를 놓으며 칸 선택을 푼다. 누른 점이 든 표를 기억해 끌기가 칸을 넘는지 본다.
      if (tables) {
        tables.clear();
        if (i && !within) tables.press(i.page, i.x, i.y);
        cellDragging = false;
      }
      // 아래 여백은 뗄 때 정한다(끌기의 시작일 수 있다).
      footerPress = i?.kind === 'place' && at && !within && !opening && footer?.has(at.page, at.y) ? i : null;
      if (i && !footerPress) editor.dispatch(i.kind === 'place' && margin ? { ...i, zone: margin } : i);
    };
    /**
     * 줄에 남은 누르기·끌기가 끝난 뒤 글 선택을 그 닻(누른 자리)으로 거둔다. 뒤에 친 글은 거둔 자리에 들어간다. 표 뒤에 깔린 글상자의
     * 글이 눌렸으면 누른 칸의 처음(`cell`)으로 간다.
     */
    const gather = (cell: TextPos | null) => {
      const ed = editor;
      const at = cell && ed.follow(cell);
      let after: Promise<unknown> = Promise.resolve();
      collapsing++;
      void ed
        .inTurn(async () => {}, () => {
          const to = ed.zoneKind === 'textBox' ? at?.at() : (ed.selection?.anchor ?? ed.caret?.pos);
          if (to) after = ed.caretAt(to);
        })
        .then(() => after)
        .finally(() => {
          at?.release();
          collapsing--;
        });
    };
    /**
     * 되돌리거나 줄·칸을 넣은 직후라 표 목록이 아직 옛것이면, 끌기가 칸을 넘었는지 새 목록이 온 뒤 줄의 제 차례에 정한다. 그때까지의
     * 끌기는 마지막 점만 보고(`awaited`), 뒤에 누른 글쇠는 그 뒤에 듣는다. 목록이 끝내 오지 않았는데 끈 두 점이 한 칸(이나 표 밖)이 아니면 글도 고르지 않고
     * 알린다: 뒤에 누른 Delete가 고르지도 않은 글을 지운다.
     */
    const dragLater = (from: Point, to: PointerIntent) => {
      const [ts, ed, mine] = [tables!, editor, (awaited = { to })];
      const n = ts.moment();
      let words = true;
      const known = async (here: TextPos | null) => {
        if ((await ts.whenFresh(ed.revision)) || !here || !ed.inCell) return;
        const { page, x, y } = mine.to;
        const to = await ed.peek(page, x, y);
        words = to !== null && sameCell(here, to.pos);
      };
      void ts.comes(
        ed.inTurn(known, () => {
          const cell = ts.chooseDrag(n, from, mine.to);
          if (cell) gather(cell);
          else if (words) ed.dispatch(mine.to);
          else {
            ts.lose(n);
            ontablelate?.();
          }
          if (awaited !== mine) return;
          awaited = null;
          cellDragging = cell !== null;
        }),
      );
    };
    const move = (e: PointerEvent) => {
      const p = content(e, el);
      const i = tracker.move(p.x, p.y, places);
      if (!i) {
        // 아래 여백과 글상자의 테두리 위에서는 누를 수 있는 곳임을 커서로 보인다.
        const at = !blocked && e.buttons === 0 && e.target instanceof Node && el.contains(e.target) ? pageAt(p) : null;
        const edge = at && pictures?.pick(at.page, at.x, at.y)?.box;
        el.style.cursor = edge ? 'move' : at && footer?.has(at.page, at.y) && editor.zoneKind !== 'footer' ? 'pointer' : '';
        return;
      }
      pressed = null;
      if (footerPress) {
        editor.dispatch(footerPress);
        footerPress = null;
      }
      dragging = true;
      if (awaited) return void (awaited.to = i);
      const how = tables?.dragTo(i.page, i.x, i.y);
      if (how && typeof how !== 'string') return dragLater(how, i);
      if (how === 'cells') {
        // 칸 선택으로 바뀌었다: 끌던 글 선택은 거둔다(누른 자리에 커서). 글 선택 끌기는 더 보내지 않는다.
        if (!cellDragging) {
          cellDragging = true;
          gather(tables?.pressedAt ?? null);
        }
        return;
      }
      editor.dispatch(i);
    };
    const up = (e: PointerEvent) => {
      const f = footerPress;
      if (f && e.type === 'pointerup') {
        if (editor.zoneKind) void editor.leaveZone();
        footer?.open(f.page, f.x, f.y);
      }
      letGo();
    };
    // 여백 두 번 누르기: 앞선 두 누름은 이미 제 길(커서 놓기·쪽 번호 판)로 갔다. 한 번 누르기를 늦추지 않으려고 뒤늦게 덮는다.
    const twice = (e: MouseEvent) => {
      const was = pressed;
      pressed = null;
      if (!zones || blocked || e.button !== 0 || e.shiftKey || !was || Math.hypot(e.clientX - was.x, e.clientY - was.y) > 6) return;
      const at = pageAt(content(e, el));
      const which = at && zones.at(at.page, at.y);
      // 이미 그 안이면 앞선 누름이 커서를 놓았다.
      if (at && which && editor.zoneKind !== which) zones.enter(at.page, which, at.x, at.y);
    };
    // 초점·글 선택이 종이로 옮겨 가지 않게 mousedown의 기본 동작을 막는다(pointerdown을 막으면 이 사건이 오지 않는 쪽이 있다).
    const nofocus = (e: MouseEvent) => {
      if (onPaper(e, el)) e.preventDefault();
    };
    // 맥의 웹뷰는 오른쪽을 누르면 가장 가까운 낱말을 스스로 고른다. 초점은 입력칸에 있는데 글이 들어갈 자리만 종이의 글로 옮겨 가,
    // 글쇠로 하는 지우기는 되고 입력기가 넣는 글자는 사라진다. 고르기를 막고, 다른 길로 옮겨 갔어도 곧바로 입력칸으로 되돌린다.
    const nopick = (e: Event) => {
      if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) e.preventDefault();
    };
    const regain = () => {
      const at = document.activeElement === ta ? document.getSelection()?.anchorNode : null;
      if (ta && at && !at.contains(ta)) ta.setSelectionRange(ta.value.length, ta.value.length);
    };
    // 그 고르기로 초점까지 빠졌을 때만 되돌려 놓는다(메뉴는 App이 막는다).
    const menu = () => {
      const now = document.activeElement;
      if (!blocked && (now === null || now === document.body || now === el)) focusInput();
    };
    // 부채가 펼쳐진 동안의 끌어 놓기(그림 넣기)는 아래(쪽 보기)로 내려보내지 않는다.
    const nodrop = (e: DragEvent) => {
      if (!blocked) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    // 스크롤 상자가 직접 초점을 받으면(탭을 연 직후 등) 입력칸으로 넘긴다. PageUp/PageDown은 입력칸에서 올라와 그대로 듣는다.
    const refocus = (e: FocusEvent) => {
      if (e.target === el) focusInput();
    };
    el.addEventListener('pointerdown', forget, true);
    el.addEventListener('pointerdown', down);
    el.addEventListener('dblclick', twice);
    el.addEventListener('mousedown', nofocus);
    el.addEventListener('contextmenu', menu);
    el.addEventListener('selectstart', nopick);
    document.addEventListener('selectionchange', regain);
    el.addEventListener('focusin', refocus);
    el.addEventListener('drop', nodrop, true);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
    if (document.activeElement === document.body || document.activeElement === null || document.activeElement === el) {
      untrack(focusInput);
    }
    return () => {
      el.removeEventListener('pointerdown', forget, true);
      el.removeEventListener('pointerdown', down);
      el.removeEventListener('dblclick', twice);
      el.removeEventListener('mousedown', nofocus);
      el.removeEventListener('contextmenu', menu);
      el.removeEventListener('selectstart', nopick);
      document.removeEventListener('selectionchange', regain);
      el.removeEventListener('focusin', refocus);
      el.removeEventListener('drop', nodrop, true);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      el.style.cursor = '';
      footerPress = null;
      tracker.up();
    };
  });
</script>

<!-- 입력칸 하나가 글쇠·입력기·클립보드를 모두 받는다. 후보 창이 커서 곁에 뜨도록 커서 자리로 옮긴다(화면 밖이면 가까운 가장자리). -->
<textarea
  bind:this={ta}
  class="surface"
  aria-label="문서 편집"
  spellcheck="false"
  autocomplete="off"
  autocapitalize="off"
  wrap="off"
  rows="1"
  style:left="{box?.left ?? 0}px"
  style:top="{boxTop}px"
  style:height="{box?.height ?? 16}px"
  style:font-size="{(box?.height ?? 16) * 0.75}px"
  onfocus={() => (focused = true)}
  {onblur}
  oncompositionstart={() => !blocked && feed({ t: 'compositionstart' })}
  oncompositionupdate={(e) => !blocked && feed({ t: 'compositionupdate', data: e.data }, e)}
  oncompositionend={(e) => (blocked ? ta && (ta.value = '') : feed({ t: 'compositionend', data: e.data }, e))}
  onbeforeinput={(e) => (blocked ? e.preventDefault() : feed({ t: 'beforeinput', inputType: e.inputType, data: e.data, isComposing: e.isComposing }, e))}
  oninput={oninput}
  readonly={frozen}
  {onkeydown}
  {onpaste}
  oncopy={(e) => onclip(e, false)}
  oncut={(e) => onclip(e, true)}
></textarea>

<style>
  .surface {
    position: absolute;
    width: 2px;
    min-height: 0;
    margin: 0;
    padding: 0;
    border: 0;
    outline: none;
    resize: none;
    overflow: hidden;
    opacity: 0;
    pointer-events: none;
    background: transparent;
    color: transparent;
    caret-color: transparent;
    line-height: 1;
    white-space: pre;
    z-index: 1;
  }
</style>

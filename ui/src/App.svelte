<script lang="ts">
  // 실제 화면: 열린 문서 없음(처음 화면) · 여는 중 · 열기 실패 · 쪽 보기, 그리고 문서 알약(탭)과 입력 막대.
  // 주소 뒤 ?theme=aurora|holo  ?effects=full|calm|plain  ?open=<파일>(브라우저 전용: 개발 서버의 픽스처 폴더 안 파일, 여러 개 가능)
  import { onMount, tick } from 'svelte';
  import { isTauri } from '@tauri-apps/api/core';
  import { appInfo, backend, type AppInfo } from './lib/backend';
  import { DocsStore } from './lib/docs/docs.svelte';
  import { keyAction, type KeyAction } from './lib/keys';
  import { onDragHover } from './lib/native';
  import Stage from './lib/stage/Stage.svelte';
  import { stageGlyphs } from './lib/stage/glyphs';
  import DocView, { type ViewState } from './lib/view/DocView.svelte';
  import DocPills from './lib/chrome/DocPills.svelte';
  import InputBar from './lib/chrome/InputBar.svelte';
  import Welcome from './lib/chrome/Welcome.svelte';
  import OpeningCard from './lib/chrome/OpeningCard.svelte';
  import OpenError from './lib/chrome/OpenError.svelte';
  import { pillStatus as openPillStatus } from './lib/chrome/openText';
  import { attentionNotice, cardLines, needsAttention, pillStatus as savePillStatus } from './lib/chrome/saveText';
  import { NOT_EDITABLE_TEXT, type DocStatus } from './lib/protocol';
  import type { Glyph } from './lib/stage/Stage.svelte';

  const store = new DocsStore(backend);
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

  let started = $state(false);
  let dragging = $state(false);
  let barText = $state('');
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let info = $state<AppInfo | null>(null);
  let connError = $state(false);
  let innerWidth = $state(1440);
  let docView = $state<ReturnType<typeof DocView>>();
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
  const glyphs = $derived.by<Glyph[]>(() => {
    if (!tab) return [{ text: '빛글', size: 430, left: -32, top: 575, vertical: true, lineHeight: 270 }];
    if (tab.status.state === 'ready') {
      const total = tab.pages?.length ?? tab.status.pageCount;
      return stageGlyphs(tab.name, pageNumbers[tab.docId] ?? tab.view.page + 1, total).map(fitPageGlyph);
    }
    // 여는 중·실패: 쪽 글자는 아직 뜻이 없으니 이름만.
    return stageGlyphs(tab.name, 1, 1).filter((g) => g.vertical);
  });
  // 지금 문서의 알약에만 저장 상태가 보인다. 다른 알약은 이름만(여는 중·열지 못함·주의가 필요한 상태만 글이 붙는다).
  const pills = $derived(
    store.tabs.map((t) => {
      const current = t.docId === store.activeId;
      const saveText = savePillStatus(t.status);
      const status = t.status.state !== 'ready' ? openPillStatus(t.status) : current || needsAttention(t.status) ? saveText : undefined;
      const lines = cardLines(t.status);
      return {
        id: t.docId,
        name: t.name,
        status,
        detail: openPillStatus(t.status),
        save:
          current && t.status.state === 'ready'
            ? { ...lines, canSaveAs: lines.canSaveAs && isTauri(), attention: needsAttention(t.status) }
            : undefined,
      };
    }),
  );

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
      if (msg) {
        live = '';
        void tick().then(() => (live = msg));
      }
    }
    for (const id of gone) lastSeen.delete(id);
  });

  async function revertOriginal(docId: string) {
    try {
      await store.revertOriginal(docId);
    } catch (e) {
      onerr(e);
    }
  }

  async function saveAs(docId: string) {
    try {
      await store.saveAs(docId);
    } catch (e) {
      onerr(e);
    }
  }

  /** 입력 막대에서 글을 냈을 때: 고칠 수 없는 문서면 이유를 보인다. */
  function onbar() {
    const st = tab?.status;
    if (st?.state === 'ready' && !st.editable.editable) {
      say(st.editable.reason ? NOT_EDITABLE_TEXT[st.editable.reason] : '이 문서는 보기만 됩니다.', 5000);
    }
  }

  function say(msg: string, ms = 3000) {
    notice = msg;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), ms);
  }

  function onerr(e: unknown) {
    say(e instanceof Error ? e.message : '문서를 열지 못했습니다.', 6000);
  }

  async function openDialog() {
    try {
      const before = store.tabs.length;
      await store.openDialog();
      // 브라우저에는 파일 선택 창이 없다(앱에서만 열린다).
      if (!isTauri() && store.tabs.length === before) say('파일 선택 창은 앱에서만 열립니다.');
    } catch (e) {
      onerr(e);
    }
  }

  function focusViewSoon() {
    void tick().then(() => docView?.focus());
  }

  function onview(docId: string, v: ViewState) {
    const t = store.tabs.find((x) => x.docId === docId);
    if (!t) return;
    t.view.zoom = v.userZoom;
    t.view.scrollTop = v.scrollTop;
    t.view.page = v.page;
    pageNumbers[docId] = v.pageNumber;
  }

  function run(a: KeyAction): boolean {
    if (a === 'next') { store.next(); focusViewSoon(); return store.tabs.length > 1; }
    if (a === 'prev') { store.prev(); focusViewSoon(); return store.tabs.length > 1; }
    if (a === 'open') { void openDialog(); return true; }
    if (a === 'close') {
      if (!tab) return false;
      void store.close(tab.docId);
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

  function onkeydown(e: KeyboardEvent) {
    // 쪽 보기 스크롤 상자가 초점을 받았을 때 스스로 처리한 키(확대·PageUp/Down)는 다시 하지 않는다.
    if (e.defaultPrevented || e.isComposing) return;
    const a = keyAction(e, isMac);
    if (a !== null) {
      if (run(a)) e.preventDefault();
      return;
    }
    if (!tab || e.ctrlKey || e.metaKey || e.altKey) return;
    const st = tab.status.state;
    if (e.key === 'Escape' && (st === 'opening' || st === 'failed')) {
      e.preventDefault();
      void store.close(tab.docId);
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
      store.dispose();
      clearTimeout(noticeTimer);
    };
  });
</script>

<!-- 앱 어디에 놓아도 브라우저가 파일을 따라 열지 않게 한다(앱에서는 Rust가 받는다). -->
<svelte:window bind:innerWidth {onkeydown} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()} />

<Stage {glyphs} />

<div class="screen" data-state={!tab ? 'empty' : tab.status.state}>
  <header class="top">
    {#if tab}
      <DocPills
        docs={pills}
        currentId={store.activeId}
        onselect={(id) => { store.activate(id); focusViewSoon(); }}
        onnew={() => void openDialog()}
        onclose={(id) => void store.close(id)}
        onrevert={revertOriginal}
        onsaveas={saveAs}
        hint="Ctrl + Tab으로 다음 문서"
        alwaysNew
      />
    {:else}
      <div class="pill glass" role="status"><span class="dot"></span><b>빛글</b><span>열린 문서가 없습니다</span></div>
    {/if}
  </header>

  {#if !tab}
    {#if started}<Welcome onopen={() => void openDialog()} {dragging} />{/if}
  {:else}
    {@const st = tab.status}
    {#if st.state === 'opening'}
      <OpeningCard name={tab.name} elapsedMs={st.elapsedMs} stage={st.stage} oncancel={() => void store.close(tab.docId)} />
    {:else if st.state === 'failed'}
      <OpenError name={tab.name} message={st.error.message} onopen={() => void openDialog()} onclose={() => void store.close(tab.docId)} />
    {:else if tab.pages}
      {#key tab.docId}
        <DocView bind:this={docView} {backend} {tab} onview={(v) => onview(tab.docId, v)} onpageerror={(code) => void store.pageError(tab.docId, code)} onEdited={() => store.markEdited(tab.docId)} />
      {/key}
      <InputBar bind:value={barText} onsubmit={onbar} />
    {/if}
  {/if}

  <p class="note" role="status" aria-live="polite">{notice}</p>
  <p class="sr-only" aria-live="polite" data-testid="save-live">{live}</p>

  <footer class="ver" aria-label="백엔드 연결">
    {#if info}<span data-testid="version">{info.name} {info.version}</span>
    {:else if connError}<span data-testid="error">백엔드 연결 안 됨</span>{/if}
  </footer>
</div>

<style>
  .screen { position: fixed; inset: 0; z-index: 1; }
  .top { position: absolute; left: 29px; right: 29px; top: 29px; display: flex; justify-content: space-between; align-items: flex-start; z-index: 6; }
  .pill { height: 34px; padding: 0 17px 0 15px; border-radius: 17px; display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--sub); }
  .pill b { color: var(--text); font-size: 14px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--grad-diag); margin-right: 2px; }
  .note { position: absolute; left: 0; right: 0; bottom: 14px; margin: 0; min-height: 16px; text-align: center; font-size: 12px; color: var(--sub); z-index: 4; pointer-events: none; }
  :global([data-theme='aurora']) .note { color: rgba(255, 255, 255, 0.82); }
  .ver { position: absolute; right: 12px; bottom: 6px; font-size: 10px; color: var(--sub); opacity: 0.5; z-index: 1; pointer-events: none; }
</style>

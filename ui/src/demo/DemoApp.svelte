<script lang="ts">
  // 견본 화면(개발·촬영용). 주소 뒤 ?demo=doc|tabs|empty|view|fonts  ?theme=aurora|holo  ?effects=full|calm|plain
  // ?demo=view 는 가짜 백엔드로 여러 쪽 문서를 띄운다: &pages=120(쪽 수)  &mixed=1(가로 쪽 섞기)
  // ?demo=fonts 는 rhwp가 내는 font-family 목록으로 쪽 SVG를 그려 문서 글꼴 공급을 본다(앱과 같은 길: 정화 → 접두 → PageSlot).
  // 예전 ?state= 도 받는다.
  import { appInfo, type AppInfo } from '../lib/backend';
  import Stage from '../lib/stage/Stage.svelte';
  import Paper from '../lib/stage/Paper.svelte';
  import DocPills from '../lib/chrome/DocPills.svelte';
  import InputBar from '../lib/chrome/InputBar.svelte';
  import Island from '../lib/chrome/Island.svelte';
  import Suggestion from '../lib/chrome/Suggestion.svelte';
  import Welcome from '../lib/chrome/Welcome.svelte';
  import DocView, { type ViewState } from '../lib/view/DocView.svelte';
  import PageSlot from '../lib/view/PageSlot.svelte';
  import { SCENE_H, SCENE_W, buildSceneNodes } from './fontScenes';
  import { DocsStore } from '../lib/docs/docs.svelte';
  import { FakeBackend } from '../lib/backend.fake';
  import { stageGlyphs } from '../lib/stage/glyphs';
  import type { DocStatus, PageBox } from '../lib/protocol';
  import { cardLines, needsAttention, pillStatus as savePill } from '../lib/chrome/saveText';
  import { onDestroy } from 'svelte';
  import { demoDocs, demoHistory, demoMarks, docGlyphs, emptyGlyphs, gongmunHtml } from './samples';
  import './gongmun.css';

  type ScreenState = 'doc' | 'tabs' | 'empty' | 'view' | 'fonts' | 'save';
  const params = new URLSearchParams(location.search);
  const q = params.get('demo') ?? params.get('state');
  const screen: ScreenState = q === 'tabs' || q === 'empty' || q === 'view' || q === 'fonts' || q === 'save' ? q : 'doc';

  // ---- ?demo=view: 가짜 백엔드의 여러 쪽 문서 ----
  const A4 = { w: 793.7, h: 1122.5 };
  const pageTotal = Math.max(1, Math.min(2000, Number(params.get('pages')) || 12));
  const mixed = params.get('mixed') === '1';
  const LINES = [
    '1. 관련: 가람교육지원청 초등교육과-1234(2026. 11. 20.)',
    '2. 2027학년도 방과후학교 운영 계획을 아래와 같이 제출하여 주시기 바랍니다.',
    '가. 제출 기한: 2026. 12. 18.(금)',
    '나. 제출 방법: 업무관리시스템 공문 회신',
    '다. 제출 서류: 운영 계획서 1부, 강좌 편성표 1부',
    '3. 기한 내 제출이 어려운 경우 사전에 담당 부서로 알려 주시기 바랍니다.',
  ];
  function fakePages(): PageBox[] {
    return Array.from({ length: pageTotal }, (_, i) => {
      const wide = mixed && i % 4 === 3;
      return { index: i, width: wide ? A4.h : A4.w, height: wide ? A4.w : A4.h, pageNumber: i + 1 };
    });
  }
  /** 쪽 번호만 크게 쓰고 글줄 몇 개를 얹은 가짜 쪽. 모든 쪽이 같은 id(body-clip-8)를 써서 접두 붙이기도 함께 본다. */
  function fakeSvg(box: PageBox): string {
    const { width: w, height: h, pageNumber: n } = box;
    const lines = Array.from({ length: Math.floor((h - 260) / 34) }, (_, i) => {
      const t = LINES[i % LINES.length];
      const x = t.startsWith('가') || t.startsWith('나') || t.startsWith('다') ? 118 : 96;
      return `<text x="${x}" y="${190 + i * 34}" font-family="'함초롬바탕','Batang','Noto Serif KR',serif" font-size="14.67" fill="#111">${t}</text>`;
    }).join('');
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
      `<defs><clipPath id="body-clip-8"><rect x="80" y="80" width="${w - 160}" height="${h - 160}"/></clipPath></defs>` +
      `<rect width="${w}" height="${h}" fill="#fff"/>` +
      `<text x="${w / 2}" y="120" text-anchor="middle" font-family="'함초롬바탕','Noto Serif KR',serif" font-size="26" fill="#111" letter-spacing="8">가람교육지원청</text>` +
      `<g clip-path="url(#body-clip-8)">${lines}` +
      `<text x="${w / 2}" y="${h / 2 + 80}" text-anchor="middle" font-family="sans-serif" font-size="260" font-weight="bold" fill="#000" fill-opacity="0.07">${n}</text></g>` +
      `<text x="${w / 2}" y="${h - 50}" text-anchor="middle" font-family="sans-serif" font-size="13" fill="#444">- ${n} -</text></svg>`;
  }
  const fake = new FakeBackend();
  const store = screen === 'view' ? new DocsStore(fake) : null;
  if (store) {
    const orig = fake.pageSvg.bind(fake);
    fake.pageSvg = async (d, p) => {
      await new Promise((r) => setTimeout(r, 30)); // 실제 엔진처럼 시간이 걸린다
      return orig(d, p);
    };
    const pages = fakePages();
    store.add([fake.add({ name: '방과후학교 운영 계획 제출 안내.hwp', pages, svg: (i) => fakeSvg(pages[i]) })]);
    onDestroy(() => store.dispose());
  }
  let viewPage = $state(1);
  const viewTab = $derived(store?.active ?? null);
  const viewGlyphs = $derived(stageGlyphs(viewTab?.name ?? null, viewPage, pageTotal));
  const viewPills = $derived(store ? store.tabs.map((t) => ({ id: t.docId, name: t.name, status: `${pageTotal}쪽` })) : []);

  // ---- ?demo=save: 다섯 저장 상태와 보기만 문서의 알약(&s=saved|pending|saving|needs|problem|view 하나만, &keep=1 원본 보관) ----
  const keep = params.get('keep') === '1';
  const ready = (over: Partial<Extract<DocStatus, { state: 'ready' }>>): DocStatus => ({
    state: 'ready', pageCount: 4, revision: 3, editable: { editable: true, reason: null }, save: { state: 'saved' }, originalKept: keep, historyCount: 0, historyFailed: false, aiOffLost: false, ...over,
  });
  const saveScenes: { key: string; name: string; status: DocStatus }[] = [
    { key: 'saved', name: '운영 계획.hwp', status: ready({}) },
    { key: 'pending', name: '운영 계획.hwp', status: ready({ save: { state: 'pending' } }) },
    { key: 'saving', name: '운영 계획.hwp', status: ready({ save: { state: 'saving' } }) },
    { key: 'needs', name: '메일 첨부 공문.hwp', status: ready({ save: { state: 'needsLocation', reason: 'TEMP_FOLDER' } }) },
    { key: 'problem', name: '운영 계획.hwp', status: ready({ save: { state: 'problem', reason: 'VERIFY_FAILED' } }) },
    { key: 'view', name: '배포용 안내.hwp', status: ready({ editable: { editable: false, reason: 'DISTRIBUTION' } }) },
  ];
  const only = params.get('s');
  const shownScenes = saveScenes.filter((x) => !only || x.key === only);
  const saveRows = $derived(
    shownScenes.map((x) => {
      const lines = cardLines(x.status);
      return {
        key: x.key,
        docs: [{ id: x.key, name: x.name, status: savePill(x.status), detail: '4쪽', save: { ...lines, attention: needsAttention(x.status) } }],
      };
    }),
  );

  // ---- ?demo=fonts ----
  const fontScenes = screen === 'fonts' ? buildSceneNodes() : [];

  let info = $state<AppInfo | null>(null);
  let error = $state<string | null>(null);
  if (screen !== 'view') {
    appInfo().then(
      (v) => (info = v),
      (e) => (error = String(e)),
    );
  }

  let currentId = $state('d1');
  let barText = $state(screen === 'doc' ? '제출 기한을 12월 23일로 바꿔 줘' : '');
  const docs = $derived(screen === 'doc' ? demoDocs.slice(0, 1) : demoDocs);
  const open = $derived(screen !== 'empty');
</script>

{#if screen === 'fonts'}
  <main class="fonts" data-testid="fonts-demo" aria-label="문서 글꼴 견본">
    {#each fontScenes as sc, i (sc.scene.id)}
      <figure class="scene" data-scene={sc.scene.id} data-expect={sc.scene.expect}>
        <figcaption>{sc.scene.label}</figcaption>
        <div class="pg" style:width="{SCENE_W}px" style:height="{SCENE_H}px">
          <PageSlot slot={{ index: i, top: 0, left: 0, width: SCENE_W, height: SCENE_H }} node={sc.node} pageNumber={i + 1} />
        </div>
      </figure>
    {/each}
  </main>
{:else if screen === 'save'}
  <Stage glyphs={docGlyphs} />
  <div class="screen" data-state="save">
    {#each saveRows as r, i (r.key)}
      <div class="saverow" style:top="{29 + i * (only ? 0 : 52)}px" data-scene={r.key}>
        <DocPills docs={r.docs} currentId={r.key} onselect={() => {}} onnew={() => {}} onclose={() => {}} onrevert={() => {}} onsaveas={() => {}} />
      </div>
    {/each}
  </div>
{:else if screen === 'view'}
  <Stage glyphs={viewGlyphs} />
  <div class="screen" data-state="view">
    <header class="top">
      <DocPills docs={viewPills} currentId={store?.activeId ?? null} onselect={() => {}} onnew={() => {}} onclose={() => {}} />
    </header>
    {#if viewTab && viewTab.pages}
      <DocView backend={fake} tab={viewTab} onview={(v: ViewState) => (viewPage = v.pageNumber)} />
    {/if}
    <InputBar bind:value={barText} onsubmit={() => {}} />
  </div>
{:else}
<Stage glyphs={open ? docGlyphs : emptyGlyphs} />

<div class="screen" data-state={screen}>
  <header class="top">
    {#if open}
      <DocPills
        {docs}
        {currentId}
        onselect={(id) => (currentId = id)}
        onnew={() => {}}
        onclose={() => {}}
        hint="Ctrl + Tab으로 다음 문서"
        previewId={screen === 'tabs' ? 'd2' : undefined}
      />
      <div class="island"><Island changes={2} /></div>
    {:else}
      <div class="pill glass" role="status"><span class="dot"></span><b>빛글</b><span>열린 문서가 없습니다</span></div>
    {/if}
  </header>

  {#if open}
    <Paper marks={screen === 'doc' ? demoMarks : []} history={demoHistory} label="공문 첫 쪽">
      {@html gongmunHtml}
    </Paper>
    {#if screen === 'doc'}
      <Suggestion
        label="말로 고치기 제안"
        title="제출 기한을 바꿀까요?"
        rows={[
          { name: '고치기 전', text: '2026. 12. 18.(금)' },
          { name: '고친 뒤', text: '2026. 12. 23.(수)', after: true },
        ]}
        note="요일도 날짜에 맞춰 함께 바꿉니다."
      />
    {/if}
    <InputBar bind:value={barText} onsubmit={() => {}} />
  {:else}
    <Welcome />
    <InputBar
      variant="ask"
      question="hwp, hwpx, odt 파일을 앞으로 빛글로 열까요?"
      actions={[
        { label: '기본 앱으로 쓰기', key: 'Enter', primary: true, onclick: () => {} },
        { label: '지금은 아니에요', key: 'Esc', onclick: () => {} },
      ]}
    />
    <p class="ask-foot">묻지 않고 기본 앱을 바꾸지 않습니다. 설정에서 언제든 바꿀 수 있습니다.</p>
  {/if}

  <footer class="ver" aria-label="백엔드 연결">
    {#if info}<span data-testid="version">{info.name} {info.version}</span>
    {:else if error}<span data-testid="error">백엔드 연결 안 됨</span>{/if}
  </footer>
</div>
{/if}

<style>
  .fonts { position: fixed; inset: 0; z-index: 1; overflow: auto; background: #1b1d27; display: grid; grid-template-columns: repeat(2, 690px); gap: 6px 20px; justify-content: center; align-content: start; padding: 12px 0; }
  .scene { margin: 0; }
  .scene figcaption { color: #e7e9f1; font-size: 12px; line-height: 16px; padding: 0 2px 2px; }
  .pg { position: relative; }
  .screen { position: fixed; inset: 0; z-index: 1; }
  .top { position: absolute; left: 29px; right: 29px; top: 29px; display: flex; justify-content: space-between; align-items: flex-start; z-index: 6; }
  .saverow { position: absolute; left: 29px; z-index: 6; }
  .island { position: absolute; right: 0; top: 0; }
  .pill { height: 34px; padding: 0 17px 0 15px; border-radius: 17px; display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--sub); }
  .pill b { color: var(--text); font-size: 14px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--grad-diag); margin-right: 2px; }
  .ask-foot { position: absolute; left: 0; right: 0; bottom: 18px; margin: 0; text-align: center; font-size: 12px; color: var(--sub); z-index: 4; }
  :global([data-theme='aurora']) .ask-foot { color: rgba(255, 255, 255, 0.78); }
  .ver { position: absolute; right: 12px; bottom: 6px; font-size: 10px; color: var(--sub); opacity: 0.5; z-index: 1; pointer-events: none; }
</style>

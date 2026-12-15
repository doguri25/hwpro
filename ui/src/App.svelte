<script lang="ts">
  // 화면 껍데기. 견본 자료로 보여 줄 뿐, 문서 상태나 백엔드 명령은 아직 다루지 않는다.
  // 주소 뒤 ?theme=aurora|holo  ?state=doc|tabs|empty  ?effects=full|calm|plain (자동 촬영용)
  import { appInfo, type AppInfo } from './lib/backend';
  import Stage from './lib/stage/Stage.svelte';
  import Paper from './lib/stage/Paper.svelte';
  import DocPills from './lib/chrome/DocPills.svelte';
  import InputBar from './lib/chrome/InputBar.svelte';
  import Island from './lib/chrome/Island.svelte';
  import Suggestion from './lib/chrome/Suggestion.svelte';
  import Welcome from './lib/chrome/Welcome.svelte';
  import { demoDocs, demoHistory, demoMarks, docGlyphs, emptyGlyphs, gongmunHtml } from './demo/samples';
  import './demo/gongmun.css';

  type ScreenState = 'doc' | 'tabs' | 'empty';
  const params = new URLSearchParams(location.search);
  const q = params.get('state');
  const screen: ScreenState = q === 'tabs' || q === 'empty' ? q : 'doc';

  let info = $state<AppInfo | null>(null);
  let error = $state<string | null>(null);
  appInfo().then(
    (v) => (info = v),
    (e) => (error = String(e)),
  );

  let currentId = $state('d1');
  let barText = $state(screen === 'doc' ? '제출 기한을 12월 23일로 바꿔 줘' : '');
  const docs = $derived(screen === 'doc' ? demoDocs.slice(0, 1) : demoDocs);
  const open = $derived(screen !== 'empty');
</script>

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

<style>
  .screen { position: fixed; inset: 0; z-index: 1; }
  .top { position: absolute; left: 29px; right: 29px; top: 29px; display: flex; justify-content: space-between; align-items: flex-start; z-index: 6; }
  .island { position: absolute; right: 0; top: 0; }
  .pill { height: 34px; padding: 0 17px 0 15px; border-radius: 17px; display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--sub); }
  .pill b { color: var(--text); font-size: 14px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--grad-diag); margin-right: 2px; }
  .ask-foot { position: absolute; left: 0; right: 0; bottom: 18px; margin: 0; text-align: center; font-size: 12px; color: var(--sub); z-index: 4; }
  :global([data-theme='aurora']) .ask-foot { color: rgba(255, 255, 255, 0.78); }
  .ver { position: absolute; right: 12px; bottom: 6px; font-size: 10px; color: var(--sub); opacity: 0.5; z-index: 1; pointer-events: none; }
</style>

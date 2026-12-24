<script lang="ts">
  // 첫 바퀴 기능의 카드·패널을 얹는 층(P0). App이 늘 한 번 그린다(문서가 없어도).
  // 기능 과제는 자기 카드 import 한 줄과 그리는 줄 하나, 그리고 여는 함수(아래 `openSettings` 꼴)를 더한다.
  // 여는 함수는 `features/barCommands.ts`의 `FeatureLayerApi`에도 같은 이름으로 적어 `runFeature`가 부른다.
  // 카드가 닫히면 `onfocusreturn`으로 초점을 종이에 돌려준다.
  import type { ParaLine } from '../rec/insertLines';
  import SettingsIsland from '../settings/SettingsIsland.svelte';
  import { isWiping } from '../settings/dataChanged.svelte';
  import { SETTINGS_SECTIONS } from '../settings/sections';
  import PdfCard from '../export/PdfCard.svelte';
  import PrintCard from '../export/PrintCard.svelte';
  import type { ExportDeps, Printer } from '../export/types';
  import AiCard from '../ai/AiCard.svelte';
  import type { AiSession } from '../ai/aiSession.svelte';
  import { FocusTrail, stage } from '../ai/cardFocus';
  import CheckCard from '../check/CheckCard.svelte';
  import type { CheckSession } from '../check/checkSession.svelte';
  import LinkCard from '../link/LinkCard.svelte';
  import type { LinkSession } from '../link/linkSession.svelte';
  import MemoCard from '../memo/MemoCard.svelte';
  import type { MemoSession } from '../memo/memoSession.svelte';
  import RecordPanel from '../rec/RecordPanel.svelte';
  import type { RecSession } from '../rec/recSession.svelte';
  import type { RecPlayer } from '../rec/player.svelte';
  import RecordingsCard from '../rec/RecordingsCard.svelte';
  import type { Recordings } from '../rec/recordings.svelte';
  import SummaryCard from '../rec/SummaryCard.svelte';
  import RecentCard from '../recent/RecentCard.svelte';
  import type { Recent } from '../recent/recent.svelte';
  import type { SummarySession } from '../rec/summarySession.svelte';
  import { tick, untrack } from 'svelte';

  // D3: 말로 고치기 세션(App이 만든다)과 지금 탭. 제안 카드는 지금 탭의 제안일 때만 보인다.
  // E3: 녹음 패널과 요약 카드는 탭과 무관하게 떠 있다(탭을 닫거나 옮겨도 녹음을 멈출 수 있어야 한다). 넣기는 App이 지금 탭에 한다.
  let {
    onfocusreturn,
    onpaper,
    ai = null,
    activeDocId = null,
    ahead = false,
    rec = null,
    summary = null,
    oninsertsummary,
    oninserttranscript,
    onmicsettings,
    recordings = null,
    player = null,
    check = null,
    memo = null,
    link = null,
    recent = null,
    onrecent,
  }: {
    onfocusreturn?: () => void;
    /** 지금 종이에 곧바로 초점을 준다(글쇠를 듣는 도중이라 기다릴 수 없다). */
    onpaper?: () => void;
    ai?: AiSession | null;
    activeDocId?: string | null;
    /** 이 층 밖의 것이 제안 카드보다 앞에 떠 있다: 닫기·끝내기 물음, 저장 카드, 기록 부채. */
    ahead?: boolean;
    rec?: RecSession | null;
    summary?: SummarySession | null;
    oninsertsummary?: (text: string, lines: ParaLine[]) => Promise<boolean>;
    /** 녹음 패널의 "글 넣기". */
    oninserttranscript?: (text: string) => Promise<boolean>;
    /** 마이크 권한 화면 열기(맥 앱에서만 준다). */
    onmicsettings?: () => void;
    /** 지난 녹음 목록(`/녹음목록`). */
    recordings?: Recordings | null;
    /** H1: 받아 적은 줄·요약 근거를 눌러 듣기. App이 하나 만든다. */
    player?: RecPlayer | null;
    check?: CheckSession | null;
    /** 받은 문서의 메모 목록(`/메모`). */
    memo?: MemoSession | null;
    /** 누른 링크를 열지 묻기. */
    link?: LinkSession | null;
    /** 최근 문서(`/최근`)와 그 줄을 눌렀을 때 열기. */
    recent?: Recent | null;
    onrecent?: (id: number) => void;
  } = $props();

  let settingsOpen = $state(false);
  let settingsView = $state<ReturnType<typeof SettingsIsland>>();

  /** `/설정`: 설정 섬을 연다. 이미 열려 있으면 초점만 섬으로 옮긴다. */
  export function openSettings(): void {
    recentOpen = false;
    if (settingsOpen) settingsView?.focus();
    settingsOpen = true;
  }

  /** 설정 섬을 닫고 초점을 종이로 돌린다. */
  export function closeSettings(): void {
    if (!settingsOpen || isWiping()) return;
    settingsOpen = false;
    onfocusreturn?.();
  }

  export function isSettingsOpen(): boolean {
    return settingsOpen;
  }

  // ---- B4: PDF·인쇄 카드. 둘은 한 자리를 쓰므로 하나가 열리면 다른 하나는 닫힌다. ----
  let pdf = $state<{ deps: ExportDeps } | null>(null);
  let print = $state<{ deps: ExportDeps; printers: readonly Printer[] } | null>(null);
  let pdfView = $state<ReturnType<typeof PdfCard>>();
  let printView = $state<ReturnType<typeof PrintCard>>();

  /** `/pdf`: PDF 카드를 연다. 이미 열려 있으면 초점만 카드로 옮긴다. */
  export function openPdf(deps: ExportDeps): void {
    print = null;
    recentOpen = false;
    if (pdf && pdf.deps.docId === deps.docId) pdfView?.focus();
    else pdf = { deps };
  }

  /** `/인쇄`: 인쇄 카드를 연다(프린터 목록은 부른 쪽이 이미 받아 왔다). */
  export function openPrint(deps: ExportDeps, printers: readonly Printer[]): void {
    pdf = null;
    recentOpen = false;
    if (print && print.deps.docId === deps.docId) printView?.focus();
    else print = { deps, printers };
  }

  /** PDF·인쇄 카드를 닫고 초점을 종이로 돌린다. */
  export function closeExport(): void {
    if (!pdf && !print) return;
    pdf = null;
    print = null;
    onfocusreturn?.();
  }

  // ---- E3: 녹음 요약 카드 ----
  let recPanel = $state<ReturnType<typeof RecordPanel>>();
  // 최근 문서 카드(`/최근`)도 오른쪽 위를 쓴다.
  let recentOpen = $state(false);
  let recentView = $state<ReturnType<typeof RecentCard>>();
  const opened = $derived(settingsOpen || pdf !== null || print !== null || recentOpen);
  // 지난 녹음 목록(`/녹음목록`).
  let listOpen = $state(false);

  // ---- 제안 카드: 앞에 열린 것이 있으면 기다렸다가 뜬다(가려지거나 하던 일에서 초점을 가져가지 않게). 규칙은 cardFocus.ts에 있다. ----
  const trail = new FocusTrail();
  $effect(() => trail.listen());
  const aiHere = $derived(!!ai?.shown && ai.shown.docId === activeDocId);
  const linkHere = $derived(!!link?.shown && link.shown.docId === activeDocId);
  const memoHere = $derived(!!memo?.shown && memo.docId === activeDocId);
  const checkHere = $derived(!!check?.shown && check.docId === activeDocId);
  const listHere = $derived(listOpen && !!rec && !!recordings);
  /** 제안 카드가 뜨면 물러날 카드(`.yields`)에 초점이 있었다. 초점이 다른 곳으로 가면 풀린다. */
  let inOther = $state(false);
  const working = $derived(inOther && (linkHere || memoHere || checkHere || listHere || !!summary?.open));
  const held = $derived(opened || ahead || working);
  const turn = $derived(stage(aiHere, opened || ahead, working));
  const aiCard = $derived(turn.up);
  let aiView = $state<ReturnType<typeof AiCard>>();
  // K1: 표기 검사 카드도 같은 자리를 쓴다. 설정·PDF·인쇄·AI 카드가 떠 있는 동안에는 그리지 않는다(닫히면 다시 보인다).
  const front = $derived(opened || turn.aside);

  /**
   * 앞 그리기까지 제안이 물러난 카드의 자리를 쓰고 있었다. 물러난 카드에는 초점이 없었으니(있었으면 제안이 기다렸다) 돌아올 때도
   * 가져가지 않는다: 사용자는 제안을 거두며 글을 이어 치고 있을 수 있다.
   */
  const seat = { gave: false };
  $effect(() => void (seat.gave = turn.aside));

  function onfocusin(e: FocusEvent) {
    const to = e.target instanceof Element && !!e.target.closest('.yields');
    // 일하던 카드를 둔 채 다른 곳으로 갔다: 그 탓에 뜨는 제안 카드는 초점을 두고 뜬다.
    if (working && !to) trail.moved();
    inOther = to;
  }

  /** 제안이 와도 카드가 기다려야 한다. */
  export function holdsAi(): boolean {
    return held;
  }

  export function isAiShown(): boolean {
    return aiCard;
  }

  /** 떠 있는 제안 카드로 초점을 옮긴다. */
  export function callAi(): void {
    aiView?.call();
  }

  /** 글을 치던 곳으로 초점을 돌린다. */
  export function toText(): void {
    trail.toText(() => onpaper?.());
  }

  /** `/최근`: 최근 문서 카드를 연다. 이미 떠 있으면 목록을 새로 읽고 초점을 옮긴다. */
  export function openRecent(): void {
    if (!isWiping()) settingsOpen = false;
    pdf = null;
    print = null;
    listOpen = false;
    if (recentOpen) void recentView?.show();
    recentOpen = true;
  }
  // 링크를 열지 묻는 동안에는 검사·목록·요약이 물러난다.
  const linkShown = $derived(linkHere && !front);
  const others = $derived(front || linkShown);
  // 지난 녹음 목록도 같은 자리다. 검사 카드와 요약 카드는 그동안 물러나고, 닫으면 다시 보인다.
  const listShown = $derived(listHere && !others);
  const memoShown = $derived(memoHere && !others && !listShown);
  const checkShown = $derived(checkHere && !others && !listShown && !memoShown);
  /** 오른쪽 위에 다른 카드가 떠 있다. 겹치지 않게 그동안 요약 카드는 그리지 않는다(세션은 그대로라 닫히면 다시 보인다). */
  const covered = $derived(others || checkShown || listShown || memoShown);
  const summaryShown = $derived(!!summary?.open && !covered);

  let listView = $state<ReturnType<typeof RecordingsCard>>();
  /** 목록이 떠 있으면 멈춘 녹음의 패널은 그리지 않는다(목록에서 고르면 다시 뜬다). 녹음 중이면 아래에 줄여 둔다. */
  const panelShown = $derived(!!rec?.open && !(listShown && rec.state === 'done' && !rec.denied));

  /** `/녹음목록`: 지난 녹음 목록을 연다. 이미 떠 있으면 초점만 옮긴다. 제안 카드가 떠 있어 자리가 없으면 false. */
  export function openRecordings(): boolean {
    if (aiHere) return false;
    if (!isWiping()) settingsOpen = false;
    recentOpen = false;
    pdf = null;
    print = null;
    if (listOpen) listView?.focus();
    listOpen = true;
    return true;
  }
  function closeRecordings() {
    listOpen = false;
    onfocusreturn?.();
  }
  // 새로 녹음을 시작하면 목록을 거두고 패널에 자리를 내준다(녹음 중에 다시 열 수 있다).
  $effect(() => {
    if (rec?.state === 'starting') untrack(() => (listOpen = false));
  });

  // H1: 녹음을 시작하면 나오던 소리를 멈추고, 탭을 옮겨도 멈춘다(패널·카드가 닫히면 그쪽에서 멈춘다).
  const recBusy = $derived(!!rec && (rec.recording || rec.state === 'starting'));
  $effect(() => {
    if (recBusy) untrack(() => player?.stop());
  });
  let docBefore: string | null | undefined;
  $effect(() => {
    const d = activeDocId;
    if (docBefore !== undefined && d !== docBefore) untrack(() => player?.stop());
    docBefore = d;
  });
  // 다른 탭으로 가면 검사를 닫는다(찾은 곳은 그 문서의 그때 글에만 맞다).
  $effect(() => {
    const id = activeDocId;
    untrack(() => {
      if (check && check.docId !== null && check.docId !== id) check.close();
      if (memo && memo.docId !== null && memo.docId !== id) memo.close();
      if (link?.shown && link.shown.docId !== id) link.close();
    });
  });
  // 고칠 곳이 없어져 카드가 스스로 사라졌으면 초점을 종이로 돌린다(요약 카드와 같다).
  let checkWasShown = false;
  $effect(() => {
    if (checkWasShown && !checkShown) returnLostFocus();
    checkWasShown = checkShown;
  });
  function returnLostFocus() {
    void tick().then(() => {
      if (!document.activeElement || document.activeElement === document.body) onfocusreturn?.();
    });
  }

  // 카드가 사라져(닫기·실패·그만두기) 초점이 갈 곳을 잃었으면 종이로 돌린다.
  let summaryWasOpen = false;
  $effect(() => {
    const open = !!summary?.open;
    if (summaryWasOpen && !open) returnLostFocus();
    summaryWasOpen = open;
  });
</script>

<svelte:document {onfocusin} />

{#if recent && recentOpen}
  <RecentCard
    bind:this={recentView}
    {recent}
    onopen={(id) => {
      recentOpen = false;
      onrecent?.(id);
    }}
    onclose={() => {
      recentOpen = false;
      onfocusreturn?.();
    }}
  />
{/if}

{#if settingsOpen}
  <SettingsIsland bind:this={settingsView} sections={SETTINGS_SECTIONS} onclose={closeSettings} />
{/if}

{#if pdf}
  {#key pdf}<PdfCard bind:this={pdfView} deps={pdf.deps} onclose={closeExport} />{/key}
{/if}
{#if print}
  {#key print}<PrintCard bind:this={printView} deps={print.deps} printers={print.printers} onclose={closeExport} />{/key}
{/if}
{#if ai?.shown && aiCard}
  {#key ai.shown}<AiCard bind:this={aiView} session={ai} {trail} onpaper={() => onpaper?.()} onaccept={() => void ai.accept().then(() => { if (!ai.shown) onfocusreturn?.(); })} onclose={() => { ai.dismiss(); onfocusreturn?.(); }} />{/key}
{/if}
<div class="yields">
{#if link?.shown && linkShown}
  {#key link.shown}
    <LinkCard link={link.shown} back={seat.gave} onopen={() => { void link.open(); onfocusreturn?.(); }} onclose={() => { link.close(); onfocusreturn?.(); }} />
  {/key}
{/if}
{#if memo && memoShown}
  <MemoCard session={memo} back={seat.gave} onclose={() => { memo.close(); onfocusreturn?.(); }} />
{/if}
{#if check && checkShown}
  <CheckCard session={check} back={seat.gave} onclose={() => { check.close(); onfocusreturn?.(); }} />
{/if}
</div>
{#if rec && panelShown}
  <RecordPanel
    bind:this={recPanel}
    session={rec}
    onclose={() => onfocusreturn?.()}
    onsummarize={summary && !summary.open ? (id) => void summary.run(id) : undefined}
    oninsert={oninserttranscript}
    {onmicsettings}
    onlist={recordings && !listShown ? openRecordings : undefined}
    summaryNotice={!!summary && !summary.noticed}
    compact={summaryShown || covered}
    {player}
  />
{/if}
<div class="yields">
{#if rec && recordings && listShown}
  <RecordingsCard
    bind:this={listView}
    list={recordings}
    session={rec}
    docId={activeDocId}
    withPanel={panelShown}
    back={seat.gave}
    onopen={() => {
      listOpen = false;
      void tick().then(() => recPanel?.focusOpened());
    }}
    ondeleted={(id) => {
      if (rec.info?.recId === id) rec.close();
      if (summary?.recId === id) summary.close();
    }}
    onclose={closeRecordings}
  />
{/if}
{#if summary && summaryShown}
  <SummaryCard
    session={summary}
    withPanel={!!rec?.open}
    back={seat.gave}
    lineCount={rec?.info && rec.info.recId === summary.recId ? rec.lines.length : 0}
    oninsert={oninsertsummary}
    onjump={(i) => recPanel?.showLine(i)}
    {player}
    {recBusy}
  />
{/if}
</div>

<style>
  .yields { display: contents; }
</style>

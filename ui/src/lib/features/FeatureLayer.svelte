<script lang="ts">
  // 첫 바퀴 기능의 카드·패널을 얹는 층(P0). App이 늘 한 번 그린다(문서가 없어도).
  // 기능 과제는 자기 카드 import 한 줄과 그리는 줄 하나, 그리고 여는 함수(아래 `openSettings` 꼴)를 더한다.
  // 여는 함수는 `features/barCommands.ts`의 `FeatureLayerApi`에도 같은 이름으로 적어 `runFeature`가 부른다.
  // 카드가 닫히면 `onfocusreturn`으로 초점을 종이에 돌려준다.
  import SettingsIsland from '../settings/SettingsIsland.svelte';
  import { SETTINGS_SECTIONS } from '../settings/sections';
  import PdfCard from '../export/PdfCard.svelte';
  import PrintCard from '../export/PrintCard.svelte';
  import type { ExportDeps, Printer } from '../export/types';
  import AiCard from '../ai/AiCard.svelte';
  import type { AiSession } from '../ai/aiSession.svelte';
  import RecordPanel from '../rec/RecordPanel.svelte';
  import type { RecSession } from '../rec/recSession.svelte';

  // D3: 말로 고치기 세션(App이 만든다)과 지금 탭. 제안 카드는 지금 탭의 제안일 때만 보인다.
  let { onfocusreturn, ai = null, activeDocId = null, rec = null }: { onfocusreturn?: () => void; ai?: AiSession | null; activeDocId?: string | null; rec?: RecSession | null } = $props();

  let settingsOpen = $state(false);
  let settingsView = $state<ReturnType<typeof SettingsIsland>>();

  /** `/설정`: 설정 섬을 연다. 이미 열려 있으면 초점만 섬으로 옮긴다. */
  export function openSettings(): void {
    if (settingsOpen) settingsView?.focus();
    settingsOpen = true;
  }

  /** 설정 섬을 닫고 초점을 종이로 돌린다. */
  export function closeSettings(): void {
    if (!settingsOpen) return;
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
    if (pdf && pdf.deps.docId === deps.docId) pdfView?.focus();
    else pdf = { deps };
  }

  /** `/인쇄`: 인쇄 카드를 연다(프린터 목록은 부른 쪽이 이미 받아 왔다). */
  export function openPrint(deps: ExportDeps, printers: readonly Printer[]): void {
    pdf = null;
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
</script>

{#if settingsOpen}
  <SettingsIsland bind:this={settingsView} sections={SETTINGS_SECTIONS} onclose={closeSettings} />
{/if}

{#if pdf}
  {#key pdf}<PdfCard bind:this={pdfView} deps={pdf.deps} onclose={closeExport} />{/key}
{/if}
{#if print}
  {#key print}<PrintCard bind:this={printView} deps={print.deps} printers={print.printers} onclose={closeExport} />{/key}
{/if}
{#if ai?.shown && ai.shown.docId === activeDocId}
  {#key ai.shown}<AiCard resp={ai.shown.resp} onaccept={() => void ai.accept().then(() => onfocusreturn?.())} ondismiss={() => { ai.dismiss(); onfocusreturn?.(); }} />{/key}
{/if}
{#if rec?.open}
  <RecordPanel session={rec} onclose={() => onfocusreturn?.()} />
{/if}

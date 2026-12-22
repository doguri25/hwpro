<script lang="ts">
  // 녹음 패널 위쪽의 음성 모델 카드: 받아 적을 모델이 없을 때만 뜬다. 550MB라 스스로 받지 않고 묻는다.
  // 받는 중이면 진행과 멈추기, 실패했으면 까닭과 다시 받기
  // (받아 둔 것이 있으면 "이어 받기 · 남은 크기"). 다 받으면 카드가 사라진다(그 뒤는 `RecSession`이 잇는다).
  import { MODEL_TEXT, afterLine, downloadPercent, neededLine, resumeLabel } from '../settings/modelText';
  import Progress from './Progress.svelte';
  import type { RecSession } from './recSession.svelte';

  let { session }: { session: RecSession } = $props();

  const model = $derived(session.model);
  const s = $derived(model.status);
  const percent = $derived(s ? downloadPercent(s.received, s.bytes) : 0);
  const why = $derived(model.errorText || session.modelNote);
</script>

{#if s}
  <div class="ask" role="group" aria-label={MODEL_TEXT.title} data-testid="rec-model">
    {#if s.downloading}
      <p class="row"><b>{MODEL_TEXT.downloading}</b><span class="pct">{percent}%</span></p>
      <Progress value={percent} label={MODEL_TEXT.progress} />
      <p class="sub">{afterLine(session.recording)}</p>
      <button class="ghost" disabled={model.busy} onclick={() => void model.cancel()}>{MODEL_TEXT.stop}</button>
    {:else}
      {#if why}<p class="warn" role="status">{why}</p>{:else}<p>{neededLine(s.bytes, session.recording)}</p>{/if}
      <button class="get" disabled={model.busy} onclick={() => void session.getModel()}>{s.kept > 0 ? resumeLabel(s.bytes, s.kept) : why ? MODEL_TEXT.again : MODEL_TEXT.download}</button>
    {/if}
  </div>
{/if}

<style>
  .ask { flex: none; display: flex; flex-direction: column; gap: 9px; padding: 11px 12px 12px; border-radius: 14px; background: var(--inset); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent); }
  p { margin: 0; font-size: 13px; line-height: 1.5; }
  .row { display: flex; justify-content: space-between; align-items: baseline; }
  .pct { font-weight: 700; font-variant-numeric: tabular-nums; color: var(--accent); }
  .sub { font-size: 12px; color: var(--sub); }
  .warn { color: var(--warn); }
  button { all: unset; box-sizing: border-box; height: 34px; padding: 0 14px; border-radius: 13px; display: grid; place-items: center; font-size: 14px; font-weight: 700; cursor: pointer; white-space: nowrap; }
  .get { background: var(--grad); color: var(--on-grad); }
  .ghost { height: 30px; box-shadow: inset 0 0 0 1px var(--keycap); }
  button:disabled { opacity: 0.6; cursor: default; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

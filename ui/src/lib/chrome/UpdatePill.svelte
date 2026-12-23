<script lang="ts">
  // 새 버전 알약. 다 받았을 때(`ready`)와 깔았을 때(`installed`)만 하나 뜨고, 초점을 가져가지 않는다.
  // 그 알약이 없을 때 새 판으로 처음 켰으면 같은 자리에 "바뀌었습니다" 알약(누르면 바뀐 것).
  // 화면 낭독기에는 늘 있는 `status` 칸에 말이 생길 때 한 번 알린다.
  import { updateSession, type UpdateSession } from '../update/updateSession.svelte';
  import { arrivedText, installingText, UPDATE_TEXT } from '../update/updateText';

  let {
    session = updateSession,
    settle,
    restart,
    recording = false,
    say,
    onfocusreturn,
    onnotes,
  }: {
    session?: UpdateSession;
    settle: () => Promise<void>;
    restart: () => Promise<void>;
    recording?: boolean;
    say: (message: string) => void;
    onfocusreturn?: () => void;
    /** "바뀐 것 보기"를 눌렀다. */
    onnotes?: () => void;
  } = $props();

  const phase = $derived(session.status?.phase);
  const busy = $derived(session.installing || phase === 'installing');
  const shown = $derived(busy || (!session.dismissed && (phase === 'ready' || phase === 'installed')));
  // 새 버전이 기다리면 그쪽이 먼저다(그 알약을 닫았어도 이 알약으로 갈아 끼우지 않는다).
  const arrived = $derived(
    !busy && phase !== 'ready' && phase !== 'installed' && !!session.status?.arrived && !session.arrivedSeen,
  );
  const label = $derived(
    arrived ? arrivedText(session.status!.current) : busy ? installingText() : recording ? UPDATE_TEXT.recording : UPDATE_TEXT.ready,
  );
  /** 녹음 중·까는 중에는 누를 수 없다("바뀌었습니다"는 늘 누를 수 있다). */
  const stuck = $derived(!arrived && (busy || recording));

  function press() {
    if (arrived) {
      session.arrivedSeen = true;
      onnotes?.();
      return;
    }
    if (busy || recording) return;
    void session.install({ settle, restart, blocked: () => recording, say });
  }

  function dismiss() {
    const had = !!document.activeElement?.closest('.update');
    if (arrived) session.arrivedSeen = true;
    else session.dismissed = true;
    if (had) onfocusreturn?.();
  }

  /** 마우스로 눌러도 초점은 종이에 둔다. */
  const keepFocus = (e: MouseEvent) => e.preventDefault();
</script>

<span class="sr-only" role="status" data-testid="update-live">{shown || arrived ? label : ''}</span>
{#if shown || arrived}
  <div class="update glass" data-testid="update-pill">
    <button type="button" class="main" aria-disabled={stuck} onmousedown={keepFocus} onclick={press}>
      <span class="dot" aria-hidden="true"></span>{label}
    </button>
    {#if !busy}
      <button type="button" class="close" aria-label={UPDATE_TEXT.dismiss} onmousedown={keepFocus} onclick={dismiss}>
        <svg viewBox="0 0 10 10" width="8" height="8" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
      </button>
    {/if}
  </div>
{/if}

<style>
  /* DocPills의 알약과 같은 높이·모서리·유리. 머리 줄의 오른쪽 끝에 붙는다. */
  .update { flex: none; margin-left: auto; height: 34px; border-radius: 17px; display: flex; align-items: center; padding-right: 5px; color: var(--text); }
  .main {
    all: unset;
    box-sizing: border-box;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 10px 0 15px;
    border-radius: 17px;
    cursor: pointer;
    white-space: nowrap;
    font-size: 13px;
    font-weight: 700;
  }
  .main[aria-disabled='true'] { cursor: default; padding-right: 15px; }
  .main:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; flex: none; background: var(--grad-diag); box-shadow: 0 0 6px var(--grad-first); }
  .close {
    all: unset;
    box-sizing: border-box;
    width: 24px; height: 24px; border-radius: 12px;
    display: grid; place-items: center;
    color: var(--sub);
    cursor: pointer;
  }
  .close:hover { color: var(--text); background: var(--keycap); }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
</style>

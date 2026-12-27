<script lang="ts">
  // 새 버전 알약. 다 받았을 때(`ready`)와 깔았을 때(`installed`)만 하나 뜨고, 초점을 가져가지 않는다.
  // 그 알약이 없을 때 새 판으로 처음 켰으면 같은 자리에 "바뀌었습니다" 알약(누르면 바뀐 것).
  // 맥에서 깔 수 없는 자리의 앱이면(`misplaced`) 켜자마자 같은 자리에 "응용 프로그램으로 옮기고 다시 켜기" 알약이 먼저 뜬다.
  // 화면 낭독기에는 늘 있는 `status` 칸에 말이 생길 때 한 번 알린다.
  import { onMount } from 'svelte';
  import { updateSession, type InstallDeps, type UpdateSession } from '../update/updateSession.svelte';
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
    settle: () => Promise<boolean>;
    restart: () => Promise<void>;
    recording?: boolean;
    say: (message: string) => void;
    onfocusreturn?: () => void;
    /** "바뀐 것 보기"를 눌렀다. */
    onnotes?: () => void;
  } = $props();

  /** 지금 보일 알약 하나. 앞의 것을 닫았어도 뒤의 것으로 갈아 끼우지 않는다. */
  const kind = $derived.by((): 'move' | 'install' | 'arrived' | null => {
    const st = session.status;
    if (session.installing || st?.phase === 'installing') return 'install';
    // 깔 수 없는 자리면 옮기기가 먼저다(받아 둔 것이 있어도 깔리지 않는다).
    if (st?.misplaced) return session.moving || !session.dismissed ? 'move' : null;
    if (st?.phase === 'ready' || st?.phase === 'installed') return session.dismissed ? null : 'install';
    return st?.arrived && !session.arrivedSeen ? 'arrived' : null;
  });
  const busy = $derived(session.installing || session.moving || session.status?.phase === 'installing');
  const label = $derived.by(() => {
    if (kind === 'arrived') return arrivedText(session.status!.current);
    if (session.settling) return UPDATE_TEXT.settling;
    if (kind === 'move') return busy ? UPDATE_TEXT.relocating : recording ? UPDATE_TEXT.relocateRecording : UPDATE_TEXT.relocate;
    return busy ? installingText() : recording ? UPDATE_TEXT.recording : UPDATE_TEXT.ready;
  });
  /** 녹음 중·까는 중·옮기는 중에는 누를 수 없다("바뀌었습니다"는 늘 누를 수 있다). */
  const stuck = $derived(kind !== 'arrived' && (busy || recording));

  // 이 알약은 보이지 않을 때도 떠 있으므로, 설정 구역의 "옮기고 다시 켜기"도 여기서 넣은 길을 쓴다.
  const deps: InstallDeps = {
    settle: () => settle(),
    restart: () => restart(),
    blocked: () => recording,
    say: (m) => say(m),
  };
  onMount(() => {
    session.deps = deps;
    return () => (session.deps = null);
  });

  function press() {
    if (kind === 'arrived') {
      session.arrivedSeen = true;
      onnotes?.();
      return;
    }
    if (busy || recording) return;
    void (kind === 'move' ? session.relocate() : session.install(deps));
  }

  function dismiss() {
    const had = !!document.activeElement?.closest('.update');
    if (kind === 'arrived') session.arrivedSeen = true;
    else session.dismissed = true;
    if (had) onfocusreturn?.();
  }

  /** 마우스로 눌러도 초점은 종이에 둔다. */
  const keepFocus = (e: MouseEvent) => e.preventDefault();
</script>

<span class="sr-only" role="status" data-testid="update-live">{kind ? label : ''}</span>
{#if kind}
  <div data-floats class="update glass" data-testid="update-pill">
    <button type="button" class="main" aria-disabled={stuck} onmousedown={keepFocus} onclick={press}>
      <span class="dot" aria-hidden="true"></span>{label}
    </button>
    {#if !busy}
      <button type="button" class="close" aria-label={kind === 'move' ? UPDATE_TEXT.relocateDismiss : UPDATE_TEXT.dismiss} onmousedown={keepFocus} onclick={dismiss}>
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

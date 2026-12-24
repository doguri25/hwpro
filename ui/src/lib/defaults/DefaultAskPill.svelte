<script lang="ts">
  // "hwp와 hwpx를 늘 빛글로 열까요?" 알약. 핵심부가 물어도 된다고 할 때, 조용한 때(치고 있지 않고 녹음·다른 알림이 없음)
  // 한 번만 뜬다. 뜨면 곧 "물었다"고 적으므로 닫거나 지나치면 다시 묻지 않는다. 초점을 가져가지 않는다.
  import { onMount } from 'svelte';
  import { defaultsSession, type DefaultsSession } from './defaultsSession.svelte';
  import { DEFAULTS_TEXT as T } from './defaultsText';

  let {
    session = defaultsSession,
    blocked,
    quiet,
    say,
    onfocusreturn,
  }: {
    session?: DefaultsSession;
    /** 지금은 묻지 않는다(녹음, 다른 알림·카드). */
    blocked: () => boolean;
    /** 마지막 입력 뒤 지난 시간(ms). */
    quiet: () => number;
    say: (message: string) => void;
    onfocusreturn?: () => void;
  } = $props();

  const QUIET_MS = 3000;
  const LOOK_MS = 500;

  let shown = $state(false);
  let closed = $state(false);
  const visible = $derived(shown && !closed && !session.status?.isDefault);

  onMount(() => {
    let timer: ReturnType<typeof setInterval> | undefined;
    void session.load().then(() => {
      if (!session.status?.ask) return;
      timer = setInterval(() => {
        // 그 사이 설정에서 켰으면 묻지 않는다.
        if (!session.status?.ask) return clearInterval(timer);
        if (quiet() < QUIET_MS || blocked()) return;
        clearInterval(timer);
        shown = true;
        void session.asked();
      }, LOOK_MS);
    });
    return () => clearInterval(timer);
  });

  function close() {
    const had = !!document.activeElement?.closest('.ask');
    closed = true;
    if (had) onfocusreturn?.();
  }

  async function yes() {
    const ok = await session.set();
    say(ok ? T.done : T.setFailed);
    close();
  }

  /** 마우스로 눌러도 초점은 종이에 둔다. */
  const keepFocus = (e: MouseEvent) => e.preventDefault();
</script>

<span class="sr-only" role="status">{visible ? T.question : ''}</span>
{#if visible}
  <div class="ask glass" data-testid="default-pill">
    <span class="dot" aria-hidden="true"></span>
    <span class="text">{T.question}</span>
    <button type="button" class="yes" data-testid="default-yes" disabled={session.busy} onmousedown={keepFocus} onclick={() => void yes()}>{T.yes}</button>
    <button type="button" class="close" aria-label={T.dismiss} onmousedown={keepFocus} onclick={close}>
      <svg viewBox="0 0 10 10" width="8" height="8" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
    </button>
  </div>
{/if}

<style>
  /* 새 버전 알약(UpdatePill)과 같은 자리·모양. */
  .ask { flex: none; margin-left: auto; height: 34px; border-radius: 17px; display: flex; align-items: center; gap: 9px; padding: 0 5px 0 15px; color: var(--text); }
  .dot { width: 9px; height: 9px; border-radius: 50%; flex: none; background: var(--grad-diag); box-shadow: 0 0 6px var(--grad-first); }
  .text { white-space: nowrap; font-size: 13px; font-weight: 700; }
  .yes {
    all: unset;
    box-sizing: border-box;
    height: 24px;
    padding: 0 10px;
    border-radius: 12px;
    background: var(--keycap);
    color: var(--accent);
    font-size: 12px;
    font-weight: 700;
    white-space: nowrap;
    cursor: pointer;
  }
  .yes:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .yes:disabled { opacity: 0.5; cursor: default; }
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

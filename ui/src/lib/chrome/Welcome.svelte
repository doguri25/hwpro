<script lang="ts">
  // 처음 켰을 때의 화면 내용: 왼쪽 소개, 가운데 놓는 자리(문서 열기·새 문서), 오른쪽 안내 석 장.
  import { NEW_DOC_TEXT } from './newDocText';
  import { OPENABLE_TEXT } from './openText';
  import { REC_TEXT } from '../rec/recText';
  import type { Recent } from '../recent/recent.svelte';
  import RecentList from '../recent/RecentList.svelte';
  import { RECENT_TEXT } from '../recent/recentText';

  let {
    onopen,
    onnew,
    onrecord,
    recBusy = false,
    pastCount = 0,
    onpast,
    recent,
    onrecent,
    onmorerecent,
    dragging = false,
  }: {
    onopen?: () => void;
    onnew?: () => void;
    /** "녹음하며 회의록 쓰기": 새 문서를 만들고 바로 녹음한다. 없으면 단추를 보이지 않는다. */
    onrecord?: () => void;
    /** 이미 녹음 중이거나 시작하는 중: 단추를 잠근다. */
    recBusy?: boolean;
    /** 지난 녹음의 수. 0이면 단추를 보이지 않는다. */
    pastCount?: number;
    onpast?: () => void;
    /** 최근 문서. 있으면 왼쪽에 몇 줄을 보인다. */
    recent?: Recent;
    onrecent?: (id: number) => void;
    /** 모두 보기(카드). 좁은 창에서는 이 단추만 보인다. */
    onmorerecent?: () => void;
    dragging?: boolean;
  } = $props();

  let past = $state<HTMLButtonElement>();
  let first = $state<HTMLButtonElement>();
  /** 지난 녹음 카드를 닫으면 초점이 돌아올 자리. */
  export function focus(): void {
    (past ?? first)?.focus({ preventScroll: true });
  }
</script>

{#snippet mic()}
  <svg class="mic" viewBox="0 0 20 20" width="17" height="17" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round">
    <rect x="7" y="2.4" width="6" height="9.6" rx="3" fill="currentColor" stroke="none" />
    <path d="M4.2 9.6a5.8 5.8 0 0 0 11.6 0M10 15.4v2.4M7.2 17.8h5.6" />
  </svg>
{/snippet}

<div class="hero">
  <h1>받은 그대로 열고,<br />고쳐서 돌려보냅니다.</h1>
  <p class="lead">빛글은 hwp, hwpx 공문을<br />서식 그대로 고치는 편집기입니다.</p>
  <ul>
    <li>계정을 만들지 않습니다.</li>
    <li>인터넷 없이도 열립니다.</li>
  </ul>
  {#if recent && recent.list.items.length > 0}
    <section class="recent" aria-label={RECENT_TEXT.title}>
      <header><h2>{RECENT_TEXT.title}</h2><button onclick={() => onmorerecent?.()}>{RECENT_TEXT.all}</button></header>
      <RecentList {recent} limit={5} onopen={(id) => onrecent?.(id)} />
    </section>
  {/if}
</div>

<div class="drop" class:over={dragging} role="group" aria-label="문서 놓는 자리">
  <svg class="dash" viewBox="0 0 480 679" preserveAspectRatio="none" aria-hidden="true">
    <defs>
      <linearGradient id="dashg" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" style="stop-color: var(--g0)" />
        <stop offset="0.5" style="stop-color: var(--g1)" />
        <stop offset="1" style="stop-color: var(--grad-last)" />
      </linearGradient>
    </defs>
    <rect x="1" y="1" width="478" height="677" fill="none" stroke="url(#dashg)" stroke-width="2" stroke-dasharray="10 6" vector-effect="non-scaling-stroke" />
  </svg>
  <div class="core" aria-hidden="true">
    <i class="l"></i><i class="r"></i><i class="mid"></i><i class="beam"></i>
  </div>
  <h2>문서를 여기에 놓으세요</h2>
  <p>{OPENABLE_TEXT}</p>
  <div class="acts">
    <button class="open" bind:this={first} onclick={() => onopen?.()}>문서 열기</button>
    <button class="new" onclick={() => onnew?.()}>{NEW_DOC_TEXT.welcomeButton}</button>
    {#if onrecord}<button class="record" disabled={recBusy} onclick={onrecord}>{@render mic()}{REC_TEXT.startNew}</button>{/if}
    {#if onmorerecent && recent && recent.list.items.length > 0}<button class="past recentbtn" onclick={onmorerecent}>{RECENT_TEXT.title}</button>{/if}
    {#if onpast && pastCount > 0}<button class="past" bind:this={past} onclick={onpast}>{REC_TEXT.pastButton(pastCount)}</button>{/if}
  </div>
</div>

<div class="stack">
  <div class="s s3 glass card" aria-hidden="true"><span>{@render mic()}녹음하면 회의록이 됩니다</span></div>
  <div class="s s2 glass card" aria-hidden="true"><span>적으면 고칩니다</span></div>
  <section class="s s1 glass card" aria-label="받은 그대로 엽니다">
    <h3>받은 그대로 엽니다</h3>
    <p>한컴 한글에서 인쇄한 모습 그대로 보여 줍니다.<br />고치지 않은 곳은 저장해도 원본과 같습니다.</p>
    <div class="chip"><span class="dot"></span>원본 그대로 · 바뀐 곳 0</div>
  </section>
  <p class="foot">안내는 이 세 장이 전부입니다. 문서를 열면 사라집니다.</p>
</div>

<style>
  .hero { position: absolute; left: 72px; top: 222px; z-index: 2; width: 400px; }
  h1 { margin: 0; font-size: 40px; line-height: 53px; font-weight: 700; letter-spacing: -1.2px; }
  .lead { margin: 28px 0 0; font-size: 15px; line-height: 25px; color: var(--sub); }
  :global([data-theme='aurora']) .lead { color: rgba(255, 255, 255, 0.82); }
  ul { margin: 22px 0 0; padding: 0; list-style: none; font-size: 14px; font-weight: 700; display: grid; gap: 10px; }
  li { position: relative; padding-left: 18px; }
  li::before { content: ''; position: absolute; left: 0; top: 50%; width: 7px; height: 7px; margin-top: -3px; border-radius: 50%; background: var(--text); }

  /* 줄 안쪽 여백(10px)만큼 당겨 위 글머리와 왼쪽을 맞추고, 오른쪽은 놓는 자리 테두리에서 띄운다. */
  .recent { margin: 26px 20px 0 -10px; }
  .recent header { display: flex; align-items: baseline; justify-content: space-between; margin-bottom: 4px; padding: 0 10px; }
  .recent h2 { position: static; margin: 0; font-size: 13px; font-weight: 700; color: var(--sub); }
  .recent header button { all: unset; cursor: pointer; font-size: 12px; font-weight: 700; color: var(--sub); border-radius: 6px; padding: 0 4px; }
  .recent header button:focus-visible { outline: 2px solid var(--accent); }
  .past.recentbtn { display: none; }

  .drop {
    position: absolute;
    left: 50%; top: 96px;
    width: 480px; height: 679px;
    transform: translateX(-50%);
    border-radius: 2px;
    z-index: 2;
    text-align: center;
    background: linear-gradient(to bottom, rgba(8, 12, 40, 0.5), rgba(8, 12, 40, 0.12) 60%, rgba(255, 255, 255, 0.14));
    background-clip: padding-box;
  }
  :global([data-theme='holo']) .drop { background: linear-gradient(to bottom, rgba(255, 255, 255, 0.55), rgba(255, 255, 255, 0.35)); }
  .drop.over { background: linear-gradient(to bottom, rgba(40, 60, 160, 0.55), rgba(8, 12, 40, 0.2) 60%, rgba(255, 255, 255, 0.2)); box-shadow: 0 0 0 3px var(--accent), 0 0 46px 8px color-mix(in srgb, var(--grad-first) 55%, transparent); }
  :global([data-theme='holo']) .drop.over { background: linear-gradient(to bottom, rgba(255, 255, 255, 0.8), rgba(255, 255, 255, 0.55)); }
  .drop.over .core { transform: scale(1.06); }
  .dash { position: absolute; inset: 0; width: 100%; height: 100%; }
  .core { position: absolute; left: 50%; top: 48px; width: 280px; height: 350px; margin-left: -140px; }
  .core i { position: absolute; display: block; border-radius: 50%; }
  .l { left: 6px; top: 20px; width: 128px; height: 300px; background: radial-gradient(ellipse at 50% 50%, var(--grad-first) 20%, transparent 72%); opacity: 0.95; }
  .r { right: 6px; top: 20px; width: 128px; height: 300px; background: radial-gradient(ellipse at 50% 50%, var(--grad-last) 20%, transparent 72%); opacity: 0.95; }
  :global([data-theme='holo']) .l { background: radial-gradient(ellipse at 50% 50%, var(--grad-last) 20%, transparent 72%); }
  :global([data-theme='holo']) .r { background: radial-gradient(ellipse at 50% 50%, var(--grad-first) 20%, transparent 72%); }
  .mid { left: 50%; top: 4px; width: 112px; height: 330px; margin-left: -56px; background: radial-gradient(ellipse at 50% 50%, var(--gather-a) 14%, var(--gather-b) 42%, transparent 72%); opacity: 0.9; }
  :global([data-theme='aurora']) .mid { background: radial-gradient(ellipse at 50% 50%, #ff8bf0 12%, #7a35ff 46%, transparent 74%); }
  .beam { left: 50%; top: 46px; width: 4px; height: 278px; margin-left: -2px; background: linear-gradient(to bottom, #fff, #fff); border-radius: 2px; }
  :global([data-theme='holo']) .beam { background: linear-gradient(to bottom, #ff4fb0, #7a4dff 50%, #1f9bf0 85%, #2de0a0); }
  :global([data-effects='full']) .core { animation: breathe 6s ease-in-out infinite; }
  @keyframes breathe { 50% { transform: scale(1.03); } }
  h2 { position: absolute; left: 0; right: 0; top: 440px; margin: 0; font-size: 25px; font-weight: 700; letter-spacing: -0.4px; }
  .drop p { position: absolute; left: 0; right: 0; top: 489px; margin: 0; font-size: 14px; color: var(--sub); }
  :global([data-theme='aurora']) .drop p { color: rgba(255, 255, 255, 0.82); }
  .acts { position: absolute; left: 0; right: 0; top: 532px; display: flex; flex-wrap: wrap; justify-content: center; gap: 10px; padding: 0 120px; }
  .past { all: unset; box-sizing: border-box; height: 32px; padding: 0 14px; border-radius: 12px; font-size: 13px; font-weight: 700; line-height: 32px; color: var(--text); cursor: pointer; }
  .past:hover { background: var(--glass-pill); }
  .open, .new, .record {
    all: unset; box-sizing: border-box;
    width: 93px; height: 38px; border-radius: 14px;
    display: grid; place-items: center;
    font-size: 14px; font-weight: 700; cursor: pointer;
  }
  .open { background: var(--grad); color: var(--on-grad); }
  .new { background: var(--glass-pill); color: var(--text); box-shadow: inset 0 0 0 1px var(--keycap); }
  .record { width: 196px; display: flex; align-items: center; justify-content: center; gap: 7px; background: var(--glass-pill); color: var(--text); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 60%, transparent); }
  .record:disabled { opacity: 0.55; cursor: default; }
  .mic { flex: none; color: var(--accent); }
  .open:focus-visible, .new:focus-visible, .record:focus-visible, .past:focus-visible { outline: 2px solid var(--text); outline-offset: 3px; }

  .stack { position: absolute; right: 53px; top: 197px; width: 340px; z-index: 3; }
  .s.glass { position: absolute; left: 0; right: 0; border-radius: 22px; }
  .s3 { left: 28px; right: 28px; top: 0; height: 80px; padding: 14px 20px; background: color-mix(in srgb, var(--glass-card) 88%, var(--grad-first) 12%); }
  .s2 { left: 14px; right: 14px; top: 52px; height: 80px; padding: 14px 20px; background: color-mix(in srgb, var(--glass-card) 82%, transparent); }
  .s3 span, .s2 span { font-size: 15px; font-weight: 700; display: flex; align-items: center; gap: 7px; }
  .s3 span { color: color-mix(in srgb, var(--g1) 35%, #fff); }
  :global([data-theme='holo']) .s3 { background: var(--glass-card); }
  :global([data-theme='holo']) .s3 span { color: var(--sub); }
  .s1 { top: 104px; height: 173px; padding: 17px 22px; background: var(--glass-card); }
  .s1 h3 { margin: 0; font-size: 20px; font-weight: 700; letter-spacing: -0.3px; }
  .s1 p { margin: 12px 0 0; font-size: 13.5px; line-height: 22px; }
  .chip { position: absolute; left: 21px; right: 21px; bottom: 21px; height: 40px; border-radius: 12px; background: var(--inset); display: flex; align-items: center; gap: 9px; padding: 0 15px; font-size: 13px; font-weight: 700; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--grad-diag); }
  .foot { position: absolute; left: 0; top: 300px; margin: 0; font-size: 12px; color: var(--sub); white-space: nowrap; }
  :global([data-theme='aurora']) .foot { color: rgba(255, 255, 255, 0.78); }

  @media (max-width: 1239px) {
    .stack, .hero { display: none; }
    .past.recentbtn { display: block; }
  }
  /* 낮은 창: 놓는 자리를 줄여 단추 두 줄이 화면 안에 들게 한다. 글과 단추는 아래에서부터 잰다. */
  @media (max-height: 799px) {
    .drop { height: calc(100vh - 120px); min-height: 440px; }
    .core { top: -44px; scale: 0.6; }
    h2 { top: auto; bottom: 194px; }
    .drop p { top: auto; bottom: 162px; }
    .acts { top: auto; bottom: 44px; }
    .acts:has(.past) { bottom: 14px; gap: 8px; }
  }
</style>

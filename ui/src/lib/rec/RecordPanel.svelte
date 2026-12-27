<script lang="ts">
  // 녹음 패널(첫 바퀴 E3a, 둘째 판): 화면 오른쪽의 좁은 유리판. 종이를 가리지 않게 종이 밖 오른쪽에 둔다(종이 안에는 효과를 넣지 않는다).
  // 위: 녹음 표시·지난 시간·멈추기, 그 아래로 마이크 안내·음성 모델 카드·전사 단계(필요할 때만).
  // 가운데: 받아 적은 글이 줄마다 흐른다(아래로 따라가되 위로 올려 읽는 중이면 따라가지 않는다). 확정된 줄은 진하게, 아직 바뀔 수 있는 글은 맨 아래에 옅게.
  // 바로잡은 글로 줄이 통째로 바뀌면 보던(듣던) 때의 줄을 같은 자리에 둔다.
  // 멈춘 뒤: 저장 알림·요약하기(E3)·글 넣기·글 복사·닫기. 받아 적기가 덜 끝났으면 한 줄로 알리고 "요약하기"는 끝난 뒤에 뜬다. Esc는 닫기(녹음 중이면 닫지 않고 한 줄 안내).
  // 요약 카드 따위가 위에 함께 뜨면(`compact`) 아래쪽으로 줄어 겹치지 않는다.
  // 멈춘 뒤에는 받아 적은 줄이 단추다(H1): 누르면 그 줄 시작에서 0.3초 앞부터 소리가 나고, 나오는 줄이 밝아진다(`aria-current`).
  // 다시 누르거나 Esc면 소리만 멈춘다(패널은 그대로). 녹음 중에는 누를 수 없고, 패널이 닫히면 소리도 멈춘다.
  // 줄을 두 번 누르거나 F2를 누르면 그 자리에서 고친다(R3b). 마우스로 한 번 누르면 두 번째 누름이 오는지 잠깐 기다렸다가 튼다.
  import { onDestroy, tick, untrack } from 'svelte';
  import type { RecSession } from './recSession.svelte';
  import { lineAt, playFrom, type RecPlayer } from './player.svelte';
  import { REC_TEXT, fmtClock } from './recText';
  import { recWhen } from './recordings.svelte';
  import { SUMMARY_TEXT } from './summaryText';
  import FixNote from './FixNote.svelte';
  import ModelCard from './ModelCard.svelte';
  import Progress from './Progress.svelte';

  let {
    session,
    onclose,
    onsummarize,
    oninsert,
    onmicsettings,
    onlist,
    summaryNotice = false,
    compact = false,
    player = null,
  }: {
    session: RecSession;
    onclose?: () => void;
    /** "요약하기"(E3). 없으면(요약 카드가 떠 있을 때 포함) 단추를 보이지 않는다. */
    onsummarize?: (recId: string) => void;
    /** "글 넣기": 받아 적은 글을 지금 문서에 넣는다. 없으면 단추를 보이지 않는다. */
    oninsert?: (text: string) => Promise<unknown>;
    /** 운영체제의 마이크 권한 화면을 연다(맥 앱에서만 온다). 없으면 단추를 보이지 않는다. */
    onmicsettings?: () => void;
    /** "지난 녹음" 목록을 연다. 없으면(이미 떠 있을 때 포함) 단추를 보이지 않는다. */
    onlist?: () => void;
    /** 요약을 아직 한 번도 보내지 않았다: 단추 옆에 무엇을 보내는지 적는다. */
    summaryNotice?: boolean;
    /** 다른 카드와 함께 떠 있다: 아래쪽으로 줄인다. */
    compact?: boolean;
    /** 줄을 눌러 듣기(H1). 없으면 줄은 그냥 글이다. */
    player?: RecPlayer | null;
  } = $props();

  let box = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  /** 맨 아래를 보고 있는가(아니면 사용자가 위로 올려 읽는 중). */
  // 지난 녹음은 처음부터 읽는다. 방금 녹음한 것과 녹음 중에는 맨 아래를 따라간다.
  let stick = untrack(() => !session.opened);

  const recording = $derived(session.state === 'recording' || session.state === 'stopping');
  const done = $derived(session.state === 'done');
  $effect.pre(() => {
    if (recording) stick = true;
  });
  /** 줄이 하나도 없을 때의 한 줄(모델 카드나 단계 글이 까닭을 말하고 있으면 없다). */
  const noLines = $derived.by(() => {
    if (session.lines.length > 0 || session.tail || session.needModel || stageText) return '';
    if (recording) return session.stage === 'live' ? REC_TEXT.listening : session.stage === 'off' ? REC_TEXT.soundOnly : '';
    if (!done || session.finishing) return '';
    return session.stage === 'done' ? REC_TEXT.noSpeech : REC_TEXT.noText;
  });
  /** 전사 단계 한 줄. 할 말이 없으면 빈 글. */
  const stageText = $derived.by(() => {
    switch (session.stage) {
      case 'catchup':
        return session.late ? REC_TEXT.fromStart : session.finishing ? REC_TEXT.finishing : recording ? REC_TEXT.behind : '';
      case 'refine':
        return !session.finishing ? '' : session.lines.length > 0 ? REC_TEXT.refine : REC_TEXT.fromStart;
      case 'failed':
        return recording ? REC_TEXT.sttFailed : REC_TEXT.sttFailedDone;
      default:
        return session.finishing && !session.needModel ? REC_TEXT.finishing : '';
    }
  });
  const heard = $derived(session.heardMs !== null && session.ms > 0 && (session.stage === 'catchup' || session.stage === 'refine') ? (session.heardMs / session.ms) * 100 : null);
  const clock = $derived(fmtClock(session.ms));
  /** 요약할 수 있는 녹음(멈췄고 받아 적기가 끝났고 글이 있다). */
  const summarizable = $derived(done && !session.finishing && onsummarize && session.info?.hasTranscript ? session.info.recId : null);
  /** 낮은 창에서도 안내와 카드가 받아 적은 글을 밀어내지 않게 키운다. */
  const tall = $derived(session.needModel || session.silent || session.denied || session.finishing || !!summarizable || (session.showConsent && !done));

  /** 소리를 틀 수 있는 녹음 번호: 멈춘 뒤의 그 녹음. 녹음 중(여는 중·멈추는 중 포함)에는 없다. */
  const playId = $derived(player && done && !recording ? (session.info?.recId ?? null) : null);
  const recBusy = $derived(recording || session.state === 'starting');
  /** 지금 나오는 줄(이 패널의 녹음일 때). 없으면 -1. */
  const nowLine = $derived(player?.playing && player.playing.recId === playId ? lineAt(session.lines, player.playing.ms) : -1);

  /** 두 번 누르기를 기다리는 틈(ms). 그동안은 틀지 않아 소리가 켜졌다 꺼지지 않는다. */
  const DOUBLE_MS = 300;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(waiting));

  /** 줄을 누른다: 나오는 줄이면 멈추고, 아니면 그 줄 시작에서 0.3초 앞부터 튼다. `clicks`는 이어 누른 수(글쇠는 0). */
  function press(i: number, clicks: number) {
    clearTimeout(waiting);
    if (!player || playId === null || !session.lines[i] || clicks > 1) return;
    if (nowLine === i) return player.stop();
    const id = playId;
    const start = () => {
      const l = session.lines[i];
      if (l && playId === id) void player.play(id, playFrom(l.startMs));
    };
    if (clicks === 0 || !session.canEdit) start();
    else waiting = setTimeout(start, DOUBLE_MS);
  }

  // ---- 그 자리에서 고치기 ----
  /** 고치는 줄. `was`는 고치기 시작할 때의 글, `at`은 커서를 둘 자리(없으면 끝). */
  let editing = $state<{ recId: string; line: number; was: string; at: number | null } | null>(null);
  /** 칸에 친 글. 칸이 사라진 뒤에도 묶인 글을 읽는 일이 있어 `editing` 밖에 둔다. */
  let draft = $state('');
  const editLine = $derived(editing && session.canEdit && session.info?.recId === editing.recId ? editing.line : -1);
  let field = $state<HTMLTextAreaElement>();

  /** 누른 자리의 글자 번호. 알 수 없으면 null. */
  function letterAt(e: MouseEvent): number | null {
    const r = document.caretRangeFromPoint?.(e.clientX, e.clientY);
    const x = (e.currentTarget as HTMLElement).querySelector('.x');
    return r && x?.contains(r.startContainer) ? r.startOffset : null;
  }

  async function begin(i: number, at: number | null = null) {
    clearTimeout(waiting);
    const l = session.lines[i];
    if (!session.canEdit || !session.info || !l) return session.sayWhyNot();
    // 느리게 두 번 눌러 그 사이 틀었으면 멈춘다.
    player?.stop();
    if (editing) void finish(false);
    editing = { recId: session.info.recId, line: i, was: l.text, at };
    draft = l.text;
    await focusField();
  }

  async function focusField() {
    await tick();
    if (!field || !editing) return;
    fit();
    field.focus();
    const at = editing.at ?? field.value.length;
    field.setSelectionRange(at, at);
  }

  /** 칸의 높이를 글에 맞춘다(WebKitGTK에는 `field-sizing`이 없다). */
  function fit() {
    if (!field) return;
    field.style.height = 'auto';
    field.style.height = `${field.scrollHeight}px`;
  }

  const lineEl = (i: number) => scroller?.querySelectorAll<HTMLElement>('.line')[i];

  /** 줄 단추로 초점을 돌린다. */
  async function focusLine(i: number) {
    await tick();
    const el = lineEl(i);
    el?.focus();
    el?.scrollIntoView?.({ block: 'nearest' });
  }

  /** 고치기를 마친다. 저장하지 못했으면 친 글을 그대로 둔 채 다시 고치게 한다. */
  async function finish(refocus: boolean) {
    const e = editing;
    if (!e) return;
    editing = null;
    if (refocus) void focusLine(e.line);
    const typed = draft;
    const text = typed.replace(/\s+/g, ' ').trim();
    if (text === e.was) return;
    if (await session.edit(e.line, e.was, text)) {
      // 알림이 뜨며 줄 자리가 줄어도 고친 줄은 보이게.
      await tick();
      return lineEl(e.line)?.scrollIntoView?.({ block: 'nearest' });
    }
    if (editing) return;
    const now = session.info?.recId === e.recId ? session.lines[e.line] : undefined;
    if (!now) return;
    editing = { ...e, was: now.text, at: null };
    draft = typed;
    if (refocus) await focusField();
  }

  function cancelEdit() {
    const e = editing;
    editing = null;
    if (e) void focusLine(e.line);
  }

  function onfieldkey(e: KeyboardEvent) {
    // 한글 조합 중의 Enter와 Esc는 조합의 것이다.
    if (e.isComposing || e.keyCode === 229) return e.stopPropagation();
    // 녹음 글쇠(Mod+Alt+R)는 이 녹음을 닫는다. 그 전에 친 글을 저장한다.
    if (e.altKey && (e.ctrlKey || e.metaKey)) return void finish(false);
    if (e.key !== 'Enter' && e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Enter') void finish(true);
    else cancelEdit();
  }

  /** 다른 곳을 누르면 마친다. 창이 초점을 잃은 것(다른 앱으로 감)은 마침이 아니다. */
  function onfieldblur() {
    if (document.activeElement !== field) void finish(false);
  }

  async function undoFix() {
    const line = session.fix?.line;
    if ((await session.undoFix()) && line !== undefined) await focusLine(line);
  }

  /** "다시 받아 적기": 고친 글이 있으면 사라진다고 한 번 알리고, 한 번 더 눌러야 시작한다. */
  let warned = $state(false);
  $effect(() => {
    if (!session.edited) warned = false;
  });
  function transcribe() {
    if (session.edited && !warned) warned = true;
    else void session.transcribe();
  }

  // 나오는 줄이 바뀌면 보이는 자리로 따라간다(사용자가 위로 올려 읽는 중이어도 나오는 줄은 보이게).
  $effect(() => {
    const i = nowLine;
    if (i < 0) return;
    void tick().then(() => scroller?.querySelectorAll<HTMLElement>('.line')[i]?.scrollIntoView?.({ block: 'nearest' }));
  });

  // 패널이 닫히면(그리고 이 패널이 튼 소리가 있으면) 소리도 멈춘다.
  onDestroy(() => player?.stop());

  /** 패널의 첫 단추에 초점을 준다. */
  export function focus(): void {
    box?.querySelector<HTMLButtonElement>('button')?.focus();
  }

  /** 지난 녹음을 연 뒤: 첫 줄(누르면 들린다)에, 글이 없으면 첫 단추에 초점을 준다. */
  export function focusOpened(): void {
    (box?.querySelector<HTMLButtonElement>('button.line:not(:disabled)') ?? box?.querySelector<HTMLButtonElement>('.ask button, .btns button'))?.focus();
  }

  /** 멈추기. 단추가 사라지며 초점을 잃었으면(그사이 다른 곳을 누르지 않았으면) "요약하기"에 둔다. */
  async function stop() {
    if (!(await session.stop())) return;
    await tick();
    const a = document.activeElement;
    if (a && a !== document.body && !box?.contains(a)) return;
    (box?.querySelector<HTMLButtonElement>('button.summarize') ?? box?.querySelector<HTMLButtonElement>('.btns button'))?.focus();
  }

  let inserting = $state(false);
  async function insert() {
    if (inserting) return;
    inserting = true;
    try {
      if (session.saving) await session.saving;
      await oninsert?.(session.transcript);
    } finally {
      inserting = false;
    }
  }

  /** 잠깐 밝힌 줄(요약 카드의 근거 시각을 눌렀을 때). */
  let lit = $state<number | null>(null);
  let litTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(litTimer));

  /** 그 줄로 굴려 가 잠깐 밝힌다. */
  export function showLine(i: number): void {
    const el = scroller?.querySelectorAll<HTMLElement>('.line')[i];
    if (!scroller || !el) return;
    stick = false;
    scroller.scrollTop += el.getBoundingClientRect().top - scroller.getBoundingClientRect().top - (scroller.clientHeight - el.offsetHeight) / 2;
    lit = i;
    clearTimeout(litTimer);
    litTimer = setTimeout(() => (lit = null), 1800);
  }

  function onscroll() {
    if (!scroller) return;
    stick = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 24;
  }

  /** 줄이 바뀌기 전에 보던 줄의 시각과 보이는 자리. 맨 아래를 보고 있었으면 null. */
  function keptLine(): { ms: number; top: number } | null {
    if (stick || !scroller) return null;
    const view = scroller.getBoundingClientRect();
    const all = [...scroller.querySelectorAll<HTMLElement>('.line')];
    const on = all.find((el) => el.getAttribute('aria-current') === 'true');
    const seen = (el: HTMLElement) => el.getBoundingClientRect().bottom > view.top && el.getBoundingClientRect().top < view.bottom;
    const el = on && seen(on) ? on : all.find(seen);
    return el ? { ms: Number(el.dataset.ms), top: el.getBoundingClientRect().top } : null;
  }

  // 줄 목록이 통째로 바뀌면(`rev`) 그리기 전에 보던 줄을 적어 두고, 그린 뒤 그 시각의 줄을 같은 자리에 둔다.
  let revSeen = untrack(() => session.rev);
  $effect.pre(() => {
    const rev = session.rev;
    if (rev === revSeen) return;
    revSeen = rev;
    const kept = untrack(keptLine);
    lit = null;
    if (!kept) return;
    void tick().then(() => {
      const all = scroller?.querySelectorAll<HTMLElement>('.line');
      const el = all?.[Math.max(0, session.lines.findLastIndex((l) => l.startMs <= kept.ms))];
      if (scroller && el) scroller.scrollTop += el.getBoundingClientRect().top - kept.top;
    });
  });

  let seen = '';
  $effect(() => {
    const now = `${session.rev} ${session.lines.length} ${session.tail?.text ?? ''}`;
    if (now === seen) return;
    seen = now;
    if (!stick) return;
    void tick().then(() => {
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    });
  });

  function close() {
    if (session.close()) onclose?.();
  }

  async function summarize(recId: string) {
    if (session.saving) await session.saving;
    onsummarize?.(recId);
  }

  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Esc는 조합을 거두는 키다. 패널 동작으로 쓰지 않는다.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      // 소리가 나오는 중이면 소리만 멈춘다. 한 번 더 누르면 닫힌다.
      if (player?.playing) player.stop();
      else close();
    } else if (e.code === 'KeyZ' && (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && editLine < 0 && session.fix?.undo.length) {
      e.preventDefault();
      e.stopPropagation();
      void undoFix();
    }
  }
</script>

<!-- 패널 안 단추가 키보드 길이다. 바깥 상자는 Esc만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section data-floats class="rec glass card" class:compact class:tall class:noted={warned || !!session.fix} bind:this={box} {onkeydown} aria-label={REC_TEXT.panelLabel} data-testid="rec-panel" data-state={session.state}>
  <header>
    {#if recording}
      <span class="dot" aria-hidden="true"></span>
      <span class="state">{REC_TEXT.recording}</span>
    {:else if session.state === 'starting'}
      <span class="state">{REC_TEXT.starting}</span>
    {:else}
      <span class="state">{session.opened ? recWhen(session.opened, Date.now()) : REC_TEXT.panelLabel}</span>
    {/if}
    {#if session.state !== 'idle'}<span class="clock" data-testid="rec-clock">{clock}</span>{/if}
    {#if session.state === 'recording'}
      <button class="stop" onclick={() => void stop()}>{REC_TEXT.stop}</button>
    {/if}
    {#if onlist}
      <button class="past" aria-label={REC_TEXT.list} title={REC_TEXT.list} onclick={onlist}>
        <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M6 4h7.5M6 8h7.5M6 12h7.5M2.6 4h.01M2.6 8h.01M2.6 12h.01" /></svg>
        {#if !recording && !session.opened}<span>{REC_TEXT.list}</span>{/if}
      </button>
    {/if}
  </header>

  {#if session.denied}
    <div class="mic" role="alert" data-testid="rec-denied">
      <p>{REC_TEXT.denied}</p>
      {#if onmicsettings}<button class="open" onclick={onmicsettings}>{REC_TEXT.openMicSettings}</button>{/if}
    </div>
  {/if}
  {#if session.silent}<p class="mic" role="alert" data-testid="rec-silent">{REC_TEXT.silent}</p>{/if}
  {#if session.state === 'stopping'}<p class="note">{REC_TEXT.stopping}</p>{/if}
  <!-- 멈춘 뒤 자리가 모자라면(줄어든 모양, 또는 같은 말이 든 요약 안내가 뜰 때) 접는다. -->
  {#if session.showConsent && !(done && (compact || (summarizable && summaryNotice)))}<p class="consent" data-testid="rec-consent">{REC_TEXT.consent}</p>{/if}
  {#if session.needModel && !compact}<ModelCard {session} />{/if}
  {#if stageText}
    <div class="stage" data-stage={session.stage}>
      <p role="status" data-testid={session.finishing ? 'rec-finishing' : 'rec-stage'}>{stageText}</p>
      {#if heard !== null}<Progress value={heard} label={REC_TEXT.progress} />{/if}
    </div>
  {/if}

  <div class="lines" bind:this={scroller} {onscroll} tabindex="-1">
    <!-- 화면 읽기에는 확정된 줄만 읽어 준다. 통째로 바로잡은 글은 다시 읽지 않는다. -->
    <div class="log" role="log" aria-live={session.stage === 'refine' || session.stage === 'done' ? 'off' : 'polite'} aria-label={REC_TEXT.linesLabel}>
      {#each session.lines as l, i (i)}
        {#if editLine === i}
          <div class="line editing" data-ms={l.startMs}>
            <span class="t">{fmtClock(l.startMs)}</span>
            <div class="x">
              <textarea
                bind:this={field}
                bind:value={draft}
                rows="1"
                maxlength="2000"
                spellcheck="false"
                aria-label={REC_TEXT.editLabel(fmtClock(l.startMs))}
                aria-describedby="rec-edit-keys"
                oninput={fit}
                onkeydown={onfieldkey}
                onblur={onfieldblur}
              ></textarea>
              <span class="keys" id="rec-edit-keys">{REC_TEXT.editKeys}</span>
            </div>
          </div>
        {:else if player}
          <button
            class="line"
            class:lit={lit === i}
            class:now={nowLine === i}
            data-ms={l.startMs}
            aria-current={nowLine === i ? 'true' : undefined}
            disabled={recBusy || playId === null}
            title={recBusy ? REC_TEXT.playBlocked : session.canEdit ? REC_TEXT.lineHint : REC_TEXT.playHint}
            aria-keyshortcuts="F2"
            onclick={(e) => press(i, e.detail)}
            ondblclick={(e) => void begin(i, letterAt(e))}
            onkeydown={(e) => {
              if (e.key !== 'F2') return;
              e.preventDefault();
              void begin(i);
            }}
          ><span class="t">{fmtClock(l.startMs)}</span><span class="x" class:gone={l.text === ''}>{l.text || REC_TEXT.emptied}</span></button>
        {:else}
          <p class="line" class:lit={lit === i} data-ms={l.startMs}><span class="t">{fmtClock(l.startMs)}</span><span class="x">{l.text}</span></p>
        {/if}
      {/each}
    </div>
    {#if session.tail}
      <p class="line tail" aria-hidden="true" data-testid="rec-tail"><span class="t">{fmtClock(session.tail.startMs)}</span><span class="x">{session.tail.text}</span></p>
    {/if}
    {#if noLines}<p class="empty" data-testid="rec-nolines">{noLines}</p>{/if}
  </div>

  {#if warned}
    <p class="note" role="alert" data-testid="rec-again-loses">{REC_TEXT.againLoses}</p>
  {:else if session.fix}
    {#key session.fix}<FixNote fix={session.fix} dense={compact} onundo={() => void undoFix()} ongone={() => (session.fix = null)} />{/key}
  {:else if done && !compact && !session.opened}
    <p class="saved" data-testid="rec-saved">{REC_TEXT.saved(clock)}</p>
  {/if}
  {#if done || session.state === 'idle'}
    {#if summarizable && summaryNotice}<p class="note" data-testid="summary-notice">{SUMMARY_TEXT.notice}</p>{/if}
    <div class="btns">
      {#if summarizable}
        <button class="summarize" onclick={() => void summarize(summarizable)}>{SUMMARY_TEXT.summarize}</button>
      {/if}
      {#if session.canTranscribe}
        <button class="again" class:main={session.lines.length === 0} onclick={transcribe}>{session.stage === 'failed' ? REC_TEXT.transcribeAgain : REC_TEXT.transcribe}</button>
      {/if}
      {#if session.lines.length > 0}
        {#if oninsert}<button class="insert" class:main={!summarizable && !compact} aria-busy={inserting} onclick={() => void insert()}>{REC_TEXT.insert}</button>{/if}
        <button class="copy" class:main={!oninsert && !summarizable && !compact} onclick={() => void session.copy()}>{REC_TEXT.copy}</button>
      {/if}
      <button class="close" onclick={close}><span>{REC_TEXT.close}</span><span class="keycap">{REC_TEXT.closeKey}</span></button>
    </div>
  {/if}
</section>

<style>
  .rec {
    position: absolute;
    right: 16px;
    top: 84px;
    bottom: 112px;
    width: 264px;
    padding: 16px 16px 14px;
    border-radius: 22px;
    --warn: #ffb02e;
    background: var(--glass-card);
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    word-break: keep-all;
    overflow-wrap: anywhere;
  }
  :global([data-theme='holo']) .rec { --warn: #c2410c; }
  header { display: flex; align-items: center; gap: 8px; }
  .state { font-size: 13px; font-weight: 700; color: var(--sub); }
  header .state { min-width: 0; }
  .clock { margin-left: auto; white-space: nowrap; font-size: 18px; font-weight: 700; font-variant-numeric: tabular-nums; letter-spacing: -0.2px; }
  .dot { width: 10px; height: 10px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 0 var(--accent); animation: rec-pulse 1.6s ease-out infinite; }
  @keyframes rec-pulse { 0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 55%, transparent); } 100% { box-shadow: 0 0 0 9px transparent; } }
  @media (prefers-reduced-motion: reduce) { .dot { animation: none; } }
  :global([data-effects='plain']) .dot { animation: none; }
  .consent, .note { margin: 0; font-size: 12.5px; line-height: 1.45; padding: 8px 10px; border-radius: 12px; background: var(--inset); }
  .mic { margin: 0; flex: none; font-size: 13px; line-height: 1.5; padding: 10px 12px; border-radius: 14px; background: var(--inset); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--warn) 60%, transparent); }
  .mic p { margin: 0; }
  .mic .open { all: unset; box-sizing: border-box; margin-top: 9px; width: 100%; height: 34px; border-radius: 13px; display: grid; place-items: center; font-size: 14px; font-weight: 700; cursor: pointer; background: var(--grad); color: var(--on-grad); }
  .stage { flex: none; display: flex; flex-direction: column; gap: 7px; }
  .stage p { margin: 0; font-size: 12.5px; line-height: 1.45; font-weight: 700; color: var(--accent); }
  .stage[data-stage='failed'] p { color: var(--warn); }
  .lines { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 5px 4px 4px; }
  .log { display: flex; flex-direction: column; gap: 7px; }
  /* 아직 바뀔 수 있는 글: 맨 아래에 옅게. 확정되면 위의 진한 줄이 된다. */
  .line.tail { padding: 9px 4px 2px; color: var(--sub); opacity: 0.8; }
  .line { margin: 0; display: flex; gap: 9px; font-size: 14px; line-height: 1.45; align-items: baseline; border-radius: 7px; transition: background-color 0.3s, box-shadow 0.3s; }
  /* 줄이 단추일 때(H1): 글 모양은 그대로 두고 안쪽 여백만 조금 준다(밝힌 테두리가 잘리지 않게 목록 여백도 맞췄다). */
  button.line {
    all: unset; box-sizing: border-box; width: 100%; margin: 0; padding: 2px 4px; cursor: pointer;
    display: flex; gap: 9px; font-size: 14px; line-height: 1.45; align-items: baseline; border-radius: 7px; transition: background-color 0.3s, box-shadow 0.3s;
  }
  button.line:disabled { cursor: default; }
  .line.now, .line.lit { background: color-mix(in srgb, var(--accent) 24%, transparent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 24%, transparent); }
  @media (prefers-reduced-motion: reduce) { .line { transition: none; } }
  .t { flex: none; font-size: 11.5px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .x { min-width: 0; }
  .x.gone { color: var(--sub); }
  /* 고치는 줄: 글자 크기와 줄 간격을 그대로 두어 글이 움직이지 않는다. */
  .line.editing { padding: 2px 4px; }
  .editing .x { flex: 1; display: flex; flex-direction: column; gap: 5px; }
  .editing textarea {
    all: unset; box-sizing: border-box; display: block; width: calc(100% + 12px); margin: -4px -6px; padding: 4px 6px; overflow: hidden; white-space: pre-wrap; cursor: text;
    font-size: 14px; line-height: 1.45; border-radius: 8px; background: var(--inset); box-shadow: inset 0 0 0 1.5px var(--accent);
  }
  .keys { padding: 4px 0 2px; font-size: 11.5px; color: var(--sub); }
  .empty { margin: 0; font-size: 13px; line-height: 1.5; color: var(--sub); }
  .saved { margin: 0; font-size: 13.5px; font-weight: 700; }
  .btns { display: flex; gap: 7px; flex-wrap: wrap; }
  header button, .btns button {
    all: unset;
    box-sizing: border-box;
    height: 36px;
    padding: 0 12px;
    border-radius: 13px;
    display: flex; align-items: center; justify-content: center; gap: 8px;
    font-size: 14px; font-weight: 700; white-space: nowrap;
    cursor: pointer;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px var(--keycap);
  }
  .btns button { flex: 1; padding: 0 7px; font-size: 13.5px; }
  .btns .close { gap: 5px; }
  .btns .close .keycap { padding: 1px 5px; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  button.line:focus-visible { outline-offset: -2px; }
  header .past { flex: none; height: 28px; min-width: 28px; padding: 0 8px; gap: 5px; border-radius: 10px; font-size: 12px; color: var(--sub); background: none; }
  header .past:hover { color: var(--text); background: var(--inset); }
  .stop { margin-left: 2px; height: 32px; background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .btns .summarize, .btns .again { flex: 1 0 100%; }
  .btns .summarize, .btns .main { background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .rec.compact { top: auto; height: 236px; }
  /* 고친 낱말의 알림이 있으면 줄이 보일 자리를 더 준다. 요약 카드가 그만큼 준다(`SummaryCard`). */
  .rec.compact.noted { height: 280px; }
  @media (max-width: 1239px) {
    .rec { top: auto; bottom: 110px; height: 300px; width: 240px; }
    .rec.tall:not(.compact) { height: auto; min-height: 300px; max-height: min(440px, calc(100vh - 194px)); }
    .btns .close .keycap { display: none; }
    .rec.compact { height: 170px; }
    .rec.compact.noted { height: 236px; }
    /* 좁은 패널의 녹음 중 머리: 점과 지난 시간이 말하므로 글은 화면 읽기에만 남긴다. */
    .rec[data-state='recording'] .state { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  }
</style>

<script module lang="ts">
  import { BOTTOM_PAD, TOP_PAD } from '../view/layout';
  import { sheetPose } from './fanLayout';

  /** 종이 아래 시각 글·출처 점 줄과, 고른 종이 아래 단추 줄이 차지하는 높이(px). */
  const CAPTION_H = 44;
  const ACTIONS_H = 100;
  /** 초점 종이를 들어 올리는 정도(종이 높이 비율)와 키우는 배율. */
  export const FOCUS_LIFT = 0.07;
  export const FOCUS_SCALE = 1.1;
  /** 종이 한 장의 가장 큰 폭(px). 넓은 창에서도 부채가 화면을 다 덮지 않게. */
  const MAX_SHEET_W = 260;
  const A4 = 297 / 210;
  /** 종이 틀 비(높이/폭)의 범위. 쪽 그림의 비가 이 밖이면 잘라 쓴다. */
  const ASPECT_MIN = 0.4;
  const ASPECT_MAX = 2.5;

  /**
   * 축소 그림(정리한 SVG 글)의 쪽 비(높이/폭). 맨 바깥 `<svg>`의 viewBox(없으면 width·height)에서 읽는다.
   * 읽을 수 없으면 null.
   */
  export function svgAspect(svg: string): number | null {
    const head = /<svg\b[^>]*>/i.exec(svg)?.[0];
    if (!head) return null;
    let w = NaN;
    let h = NaN;
    const vb = /\bviewBox\s*=\s*["']\s*[-\d.eE+]+[\s,]+[-\d.eE+]+[\s,]+([\d.eE+]+)[\s,]+([\d.eE+]+)\s*["']/.exec(head);
    if (vb) {
      w = Number(vb[1]);
      h = Number(vb[2]);
    } else {
      w = Number(/\bwidth\s*=\s*["']([\d.]+)/.exec(head)?.[1]);
      h = Number(/\bheight\s*=\s*["']([\d.]+)/.exec(head)?.[1]);
    }
    if (!(w > 0) || !(h > 0)) return null;
    return Math.min(ASPECT_MAX, Math.max(ASPECT_MIN, h / w));
  }

  /**
   * 펼친 부채가 놓일 자리와 종이 크기. `aspect`는 종이 틀의 비(높이/폭, 기본 A4 세로)로, 쪽 그림의 비에 맞춘다. 부채는 창 전체를 덮는 층에 그리고, 지금 종이(가운데)의 오른쪽 절반쯤부터
   * 창 오른쪽 끝까지(위 알약 줄·아래 입력 막대 자리는 비운다)에 펼친다. `w`·`h`는 층의 크기(px).
   */
  export function fanGeometry(w: number, h: number, count: number, aspect: number = A4) {
    const ar = Number.isFinite(aspect) && aspect > 0 ? Math.min(ASPECT_MAX, Math.max(ASPECT_MIN, aspect)) : A4;
    const W = w > 0 ? w : 1440;
    const H = h > 0 ? h : 900;
    const left = Math.round(W * 0.47);
    const right = W - 28;
    const top = TOP_PAD - 24;
    const bottom = H - BOTTOM_PAD + 24;
    const span = Math.max(120, right - left);
    const c = Math.max(1, count);
    const last = sheetPose(c - 1, c);
    const lean = ar * Math.sin((last.angle * Math.PI) / 180);
    // 가로: 첫 장 폭 + 비켜난 만큼 + 끝 장이 기운 만큼 + 초점 종이를 키운 여유.
    const unitsX = 1 + last.dx + lean + (FOCUS_SCALE - 1) * 2;
    // 세로: 종이 높이(들어 올림·키움 포함) + 끝 장이 내려간 만큼, 아래 글줄·단추 줄은 따로.
    const availY = Math.max(120, bottom - top - CAPTION_H - ACTIONS_H);
    const unitsY = ar * (FOCUS_SCALE + FOCUS_LIFT) + last.dy + Math.sin((last.angle * Math.PI) / 180) / 2;
    const sw = Math.max(56, Math.min(span / unitsX, availY / unitsY, MAX_SHEET_W));
    const sh = sw * ar;
    const x0 = left + (span - sw * unitsX) / 2 + sw * (FOCUS_SCALE - 1);
    const y0 = top + (availY - sw * unitsY) / 2 + sh * (FOCUS_SCALE - 1 + FOCUS_LIFT);
    return { left, right, top, bottom, span, sw, sh, x0, y0 };
  }
</script>

<script lang="ts">
  // 펼친 기록 부채: 지난 모습을 종이 오른쪽으로 부채꼴로 펼친다(`role="listbox"`, 종이 하나가 `option`).
  // 그리는 것은 창(`fan.window`) 안의 종이뿐이다(5~9장). 종이 안은 핵심부가 그린 쪽 그림(정리한 SVG)을 줄여 넣을 뿐
  // 효과를 쓰지 않는다. 테두리 빛·펼침 움직임·출처 점은 종이 바깥에만 쓴다.
  // 층은 부모(창 전체를 덮는 자리)를 채운다. 초점: 펼치면 가장 최근 종이로 온다. 닫은 뒤 초점은 부른 쪽이 돌린다.
  import { tick, untrack } from 'svelte';
  import type { HistoryEntry, HistorySource } from '../protocol';
  import type { HistoryFan } from './historyFan.svelte';
  import { FAN_STEP_X, fanOpacity, STACK_ANGLES, visibleCount } from './fanLayout';
  import { HISTORY_TEXT, timeLabel } from './historyText';

  let {
    fan,
    nowMs,
    onrestore,
    onclose,
  }: {
    fan: HistoryFan;
    /** 시각 글의 기준 시각(ms). */
    nowMs: number;
    /** `이 모습으로 돌아가기`(고른 모습이 있고 돌아갈 수 있을 때만). 돌아가기는 부른 쪽이 한다. */
    onrestore: () => void;
    /** `닫기`·Esc·종이 쪽으로 끌어 접기. 접기와 초점 돌리기는 부른 쪽이 한다. */
    onclose: () => void;
  } = $props();

  let w = $state(typeof window !== 'undefined' ? window.innerWidth : 0);
  let h = $state(typeof window !== 'undefined' ? window.innerHeight : 0);

  const geo0 = $derived(fanGeometry(w, h, 1));
  // 창 너비에 맞춘 장수(5~9). 펼친 부채가 쓰는 가로 폭으로 센다.
  $effect(() => {
    const n = visibleCount(geo0.span);
    untrack(() => {
      if (fan.visible !== n) fan.visible = n;
    });
  });

  const win = $derived(fan.window);
  const shown = $derived(fan.entries.slice(win.first, win.last + 1));
  const count = $derived(Math.max(1, shown.length));
  /**
   * 종이 틀의 비: 받은 축소 그림 가운데 초점에 가장 가까운 것의 쪽 비(가로 문서면 가로로 긴 틀). 아직 없으면 A4 세로.
   * 한 부채 안의 틀은 모두 같은 비다(모습마다 비가 다르면 그 그림만 틀 안에 맞춰 줄어든다).
   */
  const aspect = $derived.by(() => {
    const f = Math.max(0, focusLocal);
    let best: number | null = null;
    let bestD = Infinity;
    shown.forEach((e, i) => {
      const t = fan.thumbs.get(e.version);
      if (!t || t === 'unreadable') return;
      const a = svgAspect(t);
      if (a !== null && Math.abs(i - f) < bestD) {
        best = a;
        bestD = Math.abs(i - f);
      }
    });
    return best ?? A4;
  });
  const geo = $derived(fanGeometry(w, h, count, aspect));
  const focusLocal = $derived(fan.focusIndex - win.first);
  const selectedEntry = $derived(fan.selected === null ? null : (fan.entries.find((e) => e.version === fan.selected) ?? null));
  const selectedLocal = $derived(selectedEntry ? shown.indexOf(selectedEntry) : -1);

  /** 처음 그린 뒤 한 박자 늦게 펼친다(겹친 종이 자리에서 부채꼴로 0.3초 한 번). */
  let spread = $state(false);
  $effect(() => {
    if (spread) return;
    if (typeof requestAnimationFrame !== 'function') {
      spread = true;
      return;
    }
    const id = requestAnimationFrame(() => requestAnimationFrame(() => (spread = true)));
    return () => cancelAnimationFrame(id);
  });

  const SOURCE_STYLE: Record<HistorySource, { color: string; hollow: boolean }> = {
    typed: { color: 'var(--mark-b)', hollow: false },
    replace: { color: 'var(--mark-a)', hollow: false },
    restore: { color: 'var(--fan-stroke-0)', hollow: true },
    revert: { color: 'var(--fan-stroke-0)', hollow: true },
    ai: { color: 'var(--mark-a)', hollow: true },
    check: { color: 'var(--mark-b)', hollow: true },
  };

  function caption(e: HistoryEntry): string {
    return e.original ? HISTORY_TEXT.originalSheet : timeLabel(e.atMs, nowMs);
  }

  /** 화면 읽기 이름: 시각 글 + ', ' + 출처 이름들. 0번은 `받은 그대로`. 읽을 수 없으면 끝에 그 글. */
  function nameOf(e: HistoryEntry): string {
    const parts = e.original ? [HISTORY_TEXT.originalSheet] : [caption(e), ...e.sources.map((s) => HISTORY_TEXT.source[s])];
    if (!e.readable || fan.thumbs.get(e.version) === 'unreadable') parts.push(HISTORY_TEXT.unreadable);
    return parts.join(', ');
  }

  /** 창 안 `i`번째 종이의 자리(층 좌표)와 기울기. */
  function poseOf(i: number) {
    const p = sheetPose(i, count);
    const focused = i === focusLocal;
    const x = geo.x0 + p.dx * geo.sw;
    const y = geo.y0 + p.dy * geo.sw;
    if (!spread) {
      // 펼치기 전: 지금 종이 쪽(왼쪽)에 겹친 종이처럼 모여 있다.
      return { x: geo.x0 - geo.sw * 0.5, y: geo.y0, rot: STACK_ANGLES[2], lift: 0, scale: 0.96, cx: x + geo.sw / 2, by: y + geo.sh, drop: 0 };
    }
    return {
      x,
      y,
      rot: focused ? p.angle * 0.25 : p.angle,
      lift: focused ? -geo.sh * FOCUS_LIFT : 0,
      scale: focused ? FOCUS_SCALE : 1,
      cx: x + geo.sw / 2,
      by: y + geo.sh,
      drop: (geo.sw / 2) * Math.sin((Math.abs(focused ? p.angle * 0.25 : p.angle) * Math.PI) / 180),
    };
  }

  function zOf(i: number): number {
    if (i === focusLocal) return 40;
    if (i === selectedLocal) return 39;
    return 30 - Math.abs(i - Math.max(0, focusLocal));
  }

  const status = $derived.by((): string => {
    if (fan.selected === null) return '';
    if (fan.diffState === 'unreadable') return HISTORY_TEXT.unreadable;
    const d = fan.diff;
    if (!d || fan.diffState === 'busy') return '';
    if (d.tooMany) return HISTORY_TEXT.tooMany;
    const n = d.added + d.changed + d.removed;
    return n === 0 ? HISTORY_TEXT.same : HISTORY_TEXT.diffCount(n);
  });
  const canRestore = $derived(!!selectedEntry && !selectedEntry.current && selectedEntry.readable && fan.diffState !== 'unreadable');

  // 단추 줄 자리: 고른 종이(창 안에 있으면) 아래, 층 안으로 잡는다.
  const actionsX = $derived.by(() => {
    const half = 150;
    const cx = selectedLocal >= 0 ? poseOf(selectedLocal).cx : geo.left + geo.span / 2;
    return Math.max(geo.left + half, Math.min(geo.right - half, cx));
  });
  const actionsY = $derived(geo.y0 + sheetPose(count - 1, count).dy * geo.sw + geo.sh + CAPTION_H + 10 + (geo.sw / 2) * Math.sin((sheetPose(count - 1, count).angle * Math.PI) / 180));

  // ---- 초점 ----
  let root = $state<HTMLDivElement>();
  let listEl = $state<HTMLDivElement>();
  let restoreBtn = $state<HTMLButtonElement>();
  let closeBtn = $state<HTMLButtonElement>();
  const optId = (v: number) => `fan-${String(fan.docId).replace(/[^A-Za-z0-9_-]/g, '_')}-v${v}`;

  /** 초점 종이(없으면 목록 상자)에 글쇠 초점을 둔다. */
  export function focusSheet(): void {
    const v = fan.focus;
    const el = v === null ? null : (root?.querySelector<HTMLElement>(`#${optId(v)}`) ?? null);
    // 빈 목록이면 보이는 초점 자리는 닫기 단추다.
    (el ?? (fan.empty ? closeBtn : null) ?? listEl)?.focus({ preventScroll: true });
  }

  // 펼친 뒤 목록이 오면 가장 최근 종이로 초점(한 번).
  let focusedOnce = false;
  $effect(() => {
    if (focusedOnce || !fan.open || fan.loading) return;
    focusedOnce = true;
    void tick().then(focusSheet);
  });

  function inside(): boolean {
    const a = document.activeElement;
    return !!root && !!a && root.contains(a);
  }

  /** 초점이 부채 밖의 다른 카드나 단추에 있다. 그때의 글쇠는 그것의 몫이다(닫기만 부채가 먼저 받는다). */
  function elsewhere(): boolean {
    const a = document.activeElement as HTMLElement | null;
    return !!a && a !== document.body && a.tabIndex >= 0 && !inside() && !a.closest('.scroller');
  }

  function moveFocus(key: 'ArrowLeft' | 'ArrowRight' | 'ArrowUp' | 'ArrowDown' | 'Home' | 'End') {
    const was = inside();
    fan.move(key);
    if (was) void tick().then(focusSheet);
  }

  /** Tab·Shift+Tab: 돌아가기 → 닫기 → 종이 사이를 돈다(부채 밖으로 나가지 않는다). */
  function cycle(e: KeyboardEvent) {
    const stops: HTMLElement[] = [];
    if (restoreBtn && !restoreBtn.disabled) stops.push(restoreBtn);
    if (closeBtn) stops.push(closeBtn);
    stops.push(listEl!);
    const a = document.activeElement as HTMLElement | null;
    let i = stops.findIndex((s) => s === a || (s === listEl && !!a && listEl!.contains(a)));
    if (i < 0) i = stops.length - 1;
    const next = stops[(i + (e.shiftKey ? stops.length - 1 : 1)) % stops.length];
    if (next === listEl) focusSheet();
    else next.focus();
  }

  /**
   * 부채의 글쇠. 쓴 글쇠면 기본 동작을 막고 true. 위쪽이 창 글쇠 처리보다 먼저 넘겨도 된다(입력 막대에 초점이 있을 때는 넘기지 않는다).
   * ←·→·↑·↓·Home·End 옮기기, Enter·Space 고르기(이미 고른 종이면 돌아가기 단추로), Esc 닫기, Tab 부채 안에서 돌기.
   */
  export function handleKey(e: KeyboardEvent): boolean {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return false;
    if (e.key !== 'Escape' && elsewhere()) return false;
    const onButton = (document.activeElement as HTMLElement | null)?.tagName === 'BUTTON' && inside();
    switch (e.key) {
      case 'ArrowLeft':
      case 'ArrowRight':
      case 'ArrowUp':
      case 'ArrowDown':
      case 'Home':
      case 'End':
        moveFocus(e.key);
        break;
      case 'Enter':
      case ' ': {
        if (onButton) return false; // 단추가 스스로 받는다
        const v = fan.focus;
        if (v === null) return false;
        if (fan.selected === v) {
          void tick().then(() => (canRestore ? restoreBtn : closeBtn)?.focus());
        } else {
          void fan.select(v);
        }
        break;
      }
      case 'Escape':
        onclose();
        break;
      case 'Tab':
        cycle(e);
        break;
      default:
        return false;
    }
    e.preventDefault();
    e.stopPropagation();
    return true;
  }

  function onkeydown(e: KeyboardEvent) {
    handleKey(e);
  }

  // ---- 끌어 접기 ----
  /** 종이 쪽(왼쪽)으로 이만큼 넘게 밀면 접는다(px). */
  const DRAG_CLOSE_PX = 40;
  let drag: { x: number; y: number; done: boolean } | null = null;
  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest('button')) return;
    drag = { x: e.clientX, y: e.clientY, done: false };
  }
  function onpointermove(e: PointerEvent) {
    if (!drag || drag.done) return;
    if (drag.x - e.clientX > DRAG_CLOSE_PX) {
      drag.done = true;
      onclose();
    }
  }
  function onpointerup() {
    drag = null;
  }

  function pick(v: number) {
    if (drag?.done) return;
    void fan.select(v);
  }
</script>

<svelte:window bind:innerWidth={w} bind:innerHeight={h} />

<div class="layer" class:spread bind:this={root} style:--sw="{geo.sw}px" style:--sh="{geo.sh}px">
  <!-- 부채 받침: 유리판 한 장(지금 종이의 오른쪽 일부를 덮는다. 종이 그림은 건드리지 않는다). 그 위 옅은 빛. -->
  {#if !fan.empty}
  <div
    class="panel glass card"
    aria-hidden="true"
    style:left="{geo.left - 16}px"
    style:top="{geo.top}px"
    style:width="{geo.span + 16}px"
    style:height="{geo.bottom - geo.top}px"
  >
    <div class="halo"></div>
  </div>
  {/if}
  <!-- 목록 상자: 종이마다 option. 초점은 종이 하나에만(굴리는 tabindex). -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="list"
    role="listbox"
    aria-label={HISTORY_TEXT.fanName}
    aria-busy={fan.loading}
    tabindex={shown.length === 0 ? 0 : -1}
    bind:this={listEl}
    {onkeydown}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
  >
    {#each shown as e, i (e.version)}
      {@const p = poseOf(i)}
      {@const thumb = fan.thumbs.get(e.version)}
      {@const k = fanOpacity(i)}
      {@const unreadable = !e.readable || thumb === 'unreadable'}
      <div
        class="opt"
        class:focused={i === focusLocal}
        class:selected={fan.selected === e.version}
        role="option"
        id={optId(e.version)}
        aria-selected={fan.selected === e.version}
        aria-label={nameOf(e)}
        aria-posinset={win.first + i + 1}
        aria-setsize={fan.entries.length}
        tabindex={i === focusLocal ? 0 : -1}
        style:left="{p.x}px"
        style:top="{p.y}px"
        style:z-index={zOf(i)}
        style:--i={i}
        onclick={() => pick(e.version)}
        onkeydown={() => {}}
      >
        <div
          class="frame"
          style="--fill: var(--fan-fill-{k}); --stroke: var(--fan-stroke-{k}); transform: translateY({p.lift}px) rotate({p.rot}deg) scale({p.scale});"
        >
          {#if unreadable}
            <div class="paper void"><span>{HISTORY_TEXT.unreadable}</span></div>
          {:else if thumb}
            <div class="paper">{@html thumb}</div>
          {:else}
            <div class="paper"></div>
          {/if}
        </div>
        <div class="cap" aria-hidden="true" style:width="{Math.max(48, geo.sw * FAN_STEP_X - 6)}px" style:--drop="{p.drop}px">
          <span class="when">{caption(e)}</span>
          {#if !e.original && e.sources.length > 0}
            <span class="dots">
              {#each e.sources as s (s)}
                <span
                  class="dot"
                  class:hollow={SOURCE_STYLE[s].hollow}
                  data-source={s}
                  style="--dot: {SOURCE_STYLE[s].color};"
                  aria-hidden="true"
                ></span>
              {/each}
            </span>
          {/if}
        </div>
      </div>
    {/each}
  </div>

  {#if fan.empty}
    <div class="empty glass card" style:left="{geo.left + geo.span / 2}px" style:top="{geo.top + (geo.bottom - geo.top) / 2}px">
      <p>{HISTORY_TEXT.empty}</p>
      <div class="btns">
        <button class="no" bind:this={closeBtn} onclick={() => onclose()} onkeydown={onkeydown}>{HISTORY_TEXT.close}</button>
      </div>
    </div>
  {:else if selectedEntry}
    <div class="actions glass card" style:left="{actionsX}px" style:top="{actionsY}px">
      <p class="status" role="status">{status}</p>
      <div class="btns">
        <button
          class="ok"
          bind:this={restoreBtn}
          disabled={!canRestore}
          onclick={() => {
            if (canRestore) onrestore();
          }}
          onkeydown={onkeydown}>{HISTORY_TEXT.restore}</button
        >
        <button class="no" bind:this={closeBtn} onclick={() => onclose()} onkeydown={onkeydown}>{HISTORY_TEXT.close}</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .layer {
    position: absolute;
    inset: 0;
    z-index: 5;
    pointer-events: none;
  }
  .layer .panel {
    position: absolute;
    border-radius: 28px;
    overflow: hidden;
    opacity: 0;
    /* 종이 위에 놓여도 시각 글이 읽히게 거의 불투명한 유리(테마의 막대 바탕과 같다). */
    background: var(--glass-bar);
  }
  .spread .panel { opacity: 1; }
  /* 부채 뒤의 옅은 빛(종이 바깥). */
  .halo {
    position: absolute;
    inset: 10%;
    background: radial-gradient(closest-side, var(--mark-b), transparent);
    opacity: 0;
    filter: blur(40px);
    pointer-events: none;
  }
  .spread .halo { opacity: 0.22; }
  .list {
    position: absolute;
    inset: 0;
    outline: none;
  }
  .opt {
    position: absolute;
    width: var(--sw);
    height: var(--sh);
    pointer-events: auto;
    cursor: pointer;
    outline: none;
  }
  .frame {
    position: absolute;
    inset: 0;
    padding: 5px;
    box-sizing: border-box;
    border-radius: 6px;
    background: var(--fill);
    border: 1px solid var(--stroke);
    box-shadow: var(--glass-shadow);
    transform-origin: 50% 100%;
  }
  /* 종이: 흰 바탕에 쪽 그림만(효과 없음). SVG는 viewBox를 지켜 칸 안에 맞춰 줄어든다. */
  .paper {
    position: absolute;
    inset: 5px;
    background: #fff;
    overflow: hidden;
  }
  .paper :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
  /* 읽을 수 없는 모습: 종이 대신 테마의 막힌 유리(뒤 종이가 비치지 않게). */
  .paper.void {
    background: linear-gradient(var(--inset), var(--inset)), var(--glass-solid);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 10px;
    text-align: center;
    font-size: 12px;
    line-height: 1.5;
    color: var(--sub);
    word-break: keep-all;
  }
  /* 고른 종이·초점 종이: 빛 고리 안쪽이 뒤의 이웃 종이를 비치지 않게 막힌 바탕(테마 유리 위에 같은 채움). */
  .selected .frame,
  .focused .frame {
    background: linear-gradient(var(--fill), var(--fill)), var(--glass-solid);
  }
  .selected .frame {
    border-color: var(--mark-b);
    box-shadow: 0 0 0 2px var(--mark-b), 0 0 26px 6px var(--mark-b);
  }
  .opt:focus-visible .frame { outline: 2px solid var(--accent); outline-offset: 4px; }
  .cap {
    position: absolute;
    top: calc(var(--sh) + 12px + var(--drop, 0px));
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    line-height: 1.25;
    text-align: center;
    color: var(--sub);
    word-break: keep-all;
    pointer-events: none;
  }
  .focused .cap, .selected .cap { color: var(--text); font-weight: 700; }
  .dots { display: flex; gap: 4px; }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dot);
    box-sizing: border-box;
  }
  .dot.hollow { background: transparent; border: 1.5px solid var(--dot); }
  .empty, .actions {
    position: absolute;
    transform: translate(-50%, 0);
    padding: 12px 14px;
    border-radius: 16px;
    pointer-events: auto;
  }
  .empty { transform: translate(-50%, -50%); text-align: center; }
  .empty p, .status { margin: 0; font-size: 13px; color: var(--text); min-height: 1.3em; text-align: center; }
  .status { font-weight: 700; }
  .btns { display: flex; gap: 8px; margin-top: 10px; justify-content: center; }
  button {
    all: unset;
    box-sizing: border-box;
    height: 32px;
    padding: 0 14px;
    border-radius: 11px;
    display: flex;
    align-items: center;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  button:disabled { opacity: 0.45; cursor: default; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); color: var(--text); }
  :global([data-effects='plain']) .frame { box-shadow: none; }
  :global([data-effects='plain']) .selected .frame { box-shadow: none; outline: 2px solid var(--mark-b); outline-offset: 1px; }
  :global([data-effects='plain']) .halo { display: none; }
  @media (prefers-reduced-motion: no-preference) {
    .opt { transition: left 0.3s ease, top 0.3s ease; }
    .frame { transition: transform 0.3s cubic-bezier(0.2, 0.8, 0.2, 1), box-shadow 0.2s; }
    .halo, .panel { transition: opacity 0.3s; }
    :global([data-effects='plain']) .opt, :global([data-effects='plain']) .frame { transition: none; }
    :global([data-effects='plain']) .halo, :global([data-effects='plain']) .panel { transition: none; }
  }
</style>

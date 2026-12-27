<script lang="ts">
  // 용지 판: 종이 여섯, 세로·가로, 여백 네 칸. 고르면 바로 문서에 들어가고 판은 열려 있어 이어 바꿔 볼 수 있다.
  // 탭 멈춤은 하나, 화살표로 옮기고 Enter/Space로 고른다. 여백 칸에서는 ↑↓가 1mm, ←→는 글자 사이(끝에서는 옆 칸)다.
  // Esc와 바깥 누름으로 닫힌다. 종이의 여백 금은 바깥이 아니다: 판을 연 채 끌 수 있다.
  import { onMount, tick } from 'svelte';
  import type { PageSetup } from '../protocol';
  import type { EditorSession } from './editor.svelte';
  import {
    CELLS, PAPERS, SIDES, clampMargin, fits, isPaper, marginKey, mmText, moveSetupCell, parseMm, pickedVals, sizeText, stepMargin, toHu, toMm, withMargin,
    type SetupCell, type Side,
  } from './pageSetup';
  import type { PageSetupSession } from './pageSetupSession.svelte';
  import { PAGE_SETUP_TEXT, SIDE_NAMES } from './pageSetupText';

  let {
    session,
    editor,
    width,
    onclose,
  }: {
    session: PageSetupSession;
    editor: Pick<EditorSession, 'dispatch'>;
    /** 보이는 영역의 너비(px). */
    width: number;
    /** 닫기. `refocus`면 편집면으로 초점을 돌린다. */
    onclose: (refocus: boolean) => void;
  } = $props();

  let box = $state<HTMLElement | null>(null);
  /** 쓰는 중인 여백 칸의 글(아직 문서에 넣지 않았다)과 쓰기 시작한 쪽의 용지(그사이 문서를 넘겨 다른 구역이 보일 수 있다). */
  let draft = $state.raw<{ side: Side; text: string; of: PageSetup } | null>(null);

  const now = $derived(session.panel);
  const vals = $derived(now && session.vals(now));
  const keyOf = (side: Side): Side => marginKey(side, !!now?.mirrored);
  const isOn = (c: SetupCell): boolean =>
    !!vals && (c.kind === 'paper' ? isPaper(vals, c.paper) : c.kind === 'turn' && c.landscape === vals.landscape);
  /** 본문이 30mm보다 작아지는 종이는 고를 수 없다. */
  const off = (c: SetupCell): boolean => !!vals && !isOn(c) && !fits(pickedVals(c, vals));

  // 첫 초점: 지금 종이(없으면 지금 방향). 바꿀 수 없으면 판 자체가 받아 Esc를 듣는다.
  let at = $state(0);
  const cellAt = (i: number) => box?.querySelector<HTMLElement>(`[data-cell="${i}"]`) ?? null;
  onMount(() => {
    const i = CELLS.findIndex(isOn);
    if (i >= 0) at = i;
    const frame = requestAnimationFrame(() => (now?.locked ? box : cellAt(at))?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  function pick(c: SetupCell): void {
    if (now && vals && !off(c)) session.choose(now, pickedVals(c, vals));
  }

  /** 쓰던 값을 넣는다. 숫자가 아니거나 보이던 값 그대로면 그 칸을 되돌리기만 한다. */
  function commit(): void {
    const d = draft;
    draft = null;
    if (!d || !now) return;
    const s = d.of.section === now.section ? now : d.of;
    const v = session.vals(s);
    const key = marginKey(d.side, s.mirrored);
    const mm = parseMm(d.text);
    if (mm === null || mm === Number(mmText(v.margins[key]))) return;
    session.choose(s, withMargin(v, key, clampMargin(v, key, toHu(mm))));
  }

  function step(side: Side, by: 1 | -1): void {
    if (!now || !vals) return;
    const key = keyOf(side);
    const typed = draft?.side === side ? parseMm(draft.text) : null;
    draft = null;
    session.choose(now, withMargin(vals, key, stepMargin(vals, key, typed ?? toMm(vals.margins[key]), by)));
  }

  function go(i: number): void {
    at = i;
    const el = cellAt(i);
    el?.focus({ preventScroll: true });
    if (el instanceof HTMLInputElement) el.select();
  }

  function begin(side: Side, text: string): void {
    if (now) draft = { side, text, of: draft?.of ?? now };
  }

  function onkeydown(e: KeyboardEvent): void {
    if (e.isComposing) return;
    const done = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    if (e.key === 'Escape') {
      done();
      draft = null;
      onclose(true);
      return;
    }
    // 고른 것을 판에서 바로 되돌린다. 숫자를 쓰는 중이면 그 칸의 되돌리기다.
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !draft) {
      const k = e.key.toLowerCase();
      const kind = k === 'y' || (k === 'z' && e.shiftKey) ? 'redo' : k === 'z' ? 'undo' : null;
      if (kind) {
        done();
        editor.dispatch({ kind });
      }
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || !now || now.locked) return;
    const c = CELLS[at];
    if (c.kind === 'margin' && e.target instanceof HTMLInputElement) {
      const input = e.target;
      if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
        done();
        return step(c.side, e.key === 'ArrowUp' ? 1 : -1);
      }
      if (e.key === 'Enter') {
        done();
        commit();
        // 넣은 값이 칸에 적힌 뒤에.
        return void tick().then(() => input.select());
      }
      // 글자 사이를 옮긴다. 칸의 끝에서 더 가면 옆 칸이다.
      const { selectionStart: a, selectionEnd: b } = input;
      const edge = !e.shiftKey && a === b && ((e.key === 'ArrowLeft' && a === 0) || (e.key === 'ArrowRight' && a === input.value.length));
      if (!edge) return;
    }
    const to = moveSetupCell(at, e.key);
    if (to === null) return;
    done();
    if (to !== at) go(to);
  }

  /** 초점이 판 밖의 다른 것으로 옮겨 가면 닫는다(창이 가려진 것은 아니다). */
  function onfocusout(e: FocusEvent): void {
    if (e.relatedTarget instanceof Node && !box?.contains(e.relatedTarget)) onclose(false);
  }

  /** 판 안 누름은 종이로 올라가지 않는다(편집면은 `mousedown`을 막으므로, 올라가면 여백 칸을 누를 수 없다). 바깥 누름은 쓰던 값을 넣고 닫는다(여백 금은 빼고). */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => e.stopPropagation();
    const outside = (e: Event) => {
      if (!(e.target instanceof Node) || node.contains(e.target)) return;
      commit();
      if (!(e.target instanceof Element && e.target.closest('[data-margin-grip]'))) onclose(false);
    };
    node.addEventListener('pointerdown', stop);
    node.addEventListener('mousedown', stop);
    window.addEventListener('pointerdown', outside, true);
    return () => {
      node.removeEventListener('pointerdown', stop);
      node.removeEventListener('mousedown', stop);
      window.removeEventListener('pointerdown', outside, true);
    };
  }

  const notes = $derived.by(() => {
    if (!now || !vals) return [];
    if (now.locked) return [PAGE_SETUP_TEXT.locked];
    if (session.slow) return [PAGE_SETUP_TEXT.slow];
    return [
      PAPERS.some((p) => isPaper(vals, p)) ? '' : sizeText(vals),
      now.sections > 1 ? PAGE_SETUP_TEXT.onlySection(now.section + 1) : '',
      now.wide > 0 ? PAGE_SETUP_TEXT.wide(now.wide) : '',
    ].filter((t) => t !== '');
  });

  /** 작은 종이의 크기(px): 여섯 종이를 같은 비율로 줄여 크기 차이가 보인다. */
  const PER_HU = 46 / PAPERS[1].height;
  /** 첫 여백 칸의 번호. */
  const MARGINS = CELLS.length - SIDES.length;
</script>

<!-- 화면 위쪽에 붙어 있다: 문서를 넘겨도 판은 그 자리다. -->
<div class="dock" style:width="{width}px">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div data-floats
    class="tool glass"
    role="toolbar"
    aria-label={PAGE_SETUP_TEXT.tool}
    data-testid="page-setup-tool"
    tabindex={now?.locked ? 0 : -1}
    bind:this={box}
    {onkeydown}
    {onfocusout}
    {@attach guard}
  >
    {#if now && vals && !now.locked}
      <div class="cells">
        {#each CELLS.slice(0, MARGINS) as c, i (i)}
          {@const paper = c.kind === 'paper' ? c.paper : PAPERS[0]}
          {@const lying = c.kind === 'turn' && c.landscape}
          {#if i === PAPERS.length}<span class="gap" aria-hidden="true"></span>{/if}
          <button
            type="button"
            class:on={isOn(c)}
            data-cell={i}
            tabindex={at === i ? 0 : -1}
            aria-pressed={isOn(c)}
            aria-disabled={off(c) ? 'true' : undefined}
            onfocus={() => (at = i)}
            onclick={() => { go(i); pick(c); }}
          >
            <span
              class="sheet"
              class:lines={c.kind === 'turn'}
              style:width="{(lying ? paper.height : paper.width) * PER_HU}px"
              style:height="{(lying ? paper.width : paper.height) * PER_HU}px"
            ></span>
            <span>{c.kind === 'paper' ? c.paper.name : lying ? PAGE_SETUP_TEXT.landscape : PAGE_SETUP_TEXT.portrait}</span>
          </button>
        {/each}
        <span class="gap" aria-hidden="true"></span>
        <div class="margins">
          {#each SIDES as side, k (side)}
            {@const i = MARGINS + k}
            {@const value = mmText(vals.margins[keyOf(side)])}
            <label>
              <span>{SIDE_NAMES[side]}</span>
              <input
                type="text"
                inputmode="decimal"
                autocomplete="off"
                spellcheck="false"
                role="spinbutton"
                aria-label={PAGE_SETUP_TEXT.margin(side)}
                aria-valuenow={Number(value)}
                data-cell={i}
                tabindex={at === i ? 0 : -1}
                value={draft?.side === side ? draft.text : value}
                oninput={(e) => begin(side, e.currentTarget.value)}
                onfocus={() => (at = i)}
                onblur={commit}
              />
            </label>
          {/each}
        </div>
      </div>
    {/if}
    {#if notes.length > 0}<p class="note" role={session.slow ? 'status' : 'note'}>{#each notes as t (t)}<span>{t}</span>{/each}</p>{/if}
  </div>
</div>

<style>
  .dock {
    position: sticky;
    top: 64px;
    left: 0;
    height: 0;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    z-index: 6;
    pointer-events: none;
  }
  .tool {
    pointer-events: auto;
    max-width: calc(100% - 16px);
    padding: 8px 12px;
    border-radius: 20px;
    outline: none;
  }
  .cells { display: flex; align-items: stretch; gap: 2px; }
  .gap { width: 1px; margin: 6px 8px; background: color-mix(in srgb, var(--text) 18%, transparent); }
  button {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 5px;
    min-width: 46px;
    padding: 6px 5px 5px;
    border: 0;
    border-radius: 12px;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    line-height: 16px;
    white-space: nowrap;
    transition: background 0.15s;
  }
  .sheet {
    border-radius: 2px;
    background: color-mix(in srgb, var(--text) 10%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 50%, transparent);
  }
  /* 방향 칸의 종이에는 글줄이 보인다. */
  .sheet.lines {
    background:
      repeating-linear-gradient(to bottom, color-mix(in srgb, var(--text) 55%, transparent) 0 1px, transparent 1px 5px) content-box,
      color-mix(in srgb, var(--text) 10%, transparent);
    padding: 6px 5px;
  }
  button:hover { background: color-mix(in srgb, var(--text) 10%, transparent); }
  button.on { background: color-mix(in srgb, var(--accent) 24%, transparent); box-shadow: inset 0 0 0 1.5px var(--accent); font-weight: 700; }
  button.on .sheet { box-shadow: inset 0 0 0 1px var(--accent); }
  button[aria-disabled='true'] { opacity: 0.45; cursor: default; background: transparent; }
  /* 위·아래, 왼쪽·오른쪽을 두 줄로: 판이 종이의 위 여백만 덮고 글은 가리지 않는다. */
  .margins { display: grid; grid-auto-flow: column; grid-template-rows: 1fr 1fr; gap: 4px 12px; align-items: center; }
  label { display: flex; align-items: center; justify-content: space-between; gap: 6px; font-size: 12px; color: var(--text); white-space: nowrap; }
  input {
    width: 46px;
    height: 28px;
    padding: 0 6px;
    border: 0;
    border-radius: 9px;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 22%, transparent);
    color: var(--text);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  button:focus-visible, input:focus-visible, .tool:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .note { display: flex; flex-wrap: wrap; justify-content: center; gap: 2px 14px; margin: 0; padding: 0 4px; font-size: 12px; color: var(--text); }
  .cells + .note { padding-top: 7px; }
  @media (prefers-reduced-motion: reduce) { button { transition: none; } }
  :global([data-effects='plain']) button,
  :global([data-effects='calm']) button { transition: none; }
</style>

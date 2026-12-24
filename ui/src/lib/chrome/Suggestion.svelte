<script lang="ts">
  // 제안 카드: 바뀔 곳을 고치기 전·후로 보여 주고 반영·취소를 묻는다. 말로 고치기와 표기 검사가 쓴다.
  let {
    label,
    title,
    rows,
    note,
    accept = '반영',
    cancel = '취소',
    extra = [],
    onaccept,
    oncancel,
  }: {
    label: string;
    title: string;
    /** `long`: 길어도 카드가 창을 넘지 않게 그 줄만 따로 굴려 본다. */
    rows: { name: string; text: string; after?: boolean; long?: boolean }[];
    note?: string;
    /** Enter 단추의 이름. null이면 그 단추가 없다(알리기만 하는 카드). */
    accept?: string | null;
    /** Esc 단추의 이름. */
    cancel?: string;
    /** 두 단추 사이에 놓을 단추들. */
    extra?: { text: string; key?: string; count?: number; label?: string; onclick: () => void }[];
    onaccept?: () => void;
    oncancel?: () => void;
  } = $props();
</script>

<section class="card glass" aria-label={label}>
  <p class="label">{label}</p>
  <h2>{title}</h2>
  <dl class="diff">
    {#each rows as r (r.name)}
      <div class="row">
        <dt>{r.name}</dt>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <dd class:after={r.after} class:long={r.long} tabindex={r.long ? 0 : undefined}>{r.text}</dd>
      </div>
    {/each}
  </dl>
  {#if note}<p class="note">{note}</p>{/if}
  <div class="btns">
    {#if accept !== null}
      <button class="ok" onclick={() => onaccept?.()}><span>{accept}</span><span class="keycap">Enter</span></button>
    {/if}
    {#each extra as b (b.text)}
      <button class="no" aria-label={b.label} title={b.label} onclick={b.onclick}>
        <span>{b.text}</span>
        {#if b.key}<span class="keycap">{b.key}</span>{/if}
        {#if b.count !== undefined}<span class="count">{b.count}</span>{/if}
      </button>
    {/each}
    <button class="no" onclick={() => oncancel?.()}><span>{cancel}</span><span class="keycap">Esc</span></button>
  </div>
</section>

<style>
  .card {
    position: absolute;
    right: 39px;
    top: 215px;
    width: 306px;
    padding: 21px 21px 20px;
    border-radius: 24px;
    background: var(--glass-card);
    z-index: 3;
  }
  .label { margin: 0; font-size: 12px; color: var(--sub); }
  h2 { margin: 10px 0 13px; font-size: 21px; line-height: 1.25; font-weight: 700; letter-spacing: -0.3px; }
  .diff { margin: 0; padding: 12px 14px; border-radius: 13px; background: var(--inset); display: grid; gap: 8px; }
  .row { display: flex; align-items: baseline; gap: 14px; margin: 0; line-height: 20px; }
  dt { width: 52px; font-size: 12px; color: var(--sub); margin: 0; }
  dd { margin: 0; font-size: 16px; color: var(--sub); text-decoration: line-through; letter-spacing: -0.2px; }
  dd.after { color: var(--accent); font-weight: 700; text-decoration: none; }
  dd.long { max-height: clamp(60px, calc(100vh - 570px), 200px); overflow-y: auto; }
  dd.long:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .note { margin: 13px 0 12px; font-size: 13px; }
  .btns { display: flex; flex-wrap: wrap; gap: 10px; }
  .diff + .btns { margin-top: 13px; }
  button {
    all: unset;
    box-sizing: border-box;
    height: 41px;
    padding: 0 16px;
    border-radius: 14px;
    display: flex; align-items: center; gap: 9px;
    font-size: 15px; font-weight: 700;
    cursor: pointer;
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .ok .keycap { background: rgba(255, 255, 255, 0.55); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
  .count { padding: 0 7px; border-radius: 9px; background: var(--grad); color: var(--on-grad); font-size: 12px; line-height: 18px; }
  @media (max-width: 1239px) {
    .card { top: auto; bottom: 110px; right: 16px; width: 280px; }
  }
</style>

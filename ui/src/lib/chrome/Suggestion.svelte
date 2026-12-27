<script lang="ts">
  // 제안 카드: 바뀔 곳을 고치기 전·후로 보여 주고 반영·취소를 묻는다. 말로 고치기와 표기 검사가 쓴다.
  let {
    label,
    title,
    rows,
    note,
    hint,
    dim = false,
    keys = true,
    accept = '반영',
    cancel = '취소',
    extra = [],
    onaccept,
    oncancel,
  }: {
    label: string;
    title: string;
    /**
     * `long`: 길어도 카드가 창을 넘지 않게 그 줄만 따로 굴려 본다. `parts`: 글을 바뀐 글자와 그대로인 글자로 나눈 것. 있으면
     * 바뀐 글자에만 줄을 긋는다(고치기 전은 가운데 줄, 고친 뒤는 밑줄).
     */
    rows: { name: string; text: string; after?: boolean; long?: boolean; parts?: { text: string; changed: boolean }[] }[];
    note?: string;
    /** 단추 위 작은 글쇠 안내. */
    hint?: string;
    /** 이 고침은 빠졌다: 고치기 전·후를 흐리게 보인다. */
    dim?: boolean;
    /** 카드가 글쇠를 듣고 있다. 아니면 글쇠 표시를 감춘다(단추가 옮겨 가지 않게 자리는 둔다). */
    keys?: boolean;
    /** Enter 단추의 이름. null이면 그 단추가 없다(알리기만 하는 카드). */
    accept?: string | null;
    /** Esc 단추의 이름. */
    cancel?: string;
    /** 두 단추 사이에 놓을 단추들. */
    extra?: { text: string; key?: string; count?: number; label?: string; onclick: () => void }[];
    /** `pressed`: 마우스로 눌렀다. 단추에서 친 Enter와 Space면 false. */
    onaccept?: (pressed: boolean) => void;
    oncancel?: () => void;
  } = $props();
</script>

<!-- 카드의 글이나 빈 곳을 눌러도 초점이 카드에 남아 적힌 글쇠가 듣는다(Tab으로는 멈추지 않는다). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<section data-floats class="card glass" class:tall={rows.some((r) => r.parts)} aria-label={label} tabindex="-1">
  <p class="label">{label}</p>
  <h2>{title}</h2>
  <dl class="diff" class:dim>
    {#each rows as r (r.name)}
      <div class="row">
        <dt>{r.name}</dt>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <dd class:after={r.after} class:long={r.long} class:parts={!!r.parts} tabindex={r.long ? 0 : undefined}>
          {#if r.parts}{#each r.parts as p, k (k)}{#if !p.changed}{p.text}{:else if r.after}<ins>{p.text}</ins>{:else}<del>{p.text}</del>{/if}{/each}{:else}{r.text}{/if}
        </dd>
      </div>
    {/each}
  </dl>
  {#if note}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <p class="note" tabindex={note.length > 90 && rows.some((r) => r.parts) ? 0 : undefined}>{note}</p>
  {/if}
  {#if hint}<p class="hint" class:off={!keys}>{hint}</p>{/if}
  <div class="btns">
    {#if accept !== null}
      <button class="ok" onclick={(e) => onaccept?.(e.detail > 0)}><span>{accept}</span><span class="keycap" class:off={!keys}>Enter</span></button>
    {/if}
    {#each extra as b (b.text)}
      <button class="no" aria-label={b.label} title={b.label} onclick={b.onclick}>
        <span>{b.text}</span>
        {#if b.key}<span class="keycap" class:off={!keys}>{b.key}</span>{/if}
        {#if b.count !== undefined}<span class="count">{b.count}</span>{/if}
      </button>
    {/each}
    <button class="no" onclick={() => oncancel?.()}><span>{cancel}</span><span class="keycap" class:off={!keys}>Esc</span></button>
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
  .card:focus { outline: none; }
  .label { margin: 0; font-size: 12px; color: var(--sub); }
  h2 { margin: 10px 0 13px; font-size: 21px; line-height: 1.25; font-weight: 700; letter-spacing: -0.3px; }
  .diff { margin: 0; padding: 12px 14px; border-radius: 13px; background: var(--inset); display: grid; gap: 8px; }
  .row { display: flex; align-items: baseline; gap: 14px; margin: 0; line-height: 20px; }
  dt { flex: none; width: 52px; font-size: 12px; color: var(--sub); margin: 0; }
  /* 끊을 자리 없는 긴 글(주소)도 칸 안에서 줄을 바꾼다. */
  dd { min-width: 0; overflow-wrap: anywhere; margin: 0; font-size: 16px; color: var(--sub); text-decoration: line-through; letter-spacing: -0.2px; }
  dd.after { color: var(--accent); font-weight: 700; text-decoration: none; }
  dd.long { max-height: clamp(60px, calc(100vh - 570px), 200px); overflow-y: auto; }
  dd.long:focus-visible, .note:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  dd.parts, dd.parts.after { color: var(--text); font-weight: 400; text-decoration: none; }
  del, ins { unicode-bidi: isolate; padding: 1px 0; border-radius: 3px; background: var(--keycap); white-space: pre-wrap; }
  del { color: var(--sub); text-decoration: line-through; }
  ins { color: var(--accent); font-weight: 700; text-decoration: underline; text-underline-offset: 3px; }
  .dim { opacity: 0.5; }
  .note { margin: 13px 0 12px; font-size: 13px; }
  /* 글이 길 수 있는 카드(AI 제안): 낮은 창에서도 단추가 창 밖으로 나가지 않게 자리를 올리고, 긴 줄과 까닭은 그 안에서 굴려 본다. */
  .tall { top: clamp(16px, calc(100vh - 680px), 215px); }
  .tall dd.long { max-height: clamp(60px, calc(50vh - 280px), 200px); }
  .tall .note { max-height: 74px; overflow-y: auto; }
  .hint { margin: 0 0 12px; font-size: 12px; color: var(--sub); }
  .off { visibility: hidden; }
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
    .tall dd.long { max-height: clamp(60px, calc(50vh - 240px), 200px); }
  }
</style>

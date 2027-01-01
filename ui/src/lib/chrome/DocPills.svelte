<script module lang="ts">
  export interface PillDoc {
    id: string;
    name: string;
    /** 지금 문서 알약에 함께 보이는 저장 상태 말("방금 저장했습니다")이나, 다른 문서의 짧은 상태("녹음 중"). */
    status?: string;
    /** 녹음 중이거나 AI가 일하는 문서는 빛 점으로 보인다. */
    activity?: 'rec' | 'ai';
    /** 마우스를 올렸을 때 뜨는 카드의 둘째 줄. */
    detail?: string;
    /** 있으면 상태 글이 단추가 되어 눌렀을 때 저장 카드가 열린다(지금 문서만 쓴다). */
    save?: { title: string; detail: string | null; canRevert: boolean; canSaveAs: boolean; canCopy?: boolean; attention: boolean; saveLabel?: string };
  }
</script>

<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte';
  import SaveCard from './SaveCard.svelte';
  import CloseCard from './CloseCard.svelte';
  import PageThumb from './PageThumb.svelte';
  import { NEW_DOC_TEXT } from './newDocText';

  // 문서 알약 줄: 탭 구실을 한다. 상태는 갖지 않고, 고르기·닫기·새 문서 만들기('+')·파일 열기를 알린다.
  
  let {
    docs,
    currentId,
    onselect,
    onclose,
    onnew,
    onopen,
    openKeys,
    onrevert,
    onsaveas,
    oncopy,
    hint,
    previewId,
    thumb,
    alwaysNew = false,
    closeAsk = null,
    onclosesaveas,
    onclosediscard,
    onclosecancel,
    changes,
    oncard,
  }: {
    docs: PillDoc[];
    currentId: string | null;
    onselect?: (id: string) => void;
    onclose?: (id: string) => void;
    onnew?: () => void;
    /** 주면 "+" 옆에 "열기"를 보인다: 누르면 파일 고르는 창이 바로 뜬다. */
    onopen?: () => void;
    /** 열기 단추에 마우스를 올렸을 때 이름 뒤에 적을 글쇠. */
    openKeys?: string;
    onrevert?: (id: string) => void | Promise<void>;
    onsaveas?: (id: string) => void | Promise<void>;
    oncopy?: (id: string) => void | Promise<void>;
    hint?: string;
    /** 촬영·시험용: 이 문서의 미리 보기 카드를 늘 띄운다. */
    previewId?: string;
    /** 미리 보기 카드에 그릴 그 문서의 첫 쪽. 없거나 못 그리면 이름과 쪽 수만 보인다. */
    thumb?: (id: string) => Promise<SVGSVGElement | null>;
    /** 문서가 하나여도 "+"(새 문서)를 보인다. */
    alwaysNew?: boolean;
    /**
     * 닫기 확인 카드를 그 알약 아래에 연다(저장되지 않은 고침이 있는 탭을 닫으려 할 때).
     * 단추 글이 없으면 지금 글(`다른 곳에 저장`·`저장하지 않고 닫기`). 이름 없는 새 문서는 `이름 정하기`·`버리기`.
     */
    closeAsk?: { id: string; title: string; detail: string; canSaveAs: boolean; saveLabel?: string; discardLabel?: string | null; quiet?: boolean } | null;
    onclosesaveas?: (id: string) => void | Promise<void>;
    onclosediscard?: (id: string) => void;
    onclosecancel?: (id: string) => void;
    /** 저장 카드 안에 덧붙는 것(바뀐 곳). */
    changes?: Snippet<[string]>;
    /** 저장 카드가 열리고(문서 번호) 닫힐 때(null). */
    oncard?: (id: string | null) => void;
  } = $props();

  /** 알약의 이름 단추들(닫기 확인을 취소하면 초점을 돌려 놓는다). */
  const mainBtns = $state<Record<string, HTMLButtonElement | null>>({});

  function cancelClose(id: string) {
    onclosecancel?.(id);
    void tick().then(() => mainBtns[id]?.focus());
  }

  let hoverId = $state<string | null>(null);
  const shownId = $derived(previewId ?? hoverId);

  /** 저장 카드가 열린 문서. */
  let cardId = $state<string | null>(null);
  let statusBtn = $state<HTMLButtonElement | null>(null);

  // 지금 문서가 바뀌거나 닫히면 카드도 닫는다.
  $effect(() => {
    if (cardId !== null && (cardId !== currentId || !docs.some((d) => d.id === cardId && d.save))) cardId = null;
  });

  $effect(() => {
    const id = cardId;
    untrack(() => oncard?.(id));
  });

  // 닫기 확인 카드가 열리면 저장 카드는 거둔다(한 자리에 카드 하나).
  $effect(() => {
    if (closeAsk) cardId = null;
  });

  /** 그 문서(지금 문서)의 저장 카드를 연다(M3g: 저장 상태 때문에 돌아가기가 막혔을 때 App이 부른다). */
  export function openCard(id: string, back?: () => void, why = ''): void {
    cardId = id;
    cardWhy = why;
    goBack = back ?? null;
  }
  /** 카드를 연 까닭(돌아가지 못했다). 상태 단추로 열면 없다. */
  let cardWhy = $state('');
  /** 카드를 닫으면 갈 곳(막대에서 열었으면 종이). 없으면 상태 단추. */
  let goBack: (() => void) | null = null;

  function toggleCard(id: string) {
    goBack = null;
    cardWhy = '';
    cardId = cardId === id ? null : id;
  }

  function closeCard(pressed = false) {
    if (cardId === null) return;
    cardId = null;
    const back = goBack;
    goBack = null;
    if (!pressed) void tick().then(() => (back ? back() : statusBtn?.focus()));
  }
</script>

{#snippet cardExtra()}{#if cardId !== null}{@render changes?.(cardId)}{/if}{/snippet}

<div class="row">
  <div class="tabs" role="tablist" aria-label="열린 문서">
    {#each docs as d (d.id)}
      {@const current = d.id === currentId}
      <div class="slot" class:now={current}>
      <div
        class="pill glass"
        class:current
        class:attention={current && d.save?.attention}
        class:withstate={current && d.save && d.status}
        role="presentation"
        onmouseenter={() => (hoverId = d.id)}
        onmouseleave={() => (hoverId = null)}
        onfocusin={() => (hoverId = d.id)}
        onfocusout={() => (hoverId = null)}
      >
        <button
          class="main"
          bind:this={mainBtns[d.id]}
          role="tab"
          aria-selected={current}
          tabindex={current ? 0 : -1}
          onclick={() => onselect?.(d.id)}
        >
          {#if current || d.activity}<span class="dot" class:rec={d.activity === 'rec'} class:ai={d.activity === 'ai'}></span>{/if}
          <span class="name">{d.name}</span>
          {#if d.status && !(current && d.save)}<span class="status">{d.status}</span>{/if}
        </button>
        {#if current && d.save && d.status}
          <button
            class="state"
            class:attention={d.save.attention}
            bind:this={statusBtn}
            aria-expanded={cardId === d.id}
            aria-controls={cardId === d.id ? `save-card-${d.id}` : undefined}
            aria-haspopup="true"
            onclick={() => toggleCard(d.id)}
          >
            {#if d.save.attention}<span class="adot" aria-hidden="true"></span>{/if}{d.status}
          </button>
        {/if}
        <button class="close" aria-label="{d.name} 닫기" tabindex="-1" onclick={() => onclose?.(d.id)}>
          <svg viewBox="0 0 10 10" width="8" height="8" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
        </button>
      </div>
      {#if closeAsk && closeAsk.id === d.id}
        <CloseCard
          id="close-card-{d.id}"
          title={closeAsk.title}
          detail={closeAsk.detail}
          canSaveAs={closeAsk.canSaveAs && !!onclosesaveas}
          saveLabel={closeAsk.saveLabel}
          discardLabel={closeAsk.discardLabel}
          quiet={closeAsk.quiet}
          onsaveas={() => onclosesaveas?.(d.id)}
          ondiscard={() => onclosediscard?.(d.id)}
          oncancel={() => cancelClose(d.id)}
        />
      {:else if cardId === d.id && d.save}
        <SaveCard
          id="save-card-{d.id}"
          title={d.save.title}
          detail={d.save.detail}
          why={cardWhy}
          attention={d.save.attention}
          canRevert={d.save.canRevert && !!onrevert}
          canSaveAs={d.save.canSaveAs && !!onsaveas}
          saveLabel={d.save.saveLabel}
          canCopy={!!d.save.canCopy && !!oncopy}
          oncopy={() => oncopy?.(d.id)}
          anchor={statusBtn}
          extra={changes ? cardExtra : undefined}
          onrevert={() => onrevert?.(d.id)}
          onsaveas={() => onsaveas?.(d.id)}
          onclose={closeCard}
        />
      {:else if shownId === d.id && docs.length > 1}
        <div class="preview glass card" role="img" aria-label="{d.name} 첫 쪽 미리 보기">
          {#if thumb}<PageThumb load={() => thumb(d.id)} />{/if}
          <b>{d.name}</b>
          <span>{d.detail ?? ''}</span>
        </div>
      {/if}
      </div>
    {/each}
    {#if docs.length > 1 || alwaysNew}<button class="pill glass plus" aria-label={NEW_DOC_TEXT.pillAria} onclick={() => onnew?.()}>
      <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true"><path d="M6 1v10M1 6h10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" /></svg>
    </button>{/if}
    {#if onopen}<button class="pill glass plus openfile" aria-label={NEW_DOC_TEXT.openPillAria} title={openKeys ? `${NEW_DOC_TEXT.openPillAria} (${openKeys})` : NEW_DOC_TEXT.openPillAria} onclick={() => onopen?.()}>
      <svg viewBox="0 0 16 14" width="15" height="13" aria-hidden="true"><path d="M1.2 11.6V2.6a1.2 1.2 0 0 1 1.2-1.2h3l1.5 1.7h5a1.2 1.2 0 0 1 1.2 1.2v1M1.2 11.6l1.9-5.1a1.2 1.2 0 0 1 1.1-.8h9.4a.9.9 0 0 1 .8 1.2l-1.5 4.5a1.2 1.2 0 0 1-1.1.8H2a.8.8 0 0 1-.8-.6z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" /></svg>
      <span>{NEW_DOC_TEXT.openPill}</span>
    </button>{/if}
  </div>
  {#if hint && docs.length > 1}<span class="hint">&#8203;<span>{hint}</span></span>{/if}

</div>

<style>
  .row { position: relative; display: flex; align-items: center; gap: 15px; min-width: 0; max-width: 100%; }
  /* 탭과 +는 창 밖으로 나가지 않는다: 자리가 모자라면 안내 글, 다음에 지금 문서가 아닌 탭의 이름부터 줄이고,
     72px씩으로도 모자랄 때만 아랫줄로 넘긴다(가로로 굴리면 탭 아래에 뜨는 카드가 잘린다). */
  .tabs { display: flex; flex-wrap: wrap; align-items: center; gap: 9px; min-width: 0; }
  .slot { position: relative; flex: 1 1 72px; max-width: max-content; min-width: 0; }
  .slot.now { flex: none; }

  .pill { height: 34px; border-radius: 17px; display: flex; align-items: center; }
  .main {
    all: unset;
    box-sizing: border-box;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 15px;
    cursor: pointer;
    border-radius: 17px;
    white-space: nowrap;
    font-size: 13px;
    min-width: 0;
  }
  .main:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .dot {
    width: 9px; height: 9px; border-radius: 50%;
    background: var(--grad-diag);
    flex: none;
    box-shadow: 0 0 6px var(--grad-first);
  }
  .dot.rec { width: 8px; height: 8px; background: var(--grad-last); box-shadow: 0 0 6px var(--grad-last); }
  .pill:not(.current) .dot.rec { opacity: 0.75; }
  .dot.ai { background: var(--grad-first); box-shadow: 0 0 8px var(--grad-first); }
  .name { font-weight: 700; font-size: 13px; letter-spacing: -0.1px; max-width: 320px; overflow: hidden; text-overflow: ellipsis; }
  .status { color: var(--sub); font-size: 12px; margin-left: 2px; }

  /* 지금 문서의 저장 상태 단추: 이름 단추 오른쪽에 붙고, 닫기 단추 자리를 비워 둔다. */
  .withstate .main { padding-right: 4px; }
  .state {
    all: unset;
    box-sizing: border-box;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 36px 0 6px;
    border-radius: 0 17px 17px 0;
    color: var(--sub);
    font-size: 12px;
    white-space: nowrap;
    cursor: pointer;
  }
  .state:hover { color: var(--text); }
  .state:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .state.attention { color: var(--text); font-weight: 700; }
  .adot { width: 7px; height: 7px; border-radius: 50%; background: var(--warn); box-shadow: 0 0 6px var(--warn); flex: none; }
  .pill { --warn: #ffb02e; }
  :global([data-theme='holo']) .pill { --warn: #e08a00; }
  /* 빛 테두리 고리를 강조 색으로 바꾼다(고리는 ::before라 안쪽 그림자로는 가려진다). */
  .pill.attention::before { background: var(--warn); padding: 1.5px; }
  @media (prefers-reduced-motion: no-preference) {
    :global([data-effects='full']) .adot { animation: attn 2.4s ease-in-out infinite; }
  }
  @keyframes attn { 50% { opacity: 0.4; } }

  /* 지금 문서만 밝고, 나머지는 흐리게 이름만 */
  .pill:not(.current):not(.plus) { background: color-mix(in srgb, var(--glass-pill) 92%, transparent); }
  .pill:not(.current):not(.plus) .name { font-weight: 700; color: var(--sub); }
  .pill:not(.current):not(.plus) .dot { opacity: 0.8; }
  .pill:not(.current):not(.plus)::before { opacity: 0.55; }
  .pill:not(.current):not(.plus):hover .name { color: var(--text); }

  .close {
    all: unset;
    box-sizing: border-box;
    position: absolute;
    right: 5px; top: 5px;
    width: 24px; height: 24px; border-radius: 12px;
    display: grid; place-items: center;
    background: var(--glass-solid);
    color: var(--sub);
    opacity: 0;
    cursor: pointer;
  }
  .pill:hover .close, .pill:focus-within .close { opacity: 1; }
  .close:hover { color: var(--text); }
  .close:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; opacity: 1; }

  .plus {
    all: unset;
    box-sizing: border-box;
    width: 40px; height: 34px; border-radius: 17px;
    display: grid; place-items: center;
    cursor: pointer;
    position: relative;
    background: var(--glass-pill);
    box-shadow: var(--glass-shadow);
    color: var(--text);
  }
  .openfile { width: auto; flex: none; grid-auto-flow: column; gap: 7px; padding: 0 15px 0 13px; font-size: 13px; font-weight: 700; white-space: nowrap; }
  .plus:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  /* 자리가 모자라면 글 덩어리가 통째로 아랫줄로 넘어가 보이지 않는다: 한두 글자만 남은 안내는 알아볼 수 없다. */
  .hint { font-size: 12px; line-height: 18px; height: 18px; color: var(--sub); flex: 0 1000 auto; min-width: 0; overflow: hidden; }
  .hint span { display: inline-block; white-space: nowrap; }

  .preview {
    position: absolute;
    top: 46px;
    left: 0;
    width: 220px;
    border-radius: 18px;
    padding: 11px 12px;
    z-index: 5;
    pointer-events: none;
    /* 종이 위에 떠도 뒤의 글이 비치지 않게. */
    background: var(--glass-bar);
  }
  /* 탭에서 줄인 이름은 여기서 두 줄까지 보인다. */
  .preview b { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; font-size: 13px; margin-top: 8px; }
  .preview span { display: block; font-size: 12px; color: var(--sub); margin-top: 6px; }
</style>

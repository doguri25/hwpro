<script lang="ts">
  // `/설정`의 "녹음 낱말" 구역(R3b). `/낱말`도 설정 섬을 열어 이 칸에 초점을 둔다.
  // 칸 하나에 한 줄에 하나씩 적는다. 저장 단추는 없다: 적기를 잠깐 쉬거나 칸을 떠나거나 섬을 닫으면 저장한다.
  import { onDestroy, onMount, untrack } from 'svelte';
  import type { AppBackend } from '../backend';
  import { WordList, wordList } from './wordList.svelte';
  import { WORDS_TEXT } from './wordsText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { backend, waitMs = 500 }: { backend?: AppBackend; waitMs?: number } = $props();

  // svelte-ignore state_referenced_locally
  const list = backend ? new WordList(backend) : wordList;
  let field = $state<HTMLTextAreaElement>();
  let text = $state('');
  let ready = $state(false);
  let note = $state('');
  /** 적었는데 아직 저장하지 않았다. */
  let dirty = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    void list.load().then((ok) => {
      ready = ok;
      if (!ok) note = WORDS_TEXT.loadFailed;
    });
  });
  onDestroy(() => void save());

  /** 저장된 모습(빈 줄과 겹친 낱말을 뺀 것)으로 칸을 맞춘다. 적고 있는 칸은 건드리지 않는다. */
  function tidy() {
    if (list.words && !dirty && document.activeElement !== field) text = list.words.join('\n');
  }
  // 읽었을 때와, 녹음 패널의 "낱말 목록에 넣기"가 더했을 때.
  $effect(() => {
    if (list.words) untrack(tidy);
  });

  async function save(): Promise<void> {
    clearTimeout(timer);
    if (!dirty) return;
    dirty = false;
    const saved = await list.save(text.split('\n'));
    note = saved === 'ok' ? '' : saved === 'limit' ? WORDS_TEXT.limit : WORDS_TEXT.failed;
    if (saved !== 'ok') dirty = true;
  }

  function typed(composing: boolean) {
    dirty = true;
    clearTimeout(timer);
    // 한글을 조합하는 중에는 기다린다. 조합이 끝나면 다시 불린다.
    if (!composing) timer = setTimeout(() => void save(), waitMs);
  }
</script>

<div class="words" data-testid="words-section">
  <p class="line" id="words-hint">{WORDS_TEXT.hint}</p>
  <textarea
    bind:this={field}
    bind:value={text}
    rows="5"
    disabled={!ready}
    spellcheck="false"
    aria-label={WORDS_TEXT.label}
    aria-describedby="words-hint"
    placeholder={WORDS_TEXT.example}
    oninput={(e) => typed(e instanceof InputEvent && e.isComposing)}
    oncompositionend={() => typed(false)}
    onblur={() => void save().then(tidy)}
  ></textarea>
  {#if note}<p class="line warn" role="alert" data-testid="words-note">{note}</p>{/if}
  <p class="line sub">{WORDS_TEXT.more}</p>
</div>

<style>
  .words { display: flex; flex-direction: column; gap: 8px; }
  .line { margin: 0; font-size: 13px; line-height: 1.5; word-break: keep-all; }
  .sub { color: var(--sub); font-size: 12.5px; }
  .warn { font-weight: 700; color: var(--accent); }
  textarea {
    box-sizing: border-box; width: 100%; min-height: 104px; resize: vertical; padding: 9px 12px;
    border: 0; border-radius: 13px; background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap);
    color: var(--text); font: inherit; font-size: 14px; line-height: 1.55;
  }
  textarea::placeholder { color: var(--sub); opacity: 0.75; }
  textarea:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>

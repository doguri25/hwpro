<script lang="ts">
  // 받아 적은 글에서 낱말을 고친 뒤의 알림(R3b): 몇 곳을 바꿨는지, 되돌리기(함께 바꾼 곳만), 낱말 목록에 넣기.
  // 잠시 뒤 사라진다. 마우스나 초점이 위에 있는 동안은 그대로 있다. 낱말은 사람이 누를 때만 목록에 넣는다.
  import { onMount } from 'svelte';
  import { wordList, type WordList } from '../settings/wordList.svelte';
  import { WORDS_TEXT } from '../settings/wordsText';
  import type { WordFix } from './recSession.svelte';
  import { REC_TEXT, fixText } from './recText';

  let {
    fix,
    onundo,
    ongone,
    dense = false,
    words = wordList,
    stayMs = 20_000,
  }: { fix: WordFix; onundo: () => void; ongone: () => void; /** 줄어든 패널: 글과 단추를 이어 적는다. */ dense?: boolean; words?: WordList; stayMs?: number } = $props();

  let over = $state(false);
  let inside = $state(false);
  let adding = $state(false);
  let said = $state('');
  // 이미 목록에 있는 낱말이면 단추를 보이지 않는다. 목록을 읽기 전에는 모르므로 기다린다.
  let known = $state(true);

  onMount(() => {
    // 목록이 늦게 읽히면 그사이 알림이 사라져 `fix`가 없을 수 있다.
    const { to } = fix;
    void words.load().then(() => (known = !!words.words?.includes(to)));
  });

  $effect(() => {
    if (over || inside) return;
    const t = setTimeout(ongone, stayMs);
    return () => clearTimeout(t);
  });

  async function add() {
    if (adding) return;
    adding = true;
    const r = await words.add(fix.to);
    adding = false;
    said = r === 'ok' ? WORDS_TEXT.added : r === 'limit' ? WORDS_TEXT.addLimit : WORDS_TEXT.addFailed;
    known = r === 'ok';
  }
</script>

<div
  class="fix"
  class:dense
  role="group"
  aria-label={fixText(fix)}
  data-testid="rec-fix"
  onpointerenter={() => (over = true)}
  onpointerleave={() => (over = false)}
  onfocusin={() => (inside = true)}
  onfocusout={(e) => (inside = e.currentTarget.contains(e.relatedTarget as Node | null))}
>
  <p role="status">{said || fixText(fix)}</p>
  {#if fix.undo.length > 0 || !known}
    <div class="acts">
      {#if fix.undo.length > 0}<button onclick={onundo}>{REC_TEXT.undo}</button>{/if}
      {#if !known}<button aria-disabled={adding} onclick={() => void add()}>{WORDS_TEXT.add}</button>{/if}
    </div>
  {/if}
</div>

<style>
  .fix { flex: none; padding: 9px 11px; border-radius: 14px; background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
  p { margin: 0; font-size: 13px; line-height: 1.45; font-weight: 700; }
  .acts { display: flex; flex-wrap: wrap; gap: 4px 14px; margin-top: 5px; }
  button { all: unset; box-sizing: border-box; min-height: 26px; display: flex; align-items: center; font-size: 13px; font-weight: 700; color: var(--accent); cursor: pointer; border-radius: 6px; }
  button:hover { text-decoration: underline; text-underline-offset: 3px; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .dense { padding: 6px 10px; }
  .dense p, .dense .acts { display: inline; }
  .dense p, .dense button { margin-right: 7px; }
  .dense button { display: inline; font-size: 12.5px; white-space: nowrap; }
  .dense p { font-size: 12.5px; }
</style>

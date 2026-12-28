<script lang="ts">
  // `/설정`의 "메모" 구역: 새 메모에 적을 이름 한 칸. 치는 대로 남는다.
  import { readMemoAuthorRaw, writeMemoAuthor } from '../memo/memoAuthor';
  import { MEMO_TEXT } from '../memo/memoText';

  let name = $state(readMemoAuthorRaw());
</script>

<div class="memo" data-testid="memo-section">
  <label>
    <span>{MEMO_TEXT.author}</span>
    <!-- 64는 핵심부가 받는 이름의 상한이다. -->
    <input type="text" maxlength="64" autocomplete="off" spellcheck="false" bind:value={name} oninput={(e) => writeMemoAuthor(e.currentTarget.value)} />
  </label>
  <p>{MEMO_TEXT.authorHelp}</p>
</div>

<style>
  .memo { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  label { display: flex; align-items: center; gap: 10px; }
  span { flex: none; }
  input { flex: 1; min-width: 0; height: 30px; padding: 0 9px; border: 0; border-radius: 10px; background: var(--keycap); }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  p { margin: 0; font-size: 12px; line-height: 1.5; color: var(--sub); }
</style>

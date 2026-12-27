<script lang="ts">
  // 떠 있는 섬: 바뀐 곳 수를 보여 주는 작은 유리판. 누르면 설정 같은 곳으로 열릴 수 있게 알림만 낸다.
  let { changes = 0, onopen }: { changes?: number; onopen?: () => void } = $props();
</script>

<button data-floats class="island glass" aria-label="바뀐 곳 {changes}곳, 설정 열기" onclick={() => onopen?.()}>
  <span class="t">바뀐 곳</span>
  <span class="badge">{changes}</span>
</button>

<style>
  .island {
    all: unset;
    box-sizing: border-box;
    position: relative;
    height: 34px;
    min-width: 105px;
    padding: 0 12px 0 15px;
    border-radius: 17px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    cursor: pointer;
    background: var(--glass-pill);
    box-shadow: var(--glass-shadow);
    font-size: 13px;
    font-weight: 700;
  }
  .island:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .t { font-size: 13px; }
  .badge {
    min-width: 25px; height: 19px; padding: 0 6px;
    border-radius: 10px;
    background: var(--grad);
    color: var(--on-grad);
    display: grid; place-items: center;
    font-size: 12px; font-weight: 700;
  }
</style>

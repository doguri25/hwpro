// 목소리 파형이 화면을 옮겨 다녀도 되는가. 움직임 줄이기나 "없음"(`data-effects='plain'`)에서는 자리는 그대로 두고 높이만 바꾼다.

/** 지금 멈춘 모양이어야 하는지 알리고, 바뀔 때마다 다시 알린다(테마가 바뀔 때도 부른다: 빛을 다시 읽을 때). 돌려준 함수가 그친다. */
export function watchLook(tell: (still: boolean) => void): () => void {
  const root = document.documentElement;
  const mq = window.matchMedia?.('(prefers-reduced-motion: reduce)');
  const say = () => tell(root.dataset.effects === 'plain' || !!mq?.matches);
  const seen = new MutationObserver(say);
  seen.observe(root, { attributes: true, attributeFilter: ['data-effects', 'data-theme'] });
  mq?.addEventListener?.('change', say);
  say();
  return () => {
    seen.disconnect();
    mq?.removeEventListener?.('change', say);
  };
}

/** `i`번째 막대의 높이(0~1). 흐르는 모양은 `i`번째로 오래된 크기, 멈춘 모양은 정해진 들쭉날쭉함에 지금 크기를 곱한다. */
export function barHeight(levels: readonly number[], i: number, still: boolean): number {
  return still ? (levels[0] ?? 0) * (0.45 + 0.55 * Math.abs(Math.sin(i * 1.9 + 0.7))) : (levels[i] ?? 0);
}

/** 둘레를 따라가는 자리 `at`(0은 방금, 1은 `levels`의 끝)의 크기. 사이는 이어 준다. */
export function levelAt(levels: readonly number[], at: number): number {
  const x = Math.min(levels.length - 1, Math.max(0, at * (levels.length - 1)));
  const i = Math.floor(x);
  const a = levels[i] ?? 0;
  return a + ((levels[i + 1] ?? a) - a) * (x - i);
}

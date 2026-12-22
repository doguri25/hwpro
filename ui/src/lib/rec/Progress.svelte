<script lang="ts">
  // 얇은 진행 막대(음성 모델 받기, 처음부터 받아 적기·바로잡기). `value`는 0~100.
  let { value, label }: { value: number; label: string } = $props();
  const v = $derived(Math.min(100, Math.max(0, Math.round(value))));
</script>

<div class="track" role="progressbar" aria-label={label} aria-valuemin="0" aria-valuemax="100" aria-valuenow={v}>
  <i style:transform="scaleX({v / 100})"></i>
</div>

<style>
  .track { height: 6px; border-radius: 3px; background: var(--keycap); overflow: hidden; }
  i { display: block; width: 100%; height: 100%; border-radius: 3px; background: var(--grad); transform-origin: 0 50%; transition: transform 0.4s ease-out; }
  @media (prefers-reduced-motion: reduce) { i { transition: none; } }
  :global([data-effects='plain']) i { transition: none; }
</style>

<script lang="ts">
  // 뜨면서 내용을 가진 aria-live 자리는 읽히지 않는 일이 많다: 빈 자리를 먼저 두고 잠시 뒤에 글을 싣는다.
  let { text }: { text: string } = $props();
  let said = $state('');
  $effect(() => {
    const next = text;
    const t = setTimeout(() => (said = next), 100);
    return () => clearTimeout(t);
  });
</script>

<p class="sr-only" aria-live="polite">{said}</p>

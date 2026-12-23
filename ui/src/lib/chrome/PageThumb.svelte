<script lang="ts">
  // 탭 미리 보기 카드의 첫 쪽 그림. 카드가 뜰 때(마운트) 한 번 그린다. 그리지 못하면 아무것도 보이지 않는다.
  import { onMount } from 'svelte';

  let { load }: { load: () => Promise<SVGSVGElement | null> } = $props();

  let host = $state<HTMLDivElement>();
  let failed = $state(false);

  onMount(() => {
    let gone = false;
    load().then(
      (node) => {
        if (gone) return;
        if (!node || !host) return void (failed = true);
        // 쪽 보기(PageSlot)처럼 맨 바깥 svg에는 우리가 정한 것만 남긴다. viewBox가 있어 칸에 맞게 줄어든다.
        node.setAttribute('width', '100%');
        node.setAttribute('height', '100%');
        node.removeAttribute('class');
        node.removeAttribute('transform');
        node.setAttribute('style', 'display:block');
        host.replaceChildren(node);
      },
      () => {
        if (!gone) failed = true;
      },
    );
    return () => (gone = true);
  });
</script>

{#if !failed}<div class="thumb" data-testid="page-thumb" bind:this={host}></div>{/if}

<style>
  /* 종이는 테마와 상관없이 희다. 높이를 두고 폭은 A4 비율: 가로 쪽은 위아래에 흰 여백이 남는다. */
  .thumb {
    width: 134px;
    height: 190px;
    margin: 0 auto;
    overflow: hidden;
    contain: paint;
    border-radius: 6px;
    background: #fff;
    box-shadow: 0 1px 7px rgba(40, 30, 90, 0.18);
  }
</style>

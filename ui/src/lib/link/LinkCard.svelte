<script lang="ts">
  // 링크를 열지 묻는 카드. 주소를 그대로 보이고, 웹 주소면 실제로 가는 곳(호스트)을 늘 따로 보인다. 긴 주소는 주소 칸만 굴려 본다.
  // Enter 열기, Esc 닫기.
  import { onMount } from 'svelte';
  import Announce from '../a11y/Announce.svelte';
  import Suggestion from '../chrome/Suggestion.svelte';
  import type { LinkAt } from '../protocol';
  import { LINK_TEXT } from './linkText';
  import { repeats } from '../heldKey';

  let { link, back = false, onopen, onclose }: {
    link: LinkAt;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onopen: () => void;
    onclose: () => void;
  } = $props();

  let box = $state<HTMLElement>();
  const gone = $derived(link.address.startsWith('#'));
  const title = $derived(link.url === null ? (gone ? LINK_TEXT.gone : LINK_TEXT.closed) : link.url.startsWith('mailto:') ? LINK_TEXT.mail : LINK_TEXT.web);
  const rows = $derived([
    ...(link.host === null ? [] : [{ name: LINK_TEXT.host, text: link.host, after: true }]),
    { name: LINK_TEXT.address, text: link.address, long: true },
  ]);
  onMount(() => {
    if (!back) box?.querySelector<HTMLElement>('button')?.focus({ preventScroll: true });
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
    if (e.key === 'Escape') onclose();
    // 카드의 글을 눌러 초점이 단추에 없어도 적힌 Enter가 듣는다.
    else if (plain && e.key === 'Enter' && !repeats(e) && link.url !== null && !(e.target as Element).closest('button')) onopen();
    // 누르고 있던 Enter로 열지 않는다.
    else if (!(e.key === 'Enter' && repeats(e))) return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="link-card" bind:this={box} {onkeydown} data-testid="link-card">
  <Suggestion
    label={LINK_TEXT.label}
    {title}
    {rows}
    note={link.url !== null ? undefined : gone ? LINK_TEXT.goneWhy : link.odd ? LINK_TEXT.odd : LINK_TEXT.why}
    accept={link.url === null ? null : LINK_TEXT.open}
    cancel={LINK_TEXT.cancel}
    onaccept={onopen}
    oncancel={onclose}
  />
  <Announce text={`${title} ${link.host ?? link.address}`} />
</div>

<style>
  .link-card { display: contents; }
  .link-card :global(dd) { overflow-wrap: anywhere; user-select: text; font-size: 14px; }
  .link-card :global(dd:not(.after)) { color: inherit; text-decoration: none; }
</style>

<script lang="ts">
  // 글을 고르면 선택 끝 곁에 뜨는 글자 도구. 틀은 ContextTool, 내용은 charTools.
  // 띄우는 때: 편집 가능, 잠기지 않음, 끄는 중·치는 중이 아님, 닻이 보이는 영역 안, 선택이 0.3초 멈춤(끌기를 마치면 바로).
  // 입력 막대에 초점이 있는 동안(`suspended`)은 숨고 색 줄도 닫는다. 막대에서 나오면 위 규칙대로 다시 뜬다.
  // 초점을 가져가지 않는다(keepFocus). Alt+L(`focusFirst`)로 들어가고 Esc(`onexit`)로 나온다.
  import { flushSync } from 'svelte';
  import ContextTool from '../chrome/ContextTool.svelte';
  import type { Rect } from '../chrome/contextTool';
  import type { CharProps, DocCatalog, FormatState } from '../protocol';
  import { charItems, pickTool } from './charTools';

  /** 선택이 멈추고 도구가 뜨기까지의 기다림(ms). */
  const IDLE_MS = 300;
  const TOOL_LABEL = '글자 도구';

  // 속성 이름 `state`는 `$state` 룬과 겹쳐 저장소로 읽히므로 `fmt`로 받는다.
  let {
    state: fmt,
    catalog,
    anchor,
    view,
    dragging,
    typing,
    editable = true,
    suspended = false,
    marks = false,
    onformat,
    onfont,
    onexit,
  }: {
    state: FormatState | null;
    catalog: DocCatalog | null;
    /** 선택 끝 네모(스크롤 내용 px). 선택이 없으면 null. */
    anchor: Rect | null;
    view: Rect;
    dragging: boolean;
    typing: boolean;
    /** 보기 전용이면 false. */
    editable?: boolean;
    /** 입력 막대(명령 목록 포함)에 초점이 있다. */
    suspended?: boolean;
    /** 굵게·기울임·취소선만 보인다(마크다운). */
    marks?: boolean;
    onformat: (props: CharProps) => void;
    /** 글꼴 목록을 연다(입력 막대의 `/글꼴 `). 막대에 초점이 가므로 이 도구는 숨는다. */
    onfont?: () => void;
    onexit: () => void;
  } = $props();

  let tool = $state<ReturnType<typeof ContextTool>>();
  let open = $state<'main' | 'color'>('main');
  /** 선택이 멈춘 뒤 기다림이 지났다. */
  let idle = $state(false);
  let wasDragging = false;

  const inView = $derived(
    !!anchor &&
      anchor.top + anchor.height > view.top &&
      anchor.top < view.top + view.height &&
      anchor.left + anchor.width > view.left &&
      anchor.left < view.left + view.width,
  );
  const allowed = $derived(editable && !!fmt && !fmt.locked && !dragging && !typing && !suspended && inView);
  const anchorKey = $derived(anchor ? `${anchor.left},${anchor.top},${anchor.width},${anchor.height}` : '');
  const visible = $derived(allowed && idle && !!anchor);
  const built = $derived(fmt ? charItems(fmt, catalog, open, marks) : { items: [], sub: [] });

  // 닻이 움직이거나 막혔다 풀리면 다시 기다린다. 끌기를 마친 때는 바로 띄운다.
  $effect(() => {
    void anchorKey;
    if (dragging) wasDragging = true;
    if (!allowed) {
      idle = false;
      return;
    }
    if (wasDragging) {
      wasDragging = false;
      idle = true;
      return;
    }
    idle = false;
    const t = setTimeout(() => (idle = true), IDLE_MS);
    return () => clearTimeout(t);
  });

  // 숨으면 색 줄도 닫는다.
  $effect(() => {
    if (!visible) open = 'main';
  });

  // 숨을 때 초점이 이 도구 안에 있었으면 길을 잃지 않게 편집면으로 돌린다(DOM이 지워지기 전에 본다).
  let wasVisible = false;
  $effect.pre(() => {
    const now = visible;
    if (wasVisible && !now && focusInside()) onexit();
    wasVisible = now;
  });

  /** Esc(편집면에서): 색 줄이 열려 있으면 그것만 닫고 true. 아니면 아무것도 하지 않고 false. */
  export function closeColorRow(): boolean {
    if (!visible || open !== 'color') return false;
    open = 'main';
    flushSync();
    return true;
  }

  /** Alt+L: 기다림을 건너뛰고 띄운 뒤 첫 항목으로 초점. 띄울 수 없으면 아무것도 하지 않는다. */
  export function focusFirst(): void {
    if (!allowed || !anchor) return;
    idle = true;
    flushSync();
    tool?.focusFirst();
  }

  /** 초점이 이 도구 안에 있다(글쇠로 누른 것이다). 마우스로 누르면 초점은 편집면에 남는다. */
  const focusInside = () =>
    !!document.activeElement?.closest(`[role="toolbar"][aria-label="${TOOL_LABEL}"]`);

  function onpick(id: string) {
    if (!fmt) return;
    const had = focusInside();
    const r = pickTool(id, fmt);
    if (r === 'openColor') {
      open = 'color';
      flushSync();
      if (had) tool?.focusSub();
    } else if (r === 'closeColor') {
      closeColor(had);
    } else if (r === 'openFont') {
      onfont?.();
    } else {
      onformat(r);
      if (id.startsWith('swatch:')) closeColor(had);
    }
  }

  function closeColor(refocus: boolean) {
    open = 'main';
    flushSync();
    if (refocus) tool?.focusItem('color');
  }
</script>

{#if visible && anchor}
  <ContextTool
    bind:this={tool}
    {anchor}
    {view}
    label={TOOL_LABEL}
    items={built.items}
    sub={built.sub}
    keepFocus
    {onpick}
    {onexit}
  />
{/if}

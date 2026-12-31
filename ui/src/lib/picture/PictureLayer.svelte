<script lang="ts">
  // 그림 고르기의 덧그림 층 묶음: 테·손잡이(PictureOverlay), 그림 도구 띠(ContextTool), 고를 때 읽어 주는 글.
  // 문서 보기(DocView)가 편집면 위에 하나 둔다. 도구에서 나가면(Esc·지우기) `onexit`으로 편집면에 초점을 돌려준다.
  import { flushSync, type ComponentProps } from 'svelte';
  import ContextTool from '../chrome/ContextTool.svelte';
  import type { Rect } from '../chrome/contextTool';
  import type { EditorSession } from '../edit/editor.svelte';
  import { picBox, type PagePlace } from '../edit/geometry';
  import type { PicRef } from '../protocol';
  import PictureOverlay from './PictureOverlay.svelte';
  import { samePicRef, type PictureSession } from './pictureSession.svelte';
  import { captionBar } from '../caption/caption';
  import { BOX_MAKE_TEXT, HANDLE_IDS, LOCKED_ANNOUNCE, SELECTED_ANNOUNCE, SHAPE_TEXT, TOOL_LABEL, cropLabel, handleLabel } from './pictureText';
  import { pictureAction, pictureTools, type ToolRow } from './pictureTools';

  let {
    places,
    session,
    editor,
    view,
    edge,
    onexit,
    onlocked,
    onlost,
    onopenbar,
  }: {
    places: PagePlace[];
    session: PictureSession;
    editor: EditorSession;
    /** 보이는 영역(스크롤 내용 px). 도구 띠를 이 안에 둔다. */
    view: Rect;
    edge?: ComponentProps<typeof PictureOverlay>['edge'];
    /** 도구에서 나갈 때(Esc, 지우기 뒤). */
    onexit: () => void;
    /** 잠긴 그림이나 글상자를 새로 골랐을 때 한 번. */
    onlocked?: (why: string) => void;
    onlost?: ComponentProps<typeof PictureOverlay>['onlost'];
    /** 값을 적어야 하는 일(선의 굵기 따위): 입력 막대에 이 글을 채운다. */
    onopenbar?: (text: string) => void;
  } = $props();

  const named = (label: (h: (typeof HANDLE_IDS)[number]) => string) => Object.fromEntries(HANDLE_IDS.map((h) => [h, label(h)])) as Record<(typeof HANDLE_IDS)[number], string>;
  const labels = {
    handles: named(handleLabel),
    crops: named(cropLabel),
    locked: LOCKED_ANNOUNCE,
    boxLocked: BOX_MAKE_TEXT.locked,
  };

  let tool = $state<ReturnType<typeof ContextTool>>();
  let live = $state('');

  const item = $derived(session.selected);
  const anchor = $derived(item ? picBox(places, item) : null);
  const showTool = $derived(!!item && !item.locked && !session.drag && anchor !== null);
  /** 도구의 둘째 줄(글상자의 선·배경, 그림 돌리기). 다른 것을 고르면 첫 줄로. 자르는 동안은 자르기 줄이다. */
  let open = $state<ToolRow>('main');
  const tools = $derived(item ? pictureTools(item, session.cropping ? 'crop' : open, session.reach) : { items: [], sub: [] });

  // 새 그림을 골랐을 때 한 번 알린다(같은 그림의 목록이 다시 와도 다시 읽지 않는다).
  let announced: PicRef | null = null;
  $effect(() => {
    const it = session.selected;
    if (!it) {
      announced = null;
      return;
    }
    if (announced && samePicRef(announced, it.at)) return;
    announced = it.at;
    open = 'main';
    if (it.locked) {
      live = it.box ? BOX_MAKE_TEXT.locked : LOCKED_ANNOUNCE;
      onlocked?.(live);
    } else live = it.box ? BOX_MAKE_TEXT.selected : SELECTED_ANNOUNCE;
  });

  $effect(() => {
    if (session.cropping) live = SHAPE_TEXT.cropping;
  });

  /** Tab으로 도구에 들어온다. 도구가 떠 있지 않으면 false. */
  export function focusTool(): boolean {
    if (!showTool || !tool) return false;
    tool.focusFirst();
    return true;
  }

  const toolLabel = $derived(item?.box ? BOX_MAKE_TEXT.toolLabel : TOOL_LABEL);
  /** 초점이 이 도구 안에 있다(글쇠로 누른 것이다). 마우스로 누르면 초점은 편집면에 남는다. */
  const focusInside = () => !!document.activeElement?.closest(`[role="toolbar"][aria-label="${toolLabel}"]`);

  /** 도구에서 Esc: 자르는 중이면 자르기만 끝낸다. */
  function leave() {
    if (!session.cropping) return onexit();
    const had = focusInside();
    session.crop(false);
    flushSync();
    if (had) tool?.focusItem('crop');
  }

  function onpick(id: string) {
    const a = pictureAction(id);
    if ('placement' in a) void session.setPlacement(editor, a.placement);
    else if ('natural' in a) void session.natural(editor);
    else if ('look' in a) void session.setLook(editor, a.look);
    else if ('crop' in a) void session.setShape(editor, { crop: a.crop });
    else if ('turn' in a) void session.turn(editor, a.turn);
    else if ('write' in a) onopenbar?.(captionBar(session.selected?.caption));
    else if ('caption' in a) void session.setCaption(editor, a.caption);
    else if ('flip' in a) void session.flip(editor, a.flip);
    else if ('upright' in a) void session.setShape(editor, { angle: 0 });
    else if ('open' in a) {
      const was = session.cropping ? 'crop' : open;
      const cut = a.open === 'crop' && !session.cropping;
      const had = focusInside();
      session.crop(cut);
      open = cut || a.open === 'crop' || open === a.open ? 'main' : a.open;
      flushSync();
      if (!had) return;
      // 글쇠로 눌렀으면 초점도 연 줄로, 닫았으면 그 줄을 열던 단추로 간다.
      if (cut || open !== 'main') tool?.focusSub();
      else if (was !== 'main') tool?.focusItem(was);
    }
    else if ('bar' in a) onopenbar?.(a.bar);
    else {
      void session.remove(editor);
      onexit();
    }
  }
</script>

<PictureOverlay {places} {session} {editor} {edge} {labels} {onlost} />
{#if showTool && anchor}
  <ContextTool bind:this={tool} {anchor} {view} label={toolLabel} items={tools.items} sub={tools.sub} {onpick} onexit={leave} />
{/if}
<p class="sr-only" aria-live="polite" data-testid="picture-live">{live}</p>

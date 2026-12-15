<script module lang="ts">
  export interface Glyph {
    text: string;
    size: number;
    left?: number;
    top?: number;
    right?: number;
    bottom?: number;
    /** 글자를 위에서 아래로 한 글자씩 쌓는다. */
    vertical?: boolean;
    lineHeight?: number;
  }
</script>

<script lang="ts">
  // 빛 무대: 종이 뒤에 깔리는 빛 덩어리, 빛줄기, 빛 띠, 큰 글자. 좌표는 1440x900 판 한 장에 그려 화면을 덮게 키운다.
    let { glyphs = [] }: { glyphs?: Glyph[] } = $props();

  let vw = $state(1440);
  let vh = $state(900);
  const cover = $derived(Math.max(vw / 1440, vh / 900));
  const RAY_ANGLE = -26.565; // 기울기 -0.5 (시안의 빛줄기)
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} />

<div class="stage" aria-hidden="true">
  <div class="canvas" style:transform="translate(-50%, -50%) scale({cover})">
    <div class="lights"></div>
    <div class="curtains"></div>
    <div class="gather"></div>
    {#each [0, 1] as i (i)}
      <div
        class="ribbon"
        style="--w: var(--ribbon-{i}-w); --h: var(--ribbon-{i}-h); --cx: var(--ribbon-{i}-cx); --cy: var(--ribbon-{i}-cy); --bg: var(--ribbon-{i}-bg); --op: var(--ribbon-{i}-op); --soft: var(--ribbon-{i}-soft); --a: {RAY_ANGLE}deg;"
      ></div>
    {/each}
    {#each glyphs as g, gi (gi)}
      <div
        class="glyph"
        class:vertical={g.vertical}
        style:left={g.left !== undefined ? `${g.left}px` : undefined}
        style:right={g.right !== undefined ? `${g.right}px` : undefined}
        style:top={g.top !== undefined ? `${g.top}px` : undefined}
        style:bottom={g.bottom !== undefined ? `${g.bottom}px` : undefined}
        style:font-size="{g.size}px"
        style:line-height={g.lineHeight ? `${g.lineHeight}px` : '1'}
      >{#if g.vertical}{#each [...g.text] as ch, ci (ci)}<span>{ch}</span>{/each}{:else}{g.text}{/if}</div>
    {/each}
    <div class="ray" style="left: 240px; top: 625px; --h: 70px; --o: var(--ray-op-0);"></div>
    <div class="ray" style="left: 1200px; top: 655px; --h: 54px; --o: var(--ray-op-1);"></div>
    <div class="line" style="left: 240px; top: 625px;"></div>
    <div class="line" style="left: 1200px; top: 655px;"></div>
  </div>
</div>

<style>
  .stage { position: fixed; inset: 0; overflow: hidden; background: var(--bg); z-index: 0; }
  .canvas { position: absolute; left: 50%; top: 50%; width: 1440px; height: 900px; transform-origin: 50% 50%; }
  .canvas > * { position: absolute; }

  .lights { inset: 0; background-image: var(--lights); }
  .curtains { inset: 0; background-image: var(--curtains); }
  /* 입력 막대 아래에 고이는 빛 웅덩이(왼쪽은 첫 색, 오른쪽은 둘째 색) */
  .gather {
    inset: 0;
    background-image:
      radial-gradient(ellipse 380px 190px at 450px 790px, color-mix(in srgb, var(--gather-b) calc(var(--gather-op) * 100%), transparent), transparent),
      radial-gradient(ellipse 330px 170px at 1090px 780px, color-mix(in srgb, var(--gather-a) calc(var(--gather-op) * 100%), transparent), transparent);
  }

  /* 가로 빛 띠: 무지개색 띠를 기울이고, 위아래 가장자리만 마스크로 부드럽게 한다(흐림 필터 없음). */
  .ribbon {
    width: var(--w); height: var(--h);
    left: calc(var(--cx) - var(--w) / 2); top: calc(var(--cy) - var(--h) / 2);
    background: var(--bg); opacity: var(--op);
    transform: rotate(var(--a));
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 var(--soft), #000 calc(100% - var(--soft)), transparent);
    mask-image: linear-gradient(to bottom, transparent, #000 var(--soft), #000 calc(100% - var(--soft)), transparent);
  }
  
  .glyph {
    color: var(--big-color);
    font-weight: var(--big-weight);
    white-space: nowrap;
    user-select: none;
  }
  .glyph.vertical { display: flex; flex-direction: column; }

  .ray, .line {
    width: 2400px;
    transform: translate(-50%, -50%) rotate(-26.565deg);
  }
  .ray {
    height: var(--h);
    opacity: var(--o);
    background: linear-gradient(to bottom, transparent, rgba(255, 255, 255, 0.45), transparent);
  }
  .line {
    height: 3px;
    opacity: var(--line-op);
    background: linear-gradient(90deg, transparent 0, #fff 18%, #fff 82%, transparent 100%);
    box-shadow: 0 0 7px 1px rgba(255, 255, 255, 0.55);
  }

  :global([data-effects='plain']) .canvas { display: none; }
  :global([data-effects='plain']) .stage { background: var(--bg); }
</style>

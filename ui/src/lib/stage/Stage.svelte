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
  // 빛은 WebGL2 캔버스 한 장(lightGL.ts)이 그리고, 만들지 못하거나 컨텍스트를 잃거나 첫 장이 비어 있으면 같은 토큰의 멈춘
  // CSS 그림으로 물러선다. 그림은 늘 캔버스 아래에 놓인다: 불투명한 캔버스가 덮으므로 보통은 캔버스가 켜지면 뺀다.
  // 신호(저장·AI 처리·녹음)는 부르는 쪽이 지금 상태만 넘기고, 언제 빛을 낼지는 여기서 정한다. 상태를 말하는 한 줄 글은 화면 쪽에 따로 있다.
  import { onMount, untrack } from 'svelte';
  import type { Power } from '../protocol';
  import { isEffects, isThemeKey, type EffectsLevel } from '../theme/theme';
  import type { LightLevel } from './effects';
  import { createLightGL } from './lightGL';
  import { fixedLight, LightLoop } from './lightLoop';
  import { justSaved, type SaveSeen } from './lightState';
  import { nextLevel } from './power';

  let {
    glyphs = [],
    docId = null,
    saved = true,
    busy = false,
    recording = false,
    askVoice,
    askPower,
  }: {
    glyphs?: Glyph[];
    /** 지금 문서와, 저장할 고침이 남지 않았는가(여는 중도 참). 거짓에서 참이 되는 순간 문서 알약에서 빛이 퍼진다. */
    docId?: string | null;
    saved?: boolean;
    /** AI가 답을 찾는 중: 빛이 입력 막대로 모인다. */
    busy?: boolean;
    /** 녹음 중: 목소리 크기(`askVoice`, 0~1)에 맞춰 빛이 일렁인다. */
    recording?: boolean;
    askVoice?: () => Promise<number>;
    /** 배터리로 쓰는가. 배터리면 "전체"를 "잔잔"으로 낮춘다. */
    askPower?: () => Promise<Power>;
  } = $props();

  /** 전원 상태를 묻는 간격(ms). 창이 다시 보일 때도 묻는다. */
  const POWER_EVERY_MS = 60_000;
  let power = $state<Power>('unknown');
  function askNow() {
    if (!document.hidden) askPower?.().then((p) => (power = p), () => (power = 'unknown'));
  }

  let vw = $state(1440);
  let vh = $state(900);
  const cover = $derived(Math.max(vw / 1440, vh / 900));
  const board = $derived(`translate(-50%, -50%) scale(${cover})`);
  const RAY_ANGLE = -26.565; // 기울기 -0.5 (시안의 빛줄기)
  // 애플 실리콘 가상 기계의 맥 26은 WebGL을 바르게 그리고도(읽으면 빛이 있다) 화면에 합치지 않아 배경이 비었다.
  // 화면 안에서는 이를 알 길이 없으므로, 맥에서는 캔버스가 켜져도 CSS 그림을 밑에 깔아 둔다(움직이지 않아 한 번만 칠한다).
  const keepUnder = /Mac/.test(navigator.platform);

  const root = document.documentElement;
  const effectsNow = (): EffectsLevel => (isEffects(root.dataset.effects) ? root.dataset.effects : 'full');
  let effects = $state(effectsNow());
  let canvas = $state<HTMLCanvasElement>();
  let loop = $state.raw<LightLoop | null>(null);
  let level = $state<LightLevel>('full');

  /** 화면 요소의 가운데를 판 좌표로. 없으면 시안의 자리. */
  function spot(selector: string, fallback: [number, number]): [number, number] {
    const r = document.querySelector(selector)?.getBoundingClientRect();
    if (!r || r.width === 0) return fallback;
    return [(r.left + r.width / 2 - innerWidth / 2) / cover + 720, (r.top + r.height / 2 - innerHeight / 2) / cover + 450];
  }
  const aim = (l: LightLoop) => l.focus(...spot('.bar[data-mode]', [720, 834]));

  function start(el: HTMLCanvasElement) {
    const gl = createLightGL(el);
    if (!gl) return;
    level = nextLevel('full', effects, power, 'user');
    const l = new LightLoop({
      gl,
      theme: isThemeKey(root.dataset.theme) ? root.dataset.theme : 'aurora',
      level,
      fixed: fixedLight(location.search),
      now: () => performance.now(),
      raf: (cb) => requestAnimationFrame(cb),
      caf: (id) => cancelAnimationFrame(id),
      askVoice: () => askVoice?.() ?? Promise.resolve(0),
      onlower(to) {
        level = to;
        // 느린 컴퓨터다: 빛만이 아니라 화면의 다른 움직임도 함께 쉬게 한다.
        if (to === 'calm') root.dataset.effects = 'calm';
      },
      onblank: stop,
    });
    l.setHidden(document.hidden);
    loop = l;
  }
  function stop() {
    loop?.dispose();
    loop = null;
  }

  // 정지(plain)면 캔버스가 없다. 캔버스가 생기면 켜고, 사라지면 끈다.
  $effect(() => {
    const el = canvas;
    if (!el) return;
    const onlost = (e: Event) => {
      e.preventDefault(); // 막아 두어야 되살아남을 알려 준다
      stop();
    };
    const onback = () => start(el);
    el.addEventListener('webglcontextlost', onlost);
    el.addEventListener('webglcontextrestored', onback);
    untrack(() => start(el));
    return () => {
      el.removeEventListener('webglcontextlost', onlost);
      el.removeEventListener('webglcontextrestored', onback);
      stop();
    };
  });
  $effect(() => {
    if (!loop) return;
    aim(loop);
    loop.resize(vw, vh, devicePixelRatio);
  });
  // 고른 단계나 전원이 바뀌면 따라간다. 이미 스스로 더 낮춘 것(멈춘 장)을 되올리지 않는 규칙은 `nextLevel`에 있다.
  function follow(to: EffectsLevel, from: Power, by: 'user' | 'power') {
    if (!loop || to === 'plain') return;
    loop.setLevel(nextLevel(loop.level, to, from, by));
    level = loop.level;
  }
  $effect(() => {
    const to = effects;
    untrack(() => follow(to, power, 'user'));
  });
  $effect(() => {
    const from = power;
    untrack(() => follow(effects, from, 'power'));
  });
  $effect(() => {
    const l = loop;
    const on = busy;
    if (l) untrack(() => (aim(l), l.busy(on)));
  });
  $effect(() => {
    const l = loop;
    const on = recording;
    if (l) untrack(() => (aim(l), l.recording(on)));
  });
  let seen: SaveSeen | null = null;
  $effect(() => {
    const is = { docId, saved };
    if (justSaved(seen, is)) loop?.saved(...spot('.pill.current', [210, 46]));
    seen = is;
  });

  onMount(() => {
    // 테마·효과 단계는 <html>의 속성으로 온다(theme.ts).
    const watch = new MutationObserver((records) => {
      const to = effectsNow();
      // 이미 골라진 단계를 다시 고르면 값이 같아 효과가 돌지 않는다. 멈춘 장을 되살리려면 여기서 따라간다.
      if (to === effects && records.some((r) => r.attributeName === 'data-effects')) follow(to, power, 'user');
      effects = to;
      if (isThemeKey(root.dataset.theme)) loop?.setTheme(root.dataset.theme);
    });
    watch.observe(root, { attributes: true, attributeFilter: ['data-theme', 'data-effects'] });
    const still = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const onstill = () => loop?.setReduced(still.matches);
    still?.addEventListener('change', onstill);
    askNow();
    const asking = setInterval(askNow, POWER_EVERY_MS);
    return () => {
      clearInterval(asking);
      watch.disconnect();
      still?.removeEventListener('change', onstill);
    };
  });
  $effect(() => {
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) loop?.setReduced(true);
  });
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} onkeydowncapture={() => loop?.typed()} />
<svelte:document onvisibilitychange={() => { loop?.setHidden(document.hidden); askNow(); }} />

<div class="stage" aria-hidden="true" data-light={effects === 'plain' ? 'off' : loop ? level : 'css'}>
  {#if !loop || keepUnder}
    <div class="canvas" style:transform={board}>
      <div class="lights"></div>
      <div class="curtains"></div>
      <div class="gather"></div>
      {#each [0, 1] as i (i)}
        <div
          class="ribbon"
          style="--w: var(--ribbon-{i}-w); --h: var(--ribbon-{i}-h); --cx: var(--ribbon-{i}-cx); --cy: var(--ribbon-{i}-cy); --bg: var(--ribbon-{i}-bg); --op: var(--ribbon-{i}-op); --soft: var(--ribbon-{i}-soft); --a: {RAY_ANGLE}deg;"
        ></div>
      {/each}
      <div class="ray" style="left: 240px; top: 625px; --h: 70px; --o: var(--ray-op-0);"></div>
      <div class="ray" style="left: 1200px; top: 655px; --h: 54px; --o: var(--ray-op-1);"></div>
      <div class="line" style="left: 240px; top: 625px;"></div>
      <div class="line" style="left: 1200px; top: 655px;"></div>
    </div>
  {/if}
  {#if effects !== 'plain'}
    <canvas class="gl" class:on={loop} bind:this={canvas}></canvas>
  {/if}
  <div class="canvas" style:transform={board}>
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
  </div>
</div>

<style>
  .stage { position: fixed; inset: 0; overflow: hidden; background: var(--bg); z-index: 0; }
  .gl { position: absolute; inset: 0; width: 100%; height: 100%; visibility: hidden; }
  .gl.on { visibility: visible; }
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

  /* 양 끝이 화면 밖에서 스러지게 길게 두고 끝을 마스크로 지운다(판 안에서 잘린 끝이 보이지 않게). */
  .ray, .line {
    width: 3000px;
    transform: translate(-50%, -50%) rotate(-26.565deg);
    -webkit-mask-image: linear-gradient(90deg, transparent, #000 25%, #000 75%, transparent);
    mask-image: linear-gradient(90deg, transparent, #000 25%, #000 75%, transparent);
  }
  .ray {
    height: var(--h);
    opacity: var(--o);
    background: linear-gradient(to bottom, transparent, rgba(255, 255, 255, 0.45), transparent);
  }
  .line {
    height: 19px;
    opacity: var(--line-op);
    background: linear-gradient(to bottom, transparent, rgba(255, 255, 255, 0.29) 40%, #fff 43%, #fff 57%, rgba(255, 255, 255, 0.29) 60%, transparent);
  }

  :global([data-effects='plain']) .canvas { display: none; }
  :global([data-effects='plain']) .stage { background: var(--bg); }
</style>

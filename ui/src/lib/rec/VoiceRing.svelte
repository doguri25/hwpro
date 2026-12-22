<script lang="ts">
  // 녹음 중 입력 막대 둘레의 파형: 목소리가 녹음 단추가 있는 오른쪽 끝에서 나와 위아래로 막대를 한 바퀴 돈다.
  // 막대의 빛무리 안(바깥 15px)에만 그려 종이에 닿지 않는다. 움직임을 줄이면 돌지 않고 높이만 바뀐다.
  import { onMount } from 'svelte';
  import { VOICE_EVERY_MS, VOICE_KEEP, type Voice } from './voice.svelte';
  import { barHeight, levelAt, watchLook } from './voiceLook';

  let { voice }: { voice: Voice } = $props();

  /** 막대 밖으로 나온 자리, 눈금 사이, 눈금의 시작과 가장 긴 길이(px). */
  const OUT = 16;
  const GAP = 6;
  const FROM = 4;
  const LONG = 10;

  let canvas: HTMLCanvasElement;
  let still = $state(false);
  let first = '';
  let last = '';

  function draw() {
    const g = canvas.getContext('2d');
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (!g || w === 0) return;
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const light = g.createLinearGradient(0, 0, w, 0);
    light.addColorStop(0, first);
    light.addColorStop(1, last);
    g.strokeStyle = light;
    g.lineWidth = 2;
    g.lineCap = 'round';
    const r = h / 2 - OUT;
    const flat = w - 2 * OUT - 2 * r;
    const arc = (Math.PI * r) / 2;
    const half = 2 * arc + flat;
    const shift = still ? 0 : Math.min(1, (performance.now() - voice.at) / VOICE_EVERY_MS) / (VOICE_KEEP - 1);
    const n = Math.floor(half / GAP);
    for (let i = 0; i <= n; i++) {
      const s = (i / n) * half;
      const v = still ? barHeight(voice.levels, i, true) : levelAt(voice.levels, s / half - shift);
      // 오른쪽 끝에서 위쪽으로 간 자리(아래쪽은 뒤집어 함께 그린다): 가운데에서 본 방향과 그 점.
      let cx = w / 2 + flat / 2;
      let a = 0;
      if (s < arc) a = s / r;
      else if (s < arc + flat) [cx, a] = [cx - (s - arc), Math.PI / 2];
      else [cx, a] = [w / 2 - flat / 2, Math.PI / 2 + (s - arc - flat) / r];
      const near = r + FROM;
      const far = near + 1 + LONG * v;
      g.globalAlpha = 0.35 + 0.6 * v;
      for (const up of i === 0 || i === n ? [1] : [1, -1]) {
        g.beginPath();
        g.moveTo(cx + near * Math.cos(a), h / 2 - up * near * Math.sin(a));
        g.lineTo(cx + far * Math.cos(a), h / 2 - up * far * Math.sin(a));
        g.stroke();
      }
    }
  }

  onMount(() =>
    watchLook((s) => {
      const css = getComputedStyle(document.documentElement);
      first = css.getPropertyValue('--grad-first').trim() || '#888';
      last = css.getPropertyValue('--grad-last').trim() || '#888';
      still = s;
    }),
  );

  // 멈춘 모양은 크기가 올 때만 그린다. 흐르는 모양은 그림마다(초당 30번까지) 그린다.
  $effect(() => {
    if (!still) return;
    void voice.levels;
    draw();
  });
  $effect(() => {
    if (still) return;
    let before = -Infinity;
    let id = requestAnimationFrame(function step(now) {
      if (now - before >= 30) {
        before = now;
        draw();
      }
      id = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(id);
  });
</script>

<canvas bind:this={canvas} aria-hidden="true" data-testid="voice-ring"></canvas>

<style>
  canvas { position: absolute; inset: -16px; width: calc(100% + 32px); height: calc(100% + 32px); pointer-events: none; }
</style>

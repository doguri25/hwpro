// 빛 무대 재기: 주소의 ?mode= 로 고른 한 가지를 띄우고 `window.report()`가 잰 것을 낸다. 앱의 코드(ui/src)를 그대로 쓴다.
//   stage        앱의 빛 무대 그대로(아무것도 끼우지 않음)      stage-css    WebGL2를 막아 CSS 그림으로 물러선 모습
//   stage-probe  그대로이되 그린 직후의 화소를 읽어 적음        stage-fixed  한 장만 그리고 멈춤(?light=10)
//   stage-moving 움직임 줄이기를 꺼 둔 것처럼 보이게 한 것(GitHub의 맥은 켜져 있다)      stage-still  켜 둔 것처럼 보이게 한 것
//   stage-bare   맥이 아닌 척해 밑그림을 빼고, moving처럼 움직임(밑그림이 있고 없고의 빠르기와 모습을 견준다)
//   stage-again  멈춘 뒤 2초에 창 크기 사건을 보내 한 장을 다시 그림
//   stage-copy   안 보이는 WebGL 캔버스에 그리고 보이는 2D 캔버스로 옮김(moving처럼 움직인다)
//   sweep        크기·테마·시각·신호를 훑어, 빈 그림인지 살피는 한 줄에 색이 얼마나 벌어지는지와 읽는 시간을 적음
//   grid-*       칸마다 조건을 하나씩 바꾼 작은 캔버스들
import { mount } from 'svelte';
import Stage from '../../ui/src/lib/stage/Stage.svelte';
import { createLightGL, lightSize } from '../../ui/src/lib/stage/lightGL';
import { lightState, noSignals, sceneUniforms, type Uniforms } from '../../ui/src/lib/stage/lightState';
import { applyEffects, applyTheme, isThemeKey } from '../../ui/src/lib/theme/theme';

const q = new URLSearchParams(location.search);
const mode = q.get('mode') ?? 'stage';
const log: string[] = [];
const say = (...a: unknown[]) => log.push(a.map((x) => (typeof x === 'string' ? x : JSON.stringify(x))).join(' '));
let frames = 0;
let drawn = 0;
const ticks: number[] = [];
const count = () => (frames++, ticks.push(performance.now()), requestAnimationFrame(count));
requestAnimationFrame(count);
addEventListener('error', (e) => say('오류', e.message));
for (const k of ['webglcontextlost', 'webglcontextrestored', 'webglcontextcreationerror'])
  document.addEventListener(k, (e) => say(k, (e as WebGLContextEvent).statusMessage ?? '', Math.round(performance.now())), true);

type GL = WebGL2RenderingContext;
const hex = (p: ArrayLike<number>) => '#' + [0, 1, 2].map((i) => p[i].toString(16).padStart(2, '0')).join('') + (p[3] === 255 ? '' : '/' + p[3]);
const SPOTS = [[0.1, 0.8], [0.9, 0.8], [0.5, 0.5], [0.1, 0.1], [0.75, 0.1]];
function peek(gl: GL): string {
  const px = new Uint8Array(4);
  return SPOTS.map(([x, y]) => {
    gl.readPixels(Math.floor(x * gl.drawingBufferWidth), Math.floor(y * gl.drawingBufferHeight), 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
    return hex(px);
  }).join(' ');
}
function about(gl: GL): string {
  const dbg = gl.getExtension('WEBGL_debug_renderer_info');
  const p = gl.getShaderPrecisionFormat(gl.FRAGMENT_SHADER, gl.HIGH_FLOAT);
  return [gl.getParameter(gl.VERSION), gl.getParameter(gl.RENDERER), dbg && gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL), dbg && gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL),
    `highp ${p?.precision}`, `uniform ${gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_VECTORS)}`, JSON.stringify(gl.getContextAttributes())].join(' | ');
}

const theme = q.get('theme');
applyTheme(isThemeKey(theme) ? theme : 'aurora');
applyEffects('full');
const app = document.getElementById('app')!;
const proto = HTMLCanvasElement.prototype as unknown as { getContext(...a: unknown[]): unknown };
const real = proto.getContext;

if (q.has('ui')) {
  // 앱의 첫 화면처럼 무대 말고도 칠할 것이 있는 화면.
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;z-index:1;left:30%;top:20%;width:40%;height:60%;border-radius:20px;box-shadow:0 10px 40px #0008;background:linear-gradient(135deg,#19b88c80,#712dce80);-webkit-mask-image:linear-gradient(#000,#0008)';
  box.textContent = '문서를 여기에 놓으세요';
  document.body.append(box);
}
if (mode.startsWith('stage')) {
  if (mode === 'stage-moving' || mode === 'stage-copy' || mode === 'stage-bare' || mode === 'stage-still') {
    const ask = window.matchMedia.bind(window);
    window.matchMedia = (m: string) => (m.includes('reduced-motion') ? ({ matches: mode === 'stage-still', addEventListener() {}, removeEventListener() {} } as unknown as MediaQueryList) : ask(m));
  }
  if (mode === 'stage-copy') {
    proto.getContext = function (this: HTMLCanvasElement, ...a: unknown[]) {
      const back = document.createElement('canvas');
      const gl = real.apply(back, a) as GL | null;
      const flat = real.call(this, '2d', { alpha: false }) as CanvasRenderingContext2D | null;
      if (!gl || !flat) return null;
      const [draw, view] = [gl.drawArrays.bind(gl), gl.viewport.bind(gl)];
      gl.viewport = (x, y, w, h) => { back.width = w; back.height = h; view(x, y, w, h); };
      gl.drawArrays = (m, f, c) => { draw(m, f, c); flat.drawImage(back, 0, 0); drawn++; };
      return gl;
    };
  }
  if (mode === 'stage-bare' || mode === 'stage-copy') Object.defineProperty(navigator, 'platform', { get: () => 'Linux' });
  if (mode === 'stage-moving' || mode === 'stage-bare') {
    const draw = WebGL2RenderingContext.prototype.drawArrays;
    WebGL2RenderingContext.prototype.drawArrays = function (m, f, c) { drawn++; draw.call(this, m, f, c); };
  }
  if (mode === 'stage-again') {
    const w = innerWidth;
    setTimeout(() => {
      say('다시 그리기', Math.round(performance.now()));
      Object.defineProperty(window, 'innerWidth', { configurable: true, get: () => w - 2 });
      dispatchEvent(new Event('resize'));
    }, 2000);
  }
  if (mode === 'stage-css') proto.getContext = () => null;
  if (mode === 'stage-probe') {
    proto.getContext = function (this: HTMLCanvasElement, ...a: unknown[]) {
      const gl = real.apply(this, a) as GL | null;
      if (!gl || (gl as unknown as { seen?: boolean }).seen) return gl;
      (gl as unknown as { seen: boolean }).seen = true;
      say(about(gl));
      const [draw, link] = [gl.drawArrays.bind(gl), gl.linkProgram.bind(gl)];
      gl.linkProgram = (p) => {
        link(p);
        say('링크', gl.getProgramParameter(p, gl.LINK_STATUS), gl.getProgramInfoLog(p) ?? '');
        for (const s of gl.getAttachedShaders(p) ?? []) say('셰이더', gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s) ?? '');
      };
      let n = 0;
      gl.drawArrays = (m, f, c) => {
        draw(m, f, c);
        if ([1, 2, 3, 30, 120].includes(++n)) say(`${n}번째 장`, `${gl.drawingBufferWidth}x${gl.drawingBufferHeight}`, peek(gl), 'getError', gl.getError(), '잃음', gl.isContextLost(), Math.round(performance.now()));
      };
      return gl;
    };
  }
  mount(Stage, { target: app, props: { glyphs: [{ text: '빛', size: 460, left: -20, bottom: -40 }] } });
}

/** 앱의 셰이더 글을 앱의 코드에서 얻는다. */
function sources(): [string, string] {
  const out: string[] = [];
  const src = WebGL2RenderingContext.prototype.shaderSource;
  WebGL2RenderingContext.prototype.shaderSource = function (s, t) { out.push(t); src.call(this, s, t); };
  const c = document.createElement('canvas');
  createLightGL(c)?.dispose();
  WebGL2RenderingContext.prototype.shaderSource = src;
  (c.getContext('webgl2') as GL | null)?.getExtension('WEBGL_lose_context')?.loseContext();
  return [out[0], out[1]];
}
const APP_ATTRS = { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: 'low-power' } as WebGLContextAttributes;
interface Cell { name: string; attrs?: WebGLContextAttributes; frag?: (f: string) => string; vert?: string; buffer?: boolean; late?: boolean; scale?: number; once?: boolean; clear?: boolean; copy?: boolean; css?: string; p3?: boolean; bitmap?: boolean; offscreen?: boolean; paint?: boolean; gpu?: boolean; gl1?: boolean }
const cut = (mark: string) => (f: string) => {
  if (!f.includes(mark)) throw new Error('셰이더에 없는 자리: ' + mark);
  return f.replace(mark, `if (uView.x > 0.0) { o = vec4(col, 1.0); return; }\n${mark}`);
};
const only = (expr: string) => (f: string) => f.replace(/void main\(\) \{[\s\S]*$/, `void main() { o = vec4(${expr}, 1.0); }`);
const VERT_BUF = '#version 300 es\nin vec2 a;\nvoid main() { gl_Position = vec4(a, 0.0, 1.0); }';
const GRAD = `#version 300 es\nprecision highp float; uniform vec4 uView; out vec4 o; void main() { o = vec4(gl_FragCoord.xy / vec2(uView.y * 1.6, uView.y), 0.5, 1.0); }`;
const GRIDS: Record<string, Cell[]> = {
  'grid-attrs': [
    { name: '앱 그대로' },
    { name: 'power 기본', attrs: { powerPreference: 'default' } },
    { name: 'power 높음', attrs: { powerPreference: 'high-performance' } },
    { name: 'alpha 켬', attrs: { alpha: true } },
    { name: 'antialias 켬', attrs: { antialias: true } },
    { name: 'preserve 켬', attrs: { preserveDrawingBuffer: true } },
    { name: '숨겼다 보임', late: true },
    { name: '정점 버퍼', vert: VERT_BUF, buffer: true },
    { name: '화면 크기 1배', scale: 2 },
    { name: '한 장만', once: true },
    { name: '지우기만', clear: true },
    { name: '2D로 옮김', copy: true },
  ],
  // 화면에 내는 길을 바꾼 것들. 셰이더는 앱의 것 그대로다.
  'grid-present': [
    { name: 'will-change', css: 'will-change:transform;' },
    { name: '불투명도 0.99', css: 'opacity:0.99;' },
    { name: '거르개', css: 'filter:brightness(1.01);' },
    { name: '섞기', css: 'mix-blend-mode:screen;' },
    { name: '둥근 모서리', css: 'border-radius:30px;' },
    { name: 'display-p3', p3: true },
    { name: 'bitmaprenderer', bitmap: true },
    { name: '2D로 옮김', copy: true },
    { name: '2D만', paint: true },
    { name: 'transferControl', offscreen: true },
    { name: 'WebGPU', gpu: true },
    { name: 'WebGL1 지우기', gl1: true },
  ],
  'grid-shader': [
    { name: '그러데이션', frag: () => GRAD },
    { name: 'mediump', frag: (f) => f.replace('precision highp', 'precision mediump') },
    { name: '빛 덩어리까지', frag: cut('  float fold = ') },
    { name: '장막까지', frag: cut('  for (int i = 1; i >= 0; i--) {') },
    { name: '웅덩이까지', frag: cut('  // 목소리 물결') },
    { name: '띠까지', frag: cut('  // 색이 자리와') },
    { name: '색 돌림까지', frag: cut('  // 빛줄기와 그') },
    { name: '빛줄기까지', frag: cut('  if (uVoice.x > 0.0) {\n    // 막대') },
    { name: '값 uLc[0]', frag: only('uLc[0].rgb') },
    { name: '값 uL[0] 자리', frag: only('uL[0].xy / 1440.0, uLs[0]') },
    { name: '값 uView 자리', frag: only('fract((uView.zw + vec2(gl_FragCoord.x, uView.y - gl_FragCoord.y) * uView.x) / 720.0), 0.0') },
    { name: '값 uRc[2]', frag: only('uRc[2]') },
  ],
};
if (mode === 'sweep') {
  const c = document.createElement('canvas');
  const g = createLightGL(c);
  const gl = c.getContext('webgl2') as GL | null;
  if (!g || !gl) say('컨텍스트 없음');
  else {
    const worst: Record<string, [number, string]> = {};
    let blanks = 0, n = 0;
    for (const th of ['aurora', 'holo'] as const) {
      g.scene(sceneUniforms(th));
      for (const [w, h] of [[960, 640], [1000, 600], [1440, 900], [1920, 1080], [2560, 1080], [3440, 1440], [3840, 1080], [1080, 1920], [960, 1600], [1512, 945]])
        for (let t = 0; t < 200; t += 33.7)
          for (const busy of [0, 1]) {
            const f = noSignals();
            if (busy) f.busy = { on: true, at: 0, from: 1 };
            g.resize(w, h, 1);
            g.draw(lightState({ theme: th, t, now: t * 1000, signals: f, calm: 0 }));
            const px = new Uint8Array(c.width * 4);
            gl.readPixels(0, c.height >> 1, c.width, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
            let far = 0;
            for (let i = 4; i < px.length; i++) far = Math.max(far, Math.abs(px[i] - px[i % 4]));
            if (far <= 8) blanks++;
            n++;
            if (!worst[th] || far < worst[th][0]) worst[th] = [far, `${w}x${h} t=${t.toFixed(1)} busy=${busy}`];
          }
    }
    say(`${n}장, 비었다고 본 것 ${blanks}, 가장 덜 벌어진 줄`, worst);
  }
}
if (mode === 'blank-time') {
  // 첫 장을 살피는 데 드는 시간: 화면을 붙잡는 몫과, 답이 올 때까지.
  void (async () => {
    for (let k = 0; k < 6; k++) {
      const c = document.createElement('canvas');
      const t0 = performance.now();
      const g = createLightGL(c)!;
      g.scene(sceneUniforms('aurora'));
      g.resize(1440, 900, 2);
      g.draw(lightState({ theme: 'aurora', t: 0, now: 0, signals: noSignals(), calm: 0 }));
      const t1 = performance.now();
      const asked = g.blank();
      const t2 = performance.now();
      const blank = await asked;
      say(`만들고 그리기 ${(t1 - t0).toFixed(1)}ms, 살피기 걸기 ${(t2 - t1).toFixed(1)}ms, 답 ${(performance.now() - t2).toFixed(1)}ms 뒤, 비었음 ${blank}`, (c.getContext('webgl2') as GL).getError());
      (c.getContext('webgl2') as GL).getExtension('WEBGL_lose_context')?.loseContext();
    }
  })();
}
const cells = GRIDS[mode];
if (cells) {
  const [vert, frag] = sources();
  app.style.cssText = 'position:fixed;inset:0;display:grid;grid-template-columns:repeat(4,1fr);grid-template-rows:repeat(3,1fr);gap:6px;background:#444;';
  for (const cell of cells) {
    const box = document.createElement('div');
    box.style.cssText = 'position:relative;overflow:hidden;background:#a00;';
    const c = document.createElement('canvas');
    c.style.cssText = `position:absolute;inset:0;width:100%;height:100%;${cell.late ? 'visibility:hidden;' : ''}${cell.css ?? ''}`;
    const tag = document.createElement('div');
    tag.textContent = cell.name;
    tag.style.cssText = 'position:absolute;left:0;top:0;background:#000;color:#fff;font:14px sans-serif;padding:1px 5px;';
    box.append(c, tag);
    app.append(box);
    try {
      run(cell, c, box, vert, cell.frag ? cell.frag(frag) : frag);
    } catch (e) {
      say(`[${cell.name}]`, '못 함', String(e));
    }
  }
}
function run(cell: Cell, c: HTMLCanvasElement, box: HTMLElement, vert: string, frag: string): void {
  const say1 = (...a: unknown[]) => say(`[${cell.name}]`, ...a);
  if (cell.paint || cell.gl1 || cell.gpu) return void other(cell, c, say1);
  const back = cell.bitmap ? new OffscreenCanvas(300, 150) : cell.offscreen ? c.transferControlToOffscreen() : c;
  const gl = back.getContext('webgl2', { ...APP_ATTRS, ...cell.attrs }) as GL | null;
  if (!gl) return say1('컨텍스트 없음');
  if (cell.p3) (gl as unknown as { drawingBufferColorSpace: string }).drawingBufferColorSpace = 'display-p3';
  if (cells![0] === cell) say1(about(gl));
  const prog = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, cell.vert ?? vert], [gl.FRAGMENT_SHADER, frag]] as const) {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    gl.attachShader(prog, s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) say1('컴파일 실패', gl.getShaderInfoLog(s) ?? '');
  }
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) say1('링크 실패', gl.getProgramInfoLog(prog) ?? '');
  gl.useProgram(prog);
  if (cell.buffer) {
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const at = gl.getAttribLocation(prog, 'a');
    gl.enableVertexAttribArray(at);
    gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
  }
  const SIZE: Record<string, number> = { uBg: 3, uLs: 1, uCx: 1, uRs: 1, uRc: 3, uRn: 1, uLine: 1, uTint: 3, uWave: 3 };
  const set = (u: Uniforms) => {
    for (const [k, v] of Object.entries(u)) {
      const at = gl.getUniformLocation(prog, k);
      const n = SIZE[k] ?? 4;
      if (n === 4) gl.uniform4fv(at, v);
      else if (n === 3) gl.uniform3fv(at, v);
      else gl.uniform1fv(at, v);
    }
  };
  const [vw, vh] = [box.clientWidth, box.clientHeight];
  const s = lightSize(vw * (cell.scale ?? 1), vh * (cell.scale ?? 1), 1);
  if (!cell.offscreen) [c.width, c.height] = [s.w, s.h];
  [back.width, back.height] = [s.w, s.h];
  const show = cell.bitmap ? c.getContext('bitmaprenderer') : null;
  gl.viewport(0, 0, s.w, s.h);
  set({ ...sceneUniforms('aurora'), uView: s.view });
  let flat: CanvasRenderingContext2D | null = null;
  if (cell.copy) {
    const two = document.createElement('canvas');
    [two.width, two.height] = [s.w, s.h];
    two.style.cssText = c.style.cssText;
    c.replaceWith(two);
    flat = two.getContext('2d');
  }
  const t0 = performance.now();
  let n = 0;
  const frame = () => {
    const now = performance.now();
    if (cell.clear) {
      gl.clearColor(0.2, 0.7, 0.3, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
    } else {
      set(lightState({ theme: 'aurora', t: (now - t0) / 1000, now, signals: noSignals(), calm: 0 }));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    flat?.drawImage(c, 0, 0);
    // 화소는 몇 번만 읽는다(읽기가 그림을 살려 내는지도 보려고 grid 밖의 stage는 읽지 않는다).
    if (++n === 1 || n === 60) say1(`${n}번째 장`, `${s.w}x${s.h}`, peek(gl), 'getError', gl.getError(), '잃음', gl.isContextLost(), flat ? '2D ' + SPOTS.map(([x, y]) => hex(flat!.getImageData(Math.floor(x * s.w), Math.floor((1 - y) * s.h) - 1, 1, 1).data)).join(' ') : '');
    if (show) show.transferFromImageBitmap((back as OffscreenCanvas).transferToImageBitmap());
    if (cell.late && n === 1) c.style.visibility = 'visible';
    if (!cell.once) requestAnimationFrame(frame);
  };
  frame();
}

/** WebGL2가 아닌 캔버스들. */
async function other(cell: Cell, c: HTMLCanvasElement, say1: (...a: unknown[]) => void): Promise<void> {
  [c.width, c.height] = [120, 100];
  let frame: () => void;
  if (cell.paint) {
    const f = c.getContext('2d', { alpha: false })!;
    frame = () => { f.fillStyle = '#33b34d'; f.fillRect(0, 0, 120, 100); };
  } else if (cell.gl1) {
    const g = c.getContext('webgl');
    if (!g) return say1('컨텍스트 없음');
    frame = () => { g.clearColor(0.2, 0.7, 0.3, 1); g.clear(g.COLOR_BUFFER_BIT); };
  } else {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const gpu = (navigator as any).gpu;
    const dev = await (await gpu?.requestAdapter())?.requestDevice();
    if (!dev) return say1('WebGPU 없음');
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const g = c.getContext('webgpu' as any) as any;
    g.configure({ device: dev, format: gpu.getPreferredCanvasFormat() });
    say1('WebGPU 됨');
    frame = () => {
      const e = dev.createCommandEncoder();
      e.beginRenderPass({ colorAttachments: [{ view: g.getCurrentTexture().createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0.2, 0.7, 0.3, 1] }] }).end();
      dev.queue.submit([e.finish()]);
    };
  }
  const go = () => (frame(), requestAnimationFrame(go));
  go();
}

// 시작할 때와 그 뒤를 갈라 본다: 켠 뒤 2초부터 끝까지의 장수와, 두 장 넘게 벌어진 틈.
function pace(): string {
  const gaps = ticks.slice(1).map((t, i) => [Math.round(ticks[i]), Math.round(t - ticks[i])]).filter(([, d]) => d > 30);
  const late = ticks.filter((t) => t >= 2000);
  const rate = (a: number[]) => (((a.length - 1) * 1000) / (a[a.length - 1] - a[0])).toFixed(1);
  return `빠르기 첫 갱신 ${Math.round(ticks[0])}ms, 2초까지 ${ticks.length - late.length}번, 그 뒤 초당 ${rate(late)}번, 그 뒤의 틈 ${gaps.filter(([t]) => t >= 2000).length}곳, 시작할 때의 틈(시각,길이) ${JSON.stringify(gaps.filter(([t]) => t < 2000).slice(0, 12))}`;
}

Object.assign(window, {
  report() {
    const el = document.querySelector<HTMLElement>('.stage');
    const c = document.querySelector('canvas');
    const r = document.documentElement;
    return [
      `mode ${mode}${q.has('ui') ? '-ui' : ''}, 창 ${innerWidth}x${innerHeight} 배율 ${devicePixelRatio}, 가려짐 ${document.hidden}, 갱신 ${frames}번(그린 장 ${drawn})/${Math.round(performance.now())}ms`,
      `움직임 줄이기 ${matchMedia('(prefers-reduced-motion: reduce)').matches}, data-effects ${r.dataset.effects}, data-light ${el?.dataset.light}, 캔버스 ${c?.width}x${c?.height} ${c?.className} ${c ? getComputedStyle(c).visibility : ''}`,
      pace(),
      ...log,
    ].join('\n');
  },
});
say(navigator.userAgent);

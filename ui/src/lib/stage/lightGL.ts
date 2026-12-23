// 빛 무대의 그림판: WebGL2 캔버스 한 장에 셰이더 하나로 빛을 그린다. 무엇을 그릴지는 lightState.ts가 셈한다.
// 텍스처·버퍼를 쓰지 않는다. 화소마다 하는 일은 덩어리 5 + 장막 5 + 웅덩이 2 + 띠 2(색 5칸씩) + 빛줄기 2의 짧은 셈과
// 삼각함수 10번이다(신호가 있을 때만 물결 몇 번이 더 든다). 화면의 절반 크기로 그리고 브라우저가 늘인다.
import type { Uniforms } from './lightState';

const VERT = `#version 300 es
void main() {
  gl_Position = vec4(vec2((gl_VertexID << 1) & 2, gl_VertexID & 2) * 2.0 - 1.0, 0.0, 1.0);
}`;

const FRAG = `#version 300 es
precision highp float;
uniform vec4 uView;     // 캔버스 화소 하나의 판 px, 캔버스 높이, 왼쪽 위 화소의 판 좌표
uniform vec3 uBg;
uniform vec4 uL[5];     // 빛 덩어리: 가운데, 1/반지름
uniform vec4 uLc[5];    // 색, 불투명도
uniform float uLs[5];   // 속이 꽉 찬 비율
uniform float uCx[5];   // 장막(세로 빛)의 가로 자리
uniform vec4 uCc[5];
uniform vec4 uG[2];     // 막대 아래 웅덩이
uniform vec4 uGc[2];
uniform vec4 uR[2];     // 빛 띠: 가운데, 반높이, 불투명도
uniform float uRs[2];   // 가장자리가 흐려지는 비율
uniform vec3 uRc[5];
uniform float uRn;      // 띠 색의 수
uniform vec4 uFlow;     // 띠 색이 흐른 칸, 색이 도는 폭, 위상 둘
uniform vec4 uWarp;     // 가장자리 물결 폭, 위상 둘, 장막 접힘 폭
uniform vec4 uY[2];     // 빛줄기: 지나는 점, 반높이, 불투명도
uniform float uLine;
uniform vec4 uPulse;    // 저장 물결: 가운데, 반지름, 세기
uniform vec4 uFocus;    // 모이는 곳, 세기, 위상
uniform vec4 uVoice;    // 녹음 세기, 목소리 크기, 위상 둘
uniform vec3 uTint[3];
uniform vec3 uWave[3];
out vec4 o;

const vec2 ALONG = vec2(0.894427, -0.447214);  // 빛줄기 방향(기울기 -0.5)
const vec2 ACROSS = vec2(0.447214, 0.894427);

float fall(float from, float d) { return 1.0 - smoothstep(from, 1.0, d); }

vec3 ramp(float x) {
  vec3 c = vec3(0.0);
  float n = uRn;
  for (int i = 0; i < 5; i++) {
    if (float(i) >= n) break;
    float d = abs(mod(x - float(i) + n * 0.5, n) - n * 0.5);
    c += uRc[i] * max(0.0, 1.0 - d);
  }
  return c;
}

void main() {
  vec2 p = uView.zw + vec2(gl_FragCoord.x, uView.y - gl_FragCoord.y) * uView.x;

  // 저장 물결: 지나가는 자리의 빛이 유리처럼 휘고 테마 색이 스친다.
  float ring = 0.0;
  float crest = 0.0;
  if (uPulse.w > 0.0) {
    vec2 d = p - uPulse.xy;
    float r = length(d);
    // 앞은 가파르고 뒤로 길게 끌리는 물결.
    float k = (r - uPulse.z) / (r > uPulse.z ? 26.0 : 60.0 + uPulse.z * 0.2);
    ring = exp(-k * k) * uPulse.w;
    float c = (r - uPulse.z) / (3.0 + uPulse.z * 0.008);
    crest = exp(-c * c) * uPulse.w;
    p -= d / max(r, 1.0) * ring * 46.0;
  }
  // 처리 중: 빛이 막대 둘레로 감겨 든다.
  float near = 0.0;
  float far = 0.0;
  if (uFocus.z > 0.0) {
    vec2 d = p - uFocus.xy;
    far = length(d * vec2(0.72, 1.0));
    // 막대는 옆으로 길다: 막대 모양을 따라 바깥으로 옅어진다.
    near = exp(-length(vec2(max(0.0, abs(d.x) - 290.0) * 0.8, d.y)) / 88.0);
    float a = uFocus.z * 1.5 * exp(-far / 230.0);
    float s = sin(a), c = cos(a);
    p = uFocus.xy + vec2(d.x * c - d.y * s, d.x * s + d.y * c);
  }

  float sy = sin(p.y * 0.0071 + uWarp.y);
  vec2 q = p + uWarp.x * vec2(sy - 0.35 * sin(p.y * 0.0133 - uWarp.z), sin(p.x * 0.0058 - uWarp.z));

  vec3 col = uBg;
  for (int i = 4; i >= 0; i--) {
    float d = length((q - uL[i].xy) * uL[i].zw);
    col = mix(col, uLc[i].rgb, uLc[i].a * fall(uLs[i], d));
  }
  float fold = p.x + uWarp.w * sin(p.y * 0.0125 - uWarp.z) + uWarp.w * 0.6 * sy;
  float deep = (p.y - 250.0) / 330.0;
  for (int i = 4; i >= 0; i--) {
    float d = length(vec2((fold - uCx[i]) / 62.0, deep));
    col = mix(col, uCc[i].rgb, uCc[i].a * fall(0.1, d));
  }
  for (int i = 1; i >= 0; i--) {
    float d = length((p - uG[i].xy) * uG[i].zw);
    col = mix(col, uGc[i].rgb, uGc[i].a * fall(0.0, d));
  }

  // 목소리 물결: 띠와 빛줄기가 함께 출렁인다.
  float along = dot(p, ALONG);
  float swell = 0.0;
  if (uVoice.x > 0.0) {
    swell = (uVoice.x * 5.0 + uVoice.y * 46.0) * (0.62 * sin(along * 0.0098 - uVoice.z) + 0.38 * sin(along * 0.0191 + uVoice.w));
  }
  float across = dot(p, ACROSS) + swell;
  for (int i = 0; i < 2; i++) {
    if (uR[i].w <= 0.0) continue;
    float v = (across + uWarp.x * 0.5 * sy - dot(uR[i].xy, ACROSS)) / uR[i].z;
    float m = fall(1.0 - 2.0 * uRs[i], abs(v));
    float x = (along - dot(uR[i].xy, ALONG)) / 1750.0 + 0.5;
    col = mix(col, ramp(x * (uRn - 1.0) - uFlow.x), uR[i].w * m);
  }

  // 색이 자리와 시간에 따라 돈다(밝기는 그대로 두고 색만 돌린다).
  // 흐른 만큼의 차이만 돌리므로 시간이 0이면 토큰 색 그대로다.
  float h1 = p.x * 0.0031 + p.y * 0.0042;
  float h2 = p.x * 0.0052 - p.y * 0.0023;
  float h = uFlow.y * (0.5 * (sin(h1 + uFlow.z) - sin(h1)) + 0.25 * (sin(h2 + uFlow.w) - sin(h2)));
  float hs = sin(h), hc = cos(h);
  vec3 yiq = mat3(0.299, 0.596, 0.211, 0.587, -0.274, -0.523, 0.114, -0.322, 0.312) * col;
  yiq.yz = vec2(yiq.y * hc - yiq.z * hs, yiq.y * hs + yiq.z * hc);
  col = clamp(mat3(1.0, 1.0, 1.0, 0.956, -0.272, -1.106, 0.621, -0.647, 1.703) * yiq, 0.0, 1.0);

  // 빛줄기와 그 가운데 선. 양 끝은 화면 밖에서 스러진다.
  for (int i = 0; i < 2; i++) {
    float v = abs(across - dot(uY[i].xy, ACROSS));
    float end = 1.0 - smoothstep(760.0, 1500.0, abs(along - dot(uY[i].xy, ALONG)));
    float beam = uY[i].w * 0.45 * max(0.0, 1.0 - v / uY[i].z);
    float core = uLine * (exp(-v * v / 4.4) + 0.3 * exp(-v * v / 34.0));
    col = mix(col, vec3(1.0), end * min(1.0, beam + core));
  }

  if (uVoice.x > 0.0) {
    // 막대 높이에 흐르는 소리 가닥 셋.
    float wide = uVoice.x * (0.3 + 0.7 * sin(clamp(p.x / 1440.0, 0.0, 1.0) * 3.14159)) * (5.0 + 92.0 * uVoice.y);
    for (int i = 0; i < 3; i++) {
      float f = float(i);
      float y = uFocus.y + wide * (0.7 * sin(p.x * (0.0085 + 0.0021 * f) - uVoice.z * (1.0 + f) + f * 1.9) + 0.3 * sin(p.x * 0.0193 + uVoice.w * (1.0 + f) + f));
      float v = p.y - y;
      float a = 0.8 * exp(-v * v / 7.0) + (0.2 + 0.32 * uVoice.y) * exp(-v * v / 900.0);
      col = mix(col, uWave[i], uVoice.x * min(1.0, a));
    }
  }
  if (uFocus.z > 0.0) {
    // 먼 곳은 가라앉고, 막대 둘레에는 안으로 조여 드는 빛이 고인다.
    col = mix(col, uBg, uFocus.z * 0.42 * smoothstep(260.0, 1050.0, far));
    float beat = 0.5 + 0.5 * sin(far * 0.021 + uFocus.w);
    vec3 glow = mix(uTint[0], uTint[2], 0.5 + 0.5 * sin(p.x * 0.0045 + uFocus.w));
    col = mix(col, glow, uFocus.z * min(0.96, near * (0.75 + 0.55 * beat)));
    col = mix(col, vec3(1.0), uFocus.z * 0.5 * near * near);
  }
  if (ring > 0.0) {
    col = mix(col, mix(uTint[0], uTint[2], 0.5 + 0.5 * sin(p.x * 0.004 - p.y * 0.007)), ring * 0.5);
    col = mix(col, vec3(1.0), min(1.0, ring * 0.16 + crest * 0.75));
  }

  // 고운 알갱이: 8비트 색의 띠가 지지 않게 한 단계 안에서 흩뜨린다(자리마다 늘 같은 값이라 깜박이지 않는다).
  float grain = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
  o = vec4(col + grain / 255.0, 1.0);
}`;

/** 이름마다 한 묶음의 수. */
const SIZES: Record<string, 1 | 3 | 4> = {
  uView: 4, uBg: 3, uL: 4, uLc: 4, uLs: 1, uCx: 1, uCc: 4, uG: 4, uGc: 4, uR: 4, uRs: 1, uRc: 3, uRn: 1,
  uFlow: 4, uWarp: 4, uY: 4, uLine: 1, uPulse: 4, uFocus: 4, uVoice: 4, uTint: 3, uWave: 3,
};

/** 화면(px)의 절반 크기 캔버스와, 1440x900 판이 화면을 덮는 셈(CSS 그림의 `cover`와 같다). */
export function lightSize(vw: number, vh: number, dpr: number): { w: number; h: number; view: [number, number, number, number] } {
  // 빛은 부드러워 촘촘한 화면에서도 1.5배까지만 따른다(4K 화면에서 화소가 네 배로 늘지 않게).
  const scale = 0.5 * Math.min(1.5, Math.max(1, dpr || 1));
  const w = Math.max(1, Math.round(vw * scale));
  const h = Math.max(1, Math.round(vh * scale));
  const cover = Math.max(vw / 1440, vh / 900) || 1;
  return { w, h, view: [vh / h / cover, h, 720 - vw / 2 / cover, 450 - vh / 2 / cover] };
}

export interface LightGL {
  /** 화면 크기에 맞춘다. 그림이 지워지므로 부른 쪽이 곧바로 다시 그린다. */
  resize(vw: number, vh: number, dpr: number): void;
  /** 바뀌지 않는 값(테마 색). */
  scene(u: Uniforms): void;
  draw(u: Uniforms): void;
  /** 방금 그린 장이 비었는가. `draw`와 같은 차례(task)에 부른다. 답은 그리기가 끝난 뒤에 온다. */
  blank(): Promise<boolean>;
  dispose(): void;
}

/** 한 줄이 거의 한 색인가(RGBA). 어느 테마·크기·시각의 빛이든 한 줄 안에 뚜렷이 다른 색이 있다. */
export function evenColor(px: Uint8Array): boolean {
  for (let i = 4; i < px.length; i++) if (i % 4 !== 3 && Math.abs(px[i] - px[i % 4]) > 8) return false;
  return true;
}

/** WebGL2가 없거나 셰이더를 만들지 못하면 null(부른 쪽이 CSS 그림으로 물러선다). */
export function createLightGL(canvas: HTMLCanvasElement): LightGL | null {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: 'low-power' });
  if (!gl) return null;
  const prog = gl.createProgram();
  const parts = [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]] as const;
  for (const [type, src] of parts) {
    const sh = gl.createShader(type);
    if (!sh) return null;
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    gl.attachShader(prog, sh);
    gl.deleteShader(sh);
  }
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null;
  gl.useProgram(prog);
  const at: Record<string, WebGLUniformLocation | null> = {};
  for (const name of Object.keys(SIZES)) at[name] = gl.getUniformLocation(prog, name);

  function set(u: Uniforms): void {
    for (const [name, v] of Object.entries(u)) {
      const n = SIZES[name];
      if (n === 4) gl!.uniform4fv(at[name], v);
      else if (n === 3) gl!.uniform3fv(at[name], v);
      else gl!.uniform1fv(at[name], v);
    }
  }

  return {
    resize(vw, vh, dpr) {
      const s = lightSize(vw, vh, dpr);
      if (canvas.width !== s.w) canvas.width = s.w;
      if (canvas.height !== s.h) canvas.height = s.h;
      gl.viewport(0, 0, s.w, s.h);
      set({ uView: s.view });
    },
    scene: set,
    draw(u) {
      set(u);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    blank() {
      // 바로 읽으면 첫 장이 끝날 때까지 화면이 멎는다(소프트웨어 그리기에서 0.3초). 버퍼로 옮겨 두고 끝난 뒤에 읽는다.
      const px = new Uint8Array(canvas.width * 4);
      const buf = gl.createBuffer();
      gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buf);
      gl.bufferData(gl.PIXEL_PACK_BUFFER, px.length, gl.STREAM_READ);
      gl.readPixels(0, canvas.height >> 1, canvas.width, 1, gl.RGBA, gl.UNSIGNED_BYTE, 0);
      gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
      const done = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
      gl.flush();
      return new Promise((answer) => {
        const look = () => {
          if (gl.isContextLost()) return answer(false); // 물러서기는 잃음 사건이 한다
          if (done && gl.clientWaitSync(done, 0, 0) === gl.TIMEOUT_EXPIRED) return void setTimeout(look, 50);
          gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buf);
          gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, px);
          gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
          gl.deleteBuffer(buf);
          gl.deleteSync(done);
          answer(evenColor(px));
        };
        setTimeout(look, 50);
      });
    },
    dispose() {
      gl.deleteProgram(prog);
    },
  };
}

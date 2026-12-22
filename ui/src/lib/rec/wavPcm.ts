// 소리 조각(`rec_audio`의 `wav`, base64) 풀기와 만들기(두 번째 바퀴 H1).
// 핵심부가 주는 것은 16kHz 한 채널 16비트 WAV다. `decodeAudioData`를 거치지 않고 표본을 바로 읽어 `AudioBuffer`에 넣는다
// (장치가 없는 환경에서도 풀리고, 풀다가 막히는 일이 없다). 만드는 쪽(`encodeWav`)은 가짜 백엔드와 시험이 쓴다.

export interface Pcm {
  sampleRate: number;
  /** -1..1 */
  samples: Float32Array;
}

function bytesOf(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** 16비트 정수 한 채널 WAV를 푼다. 다른 모양이면 던진다. 머리만 있는 WAV는 표본 0개다. */
export function decodeWav(b64: string): Pcm {
  const b = bytesOf(b64);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const tag = (at: number) => String.fromCharCode(b[at], b[at + 1], b[at + 2], b[at + 3]);
  if (b.length < 12 || tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('WAV가 아님');
  let rate = 0;
  let at = 12;
  while (at + 8 <= b.length) {
    const size = v.getUint32(at + 4, true);
    const body = at + 8;
    if (tag(at) === 'fmt ' && body + 16 <= b.length) {
      const [format, channels, bits] = [v.getUint16(body, true), v.getUint16(body + 2, true), v.getUint16(body + 14, true)];
      if (format !== 1 || channels !== 1 || bits !== 16) throw new Error('지원하지 않는 WAV');
      rate = v.getUint32(body + 4, true);
    } else if (tag(at) === 'data') {
      if (rate === 0) throw new Error('fmt가 data보다 뒤에 있음');
      const n = Math.floor(Math.min(size, b.length - body) / 2);
      const samples = new Float32Array(n);
      for (let i = 0; i < n; i++) samples[i] = v.getInt16(body + i * 2, true) / 32768;
      return { sampleRate: rate, samples };
    }
    at = body + size + (size % 2);
  }
  throw new Error('data가 없음');
}

/** 16비트 정수 표본을 한 채널 WAV(base64)로. */
export function encodeWav(samples: ArrayLike<number>, sampleRate = 16_000): string {
  const dataLen = samples.length * 2;
  const b = new Uint8Array(44 + dataLen);
  const v = new DataView(b.buffer);
  const put = (at: number, s: string) => [...s].forEach((c, i) => (b[at + i] = c.charCodeAt(0)));
  put(0, 'RIFF');
  v.setUint32(4, 36 + dataLen, true);
  put(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, sampleRate, true);
  v.setUint32(28, sampleRate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  put(36, 'data');
  v.setUint32(40, dataLen, true);
  for (let i = 0; i < samples.length; i++) v.setInt16(44 + i * 2, samples[i], true);
  let bin = '';
  for (let i = 0; i < b.length; i += 0x8000) bin += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(bin);
}

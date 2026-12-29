import { describe, expect, it } from 'vitest';
import css from './docfonts.css?raw';
import mainTs from '../../main.ts?raw';
import readme from '../../../public/licenses/fonts/README.txt?raw';
import oflBatang from '../../../public/licenses/fonts/Batang/OFL.txt?raw';
import oflGulim from '../../../public/licenses/fonts/Gulim/OFL.txt?raw';
import oflDotum from '../../../public/licenses/fonts/Dotum/OFL.txt?raw';
import oflGungsuh from '../../../public/licenses/fonts/Gungsuh/OFL.txt?raw';
import oflNanumGothic from '../../../public/licenses/fonts/NanumGothic/OFL.txt?raw';
import oflNanumMyeongjo from '../../../public/licenses/fonts/NanumMyeongjo/OFL.txt?raw';
import oflGowunBatang from '../../../public/licenses/fonts/GowunBatang/OFL.txt?raw';
import oflGowunDodum from '../../../public/licenses/fonts/GowunDodum/OFL.txt?raw';
import oflPretendard from '../../../public/licenses/fonts/Pretendard/OFL.txt?raw';
// 글꼴 파일의 바이트: ?inline은 base64 data 주소로 준다(node 형식 선언 없이 읽는 길).
import batang from '../../assets/docfonts/Batang-hangul-400.woff2?inline';
import gulim from '../../assets/docfonts/Gulim-hangul-400.woff2?inline';
import dotum from '../../assets/docfonts/Dotum-hangul-400.woff2?inline';
import gungsuh from '../../assets/docfonts/Gungsuh-hangul-400.woff2?inline';
import gowunBatang from '../../assets/docfonts/GowunBatang-hangul-400.woff2?inline';
import gowunBatangBold from '../../assets/docfonts/GowunBatang-hangul-700.woff2?inline';
import gowunDodum from '../../assets/docfonts/GowunDodum-hangul-400.woff2?inline';
import bundled from '../../../../crates/bitgeul-core/src/docfonts.rs?raw';
import genFonts from '../../../scripts/gen-docfonts.py?raw';
import { FIXED_FONTS } from '../protocol';
import pretReg from 'pretendard/dist/web/static/woff2/Pretendard-Regular.woff2?inline';
import pretBold from 'pretendard/dist/web/static/woff2/Pretendard-Bold.woff2?inline';

function bytes(dataUrl: string): Uint8Array {
  const b64 = dataUrl.slice(dataUrl.indexOf('base64,') + 7);
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** WOFF2 파일에서 cmap 표를 꺼내 글꼴이 글리프를 가진 코드 포인트의 집합을 만든다(cmap은 변환되지 않는 표). */
async function coveredCodePoints(woff2: Uint8Array): Promise<Set<number>> {
  const zlib = (await import(/* @vite-ignore */ 'node:zlib' as string)) as {
    brotliDecompressSync(b: Uint8Array): Uint8Array;
  };
  const dv = new DataView(woff2.buffer, woff2.byteOffset, woff2.byteLength);
  expect(String.fromCharCode(...woff2.slice(0, 4))).toBe('wOF2');
  const numTables = dv.getUint16(12);
  const compressedSize = dv.getUint32(20);
  let p = 48;
  const base128 = () => {
    let v = 0;
    for (let i = 0; i < 5; i++) {
      const b = woff2[p++];
      v = v * 128 + (b & 0x7f);
      if (!(b & 0x80)) return v;
    }
    throw new Error('UIntBase128');
  };
  // 알려진 태그 표의 앞쪽(색인 0~11)만 필요하다: cmap=0, glyf=10, loca=11. 그 밖의 색인은 변환 여부만 본다.
  const known = ['cmap', 'head', 'hhea', 'hmtx', 'maxp', 'name', 'OS/2', 'post', 'cvt ', 'fpgm', 'glyf', 'loca'];
  const lengths: Array<{ tag: string; len: number }> = [];
  for (let i = 0; i < numTables; i++) {
    const flags = woff2[p++];
    const idx = flags & 0x3f;
    const version = flags >> 6;
    let tag: string;
    if (idx === 63) {
      tag = String.fromCharCode(...woff2.slice(p, p + 4));
      p += 4;
    } else {
      tag = known[idx] ?? `#${idx}`;
    }
    const orig = base128();
    const isGlyfLoca = tag === 'glyf' || tag === 'loca';
    const transformed = isGlyfLoca ? version === 0 : version !== 0;
    lengths.push({ tag, len: transformed ? base128() : orig });
  }
  const raw = zlib.brotliDecompressSync(woff2.slice(p, p + compressedSize));
  let off = 0;
  let cmapAt = -1;
  for (const t of lengths) {
    if (t.tag === 'cmap') cmapAt = off;
    off += t.len;
  }
  expect(cmapAt).toBeGreaterThanOrEqual(0);
  const c = new DataView(raw.buffer, raw.byteOffset + cmapAt);
  const nSub = c.getUint16(2);
  const covered = new Set<number>();
  for (let i = 0; i < nSub; i++) {
    const plat = c.getUint16(4 + i * 8);
    const enc = c.getUint16(6 + i * 8);
    const so = c.getUint32(8 + i * 8);
    if (!((plat === 3 && (enc === 1 || enc === 10)) || plat === 0)) continue;
    const fmt = c.getUint16(so);
    if (fmt === 4) {
      const segX2 = c.getUint16(so + 6);
      const seg = segX2 / 2;
      const endO = so + 14;
      const startO = endO + segX2 + 2;
      const deltaO = startO + segX2;
      const rangeO = deltaO + segX2;
      for (let s = 0; s < seg; s++) {
        const end = c.getUint16(endO + s * 2);
        const start = c.getUint16(startO + s * 2);
        const delta = c.getInt16(deltaO + s * 2);
        const ro = c.getUint16(rangeO + s * 2);
        for (let ch = start; ch <= end && ch !== 0xffff; ch++) {
          let gid: number;
          if (ro === 0) gid = (ch + delta) & 0xffff;
          else {
            const g = c.getUint16(rangeO + s * 2 + ro + (ch - start) * 2);
            gid = g === 0 ? 0 : (g + delta) & 0xffff;
          }
          if (gid !== 0) covered.add(ch);
        }
      }
    } else if (fmt === 12) {
      const groups = c.getUint32(so + 12);
      for (let g = 0; g < groups; g++) {
        const s = c.getUint32(so + 16 + g * 12);
        const e = c.getUint32(so + 20 + g * 12);
        const gid = c.getUint32(so + 24 + g * 12);
        if (gid === 0) continue;
        for (let ch = s; ch <= e; ch++) covered.add(ch);
      }
    }
  }
  return covered;
}

const FACES = [...css.matchAll(/@font-face\s*\{([^}]*)\}/g)].map((m) => {
  const body = m[1];
  const get = (k: string) => new RegExp(`${k}\\s*:\\s*([^;]+);`).exec(body)?.[1].trim() ?? '';
  return {
    family: get('font-family').replace(/['"]/g, ''),
    weight: get('font-weight'),
    display: get('font-display'),
    file: /url\(([^)]+)\)/.exec(get('src'))?.[1] ?? '',
  };
});

/** 핵심부의 표(`docfonts::BUNDLED`): 파일마다 그것으로 그리는 이름들. */
const BUNDLED = [...bundled.matchAll(/Bundled \{ file: "([^"]+)", names: &\[([^\]]*)\]/g)].map((m) => ({
  file: m[1],
  names: [...m[2].matchAll(/"([^"]+)"/g)].map((n) => n[1]),
}));

describe('문서 글꼴 선언(docfonts.css)', () => {
  it('선언한 이름과 파일의 짝이 핵심부의 표와 같다: PDF도 화면과 같은 글꼴로 나온다', () => {
    expect(BUNDLED).toHaveLength(13);
    const css = FACES.map((f) => `${f.file.split('/').pop()} ${f.family}`).sort();
    // 바탕·굴림·돋움의 한글 이름은 선언하지 않는다: 이 컴퓨터에 진짜가 있으면 그것을 쓰고, 없으면 목록의 다음 이름(영문)이 받는다.
    const korean = ['바탕', '굴림', '굴림체', '돋움'];
    const core = BUNDLED.flatMap((b) => b.names.filter((n) => !korean.includes(n)).map((n) => `${b.file} ${n}`)).sort();
    expect(css).toEqual(core);
  });

  it('굵은 파일이 있는 글꼴만 700을 선언하고, 이름마다 400이 있다', () => {
    const weights = (family: string) => FACES.filter((f) => f.family === family).map((f) => f.weight).sort();
    for (const family of new Set(FACES.map((f) => f.family))) {
      const bold = ['Pretendard', '나눔고딕', 'NanumGothic', '나눔명조', 'NanumMyeongjo', '고운바탕', 'Gowun Batang'].includes(family);
      expect(weights(family), family).toEqual(bold ? ['400', '700'] : ['400']);
    }
  });

  it('모든 선언이 font-display: block이다', () => {
    for (const f of FACES) expect(f.display).toBe('block');
  });

  it('글꼴 파일은 모두 앱 안의 상대 경로다(바깥 주소 없음)', () => {
    for (const f of FACES) {
      expect(f.file).not.toMatch(/^(?:https?:)?\/\//);
      expect(f.file).toMatch(/\.(?:woff2|ttf)$/);
    }
    expect(css).not.toMatch(/https?:\/\/[^\s*]*\.(?:woff2?|ttf|otf)/);
  });

  it('고를 수 있는 글꼴 가운데 아홉이 앱에 실려 있다', () => {
    const names = new Set(BUNDLED.flatMap((b) => b.names));
    expect(FIXED_FONTS.filter((f) => names.has(f))).toEqual(['바탕', '돋움', '굴림', '궁서', '나눔고딕', '나눔명조', '고운바탕', '고운돋움', 'Pretendard']);
  });

  it('GulimChe는 Gulim과 같은 파일을 가리킨다(별칭)', () => {
    const g = FACES.find((f) => f.family === 'Gulim')!;
    const gc = FACES.find((f) => f.family === 'GulimChe')!;
    expect(gc.file).toBe(g.file);
  });

  it('main.ts가 불러온다', () => {
    expect(mainTs).toContain("import './lib/theme/docfonts.css'");
  });
});

describe('글꼴 파일 내용', () => {
  const HANGUL = Array.from({ length: 0xd7a3 - 0xac00 + 1 }, (_, i) => 0xac00 + i);
  const LATIN = Array.from({ length: 0x7e - 0x20 + 1 }, (_, i) => 0x20 + i);
  const cases: Array<[string, string]> = [
    ['Batang', batang],
    ['Gulim', gulim],
    ['Dotum', dotum],
    ['Gungsuh', gungsuh],
    ['Gowun Batang 400', gowunBatang],
    ['Gowun Batang 700', gowunBatangBold],
    ['Gowun Dodum', gowunDodum],
    ['Pretendard 400', pretReg],
    ['Pretendard 700', pretBold],
  ];
  for (const [name, url] of cases) {
    it(`${name}: 한글 음절 11,172자와 기본 라틴 95자가 모두 들어 있다`, async () => {
      const cov = await coveredCodePoints(bytes(url));
      expect(HANGUL.filter((c) => !cov.has(c))).toEqual([]);
      expect(LATIN.filter((c) => !cov.has(c))).toEqual([]);
    });
  }

  it('부분집합에는 한자가 없다(크기를 위해 뺐다)', async () => {
    for (const url of [batang, gulim, dotum, gungsuh, gowunBatang, gowunBatangBold, gowunDodum]) {
      const cov = await coveredCodePoints(bytes(url));
      expect([...cov].filter((c) => c >= 0x4e00 && c <= 0x9fff)).toHaveLength(0);
    }
  });

  it('크기: 부분집합 일곱 개의 합이 2.7MB 안쪽이다', () => {
    const total = [batang, gulim, dotum, gungsuh, gowunBatang, gowunBatangBold, gowunDodum].reduce((n, u) => n + bytes(u).length, 0);
    expect(total).toBeLessThan(2_700_000);
  });

  it('나눔은 저자가 낸 파일 그대로다(예약 글꼴 이름이 있어 바꾸면 그 이름을 쓸 수 없다)', async () => {
    const fs = (await import(/* @vite-ignore */ 'node:fs' as string)) as { readFileSync(p: string): Uint8Array };
    const crypto = (await import(/* @vite-ignore */ 'node:crypto' as string)) as {
      createHash(a: string): { update(b: Uint8Array): { digest(e: string): string } };
    };
    const copies = genFonts.slice(genFonts.indexOf('COPIES = {'));
    const want = [...copies.matchAll(/'(Nanum[^']+\.ttf)': \('[^']+', '[^']+', '([0-9a-f]{64})'\)/g)];
    expect(want).toHaveLength(4);
    for (const [, file, sha] of want) {
      expect(crypto.createHash('sha256').update(fs.readFileSync(`src/assets/docfonts/${file}`)).digest('hex'), file).toBe(sha);
    }
  });
});

describe('사용 조건 글', () => {
  it('글꼴마다 OFL 원문과 저작권 줄이 있다', () => {
    for (const t of [oflBatang, oflGulim, oflDotum, oflGungsuh, oflNanumGothic, oflNanumMyeongjo, oflGowunBatang, oflGowunDodum, oflPretendard]) {
      expect(t).toMatch(/^Copyright/);
      expect(t).toMatch(/SIL OPEN FONT LICENSE\s+Version 1\.1/i);
    }
  });

  it('목록에 모든 글꼴과 바꾼 것이 적혀 있다', () => {
    for (const n of ['Batang', 'Gulim', 'Dotum', 'Gungsuh', '나눔고딕', '나눔명조', 'Gowun Batang', 'Gowun Dodum', 'Pretendard']) expect(readme).toContain(n);
    expect(readme).toContain('한글 부분집합 woff2로 변환');
    expect(readme).toContain('바꾼 것: 없음');
  });
});

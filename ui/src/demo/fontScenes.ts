// ?demo=fonts 장면: rhwp가 실제로 내는 font-family 목록 문자열로 쪽 SVG를 만들어 글꼴 공급을 눈과 시험으로 본다.
// 목록 문자열은 rhwp 0.9.2 `renderer/font_fallback.rs`가 내는 그대로다(docs/dev/글꼴-조사.md 2절).
// 가짜 글은 이 앱 견본에 쓰는 지어낸 공문 글이다. 글자마다 <text> 하나, 위치는 한글 1em·그 밖 0.5em(rhwp처럼 글자 단위로 놓는다).
import { sanitizeSvg } from '../lib/view/sanitize';
import { prefixSvgIds } from '../lib/view/svgIds';

const TAIL = "'HCR Batang','함초롬바탕','HCR Batang Ext','함초롬바탕 확장','HCR Batang ExtB','함초롬바탕 확장B','RHWP Old Hangul','Segoe UI Emoji','Noto Emoji','Noto Color Emoji'";
const SERIF_CORE = "'Haansoft Batang','Batang','바탕','Nanum Myeongjo','AppleMyungjo','Noto Serif KR','Noto Serif CJK KR'";
const GULIM_CHAIN = `'굴림','Gulim','Noto Sans KR ExtraLight','Noto Sans KR','Noto Sans CJK KR','Malgun Gothic','맑은 고딕','Apple SD Gothic Neo','HCR Dotum','함초롬돋움','Pretendard',${TAIL},sans-serif`;
const DOTUM_CHAIN = `'돋움','Dotum','고딕','Noto Sans KR ExtraLight','Noto Sans KR','Noto Sans CJK KR','Malgun Gothic','맑은 고딕','Apple SD Gothic Neo','HCR Dotum','함초롬돋움','Pretendard',${TAIL},sans-serif`;

export const CHAINS = {
  hcrBatang: `'함초롬바탕',${SERIF_CORE},${TAIL},serif`,
  batang: `'바탕','Batang',${SERIF_CORE},${TAIL},serif`,
  malgun: `'맑은 고딕','Malgun Gothic','맑은 고딕','Apple SD Gothic Neo','HCR Dotum','함초롬돋움','Noto Sans KR','Noto Sans CJK KR','Pretendard',${TAIL},sans-serif`,
  gulim: GULIM_CHAIN,
  dotum: DOTUM_CHAIN,
  gulimche: "'굴림체','GulimChe','GulimChe','굴림체','D2Coding','Noto Sans Mono','Segoe UI Emoji','Noto Emoji','Noto Color Emoji',monospace",
};

/** 굵은 글은 `Noto Sans KR ExtraLight`를 목록에서 뺀다(rhwp generic_fallback_for_weight). */
function bold(chain: string): string {
  return chain.replace("'Noto Sans KR ExtraLight',", '');
}

export interface FontScene {
  id: string;
  label: string;
  /** 이 장면에서 실제로 쓰여야 하는 글꼴(시험이 CDP로 확인한다). */
  expect: string;
  chain: string;
  bold: boolean;
  lines: string[];
}

const L1 = '수신 새솔초등학교장  제목 방과후학교 운영 계획 제출 안내';
const L2 = '1. 관련: 가람교육지원청 초등교육과-1234(2026. 11. 20.) ABC abc 0123';

export const FONT_SCENES: FontScene[] = [
  { id: 'hcr-batang', label: '명조 · 함초롬바탕 문서 → Batang', expect: 'Batang', chain: CHAINS.hcrBatang, bold: false, lines: [L1, L2] },
  { id: 'batang', label: '명조 · 바탕 문서 → Batang', expect: 'Batang', chain: CHAINS.batang, bold: false, lines: [L1, L2] },
  { id: 'batang-bold', label: '명조 굵게 → Batang(굵은 파일 없음, 합성)', expect: 'Batang', chain: CHAINS.hcrBatang, bold: true, lines: [L1, L2] },
  { id: 'hanja', label: '명조 + 한자(부분집합에 없음) → 한자는 시스템 글꼴', expect: 'Batang', chain: CHAINS.hcrBatang, bold: false, lines: ['관련 근거: 學校 運營 計劃 提出 (2026. 12. 18.)', L2] },
  { id: 'malgun', label: '고딕 · 맑은 고딕 문서 → Pretendard', expect: 'Pretendard', chain: CHAINS.malgun, bold: false, lines: [L1, L2] },
  { id: 'malgun-bold', label: '고딕 굵게 → Pretendard 700', expect: 'Pretendard', chain: bold(CHAINS.malgun), bold: true, lines: [L1, L2] },
  { id: 'gulim', label: '굴림 문서 → Gulim', expect: 'Gulim', chain: CHAINS.gulim, bold: false, lines: [L1, L2] },
  { id: 'gulim-bold', label: '굴림 굵게 → Gulim(합성)', expect: 'Gulim', chain: bold(CHAINS.gulim), bold: true, lines: [L1, L2] },
  { id: 'dotum', label: '돋움 문서 → Dotum', expect: 'Dotum', chain: CHAINS.dotum, bold: false, lines: [L1, L2] },
  { id: 'dotum-bold', label: '돋움 굵게 → Dotum(합성)', expect: 'Dotum', chain: bold(CHAINS.dotum), bold: true, lines: [L1, L2] },
  { id: 'gulimche', label: '굴림체(고정폭) 문서 → GulimChe(= Gulim 파일)', expect: 'GulimChe', chain: CHAINS.gulimche, bold: false, lines: [L1, L2] },
];

export const SCENE_W = 690;
export const SCENE_H = 112;
const SIZE = 17;

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
const attr = (chain: string) => esc(chain).replace(/'/g, '&apos;');

function sceneSvg(sc: FontScene): string {
  const fam = attr(sc.chain);
  const weight = sc.bold ? ' font-weight="bold"' : '';
  const texts: string[] = [];
  sc.lines.forEach((line, row) => {
    let x = 28;
    const y = 40 + row * 34;
    for (const ch of line) {
      if (ch !== ' ') {
        texts.push(`<text x="${x.toFixed(2)}" y="${y}" font-family="${fam}" font-size="${SIZE}" fill="#000000"${weight}>${esc(ch)}</text>`);
      }
      x += ch.charCodeAt(0) < 0x2e80 ? SIZE * 0.5 : SIZE;
    }
  });
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${SCENE_W}" height="${SCENE_H}" viewBox="0 0 ${SCENE_W} ${SCENE_H}">` +
    `<defs><clipPath id="body-clip-8"><rect x="12" y="8" width="${SCENE_W - 24}" height="${SCENE_H - 16}"/></clipPath></defs>` +
    `<rect x="0" y="0" width="${SCENE_W}" height="${SCENE_H}" fill="#ffffff"/>` +
    `<g clip-path="url(#body-clip-8)">${texts.join('')}</g></svg>`
  );
}

/** 앱과 같은 길: 정화 → 쪽별 접두. PageSlot에 줄 노드를 만든다(브라우저에서만). */
export function buildSceneNodes(): Array<{ scene: FontScene; node: SVGSVGElement | undefined }> {
  return FONT_SCENES.map((scene, i) => {
    const out = sanitizeSvg(sceneSvg(scene));
    if (out) prefixSvgIds(out.node, `fonts-s${i}-`);
    return { scene, node: out?.node };
  });
}

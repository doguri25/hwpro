// 글꼴 목록의 줄: 이름마다 제 글꼴로 그린 견본과, 이 컴퓨터에 없을 때 무엇으로 보이는지의 말.
import type { DocCatalog } from '../protocol';
import { ro, shownFont } from './substitutes.svelte';

/** 그 이름의 글꼴이 이 컴퓨터(또는 앱)에 있는가. */
export type FontShown = (name: string) => boolean;

export interface FontRow {
  font: string;
  /** 견본에 쓸 CSS `font-family` 값. 종이에 그릴 때의 대체 차례를 따른다. */
  sample: string;
  /** 제 모양으로 보이면 없다. */
  hint?: string;
}

const SERIF = ['Haansoft Batang', 'Batang', '바탕', 'Nanum Myeongjo', 'AppleMyungjo', 'Noto Serif KR', 'Noto Serif CJK KR', 'serif'];
const SANS = ['Malgun Gothic', '맑은 고딕', 'Apple SD Gothic Neo', 'HCR Dotum', '함초롬돋움', 'Noto Sans KR', 'Noto Sans CJK KR', 'Pretendard', 'sans-serif'];
/** 앱에 실린 글꼴을 다른 이름으로 부르는 것(종이의 목록에는 둘 다 들어간다). */
const ALSO: Readonly<Record<string, string>> = {
  굴림: 'Gulim', 돋움: 'Dotum', 바탕: 'Batang', 굴림체: 'GulimChe', 함초롬바탕: 'HCR Batang', 함초롬돋움: 'HCR Dotum', '맑은 고딕': 'Malgun Gothic',
};
// 'sans' 뒤의 serif는 세지 않는다. 뒤돌아보기 정규식은 사파리 16.4부터라, 그보다 옛 맥 13에서는 화면이 통째로 뜨지 않는다.
const SERIF_NAME = /바탕|명조|궁서|batang|myeongjo|myungjo|gungsuh|times|georgia|palatino|^(?:(?!sans).)*serif/i;

/** 종이가 그 글꼴을 찾는 차례. 문서 엔진의 대체 목록에서 한글 글꼴만 옮긴 것이다. */
export function familiesFor(name: string): string[] {
  const also = ALSO[name];
  return [name, ...(also ? [also] : []), ...(SERIF_NAME.test(name) ? SERIF : SANS)];
}

const GENERIC = new Set(['serif', 'sans-serif']);
const css = (families: readonly string[]) => families.map((f) => (GENERIC.has(f) ? f : `'${f.replace(/[\\']/g, '\\$&')}'`)).join(', ');

/**
 * 목록의 줄들. 문서의 글에 쓰인 글꼴이 먼저, 그다음이 제 모양으로 보이는 것, 다른 글꼴로 보이는 것은 맨 뒤다(각각 원래 차례).
 * `available`이 없으면(아직 알 수 없으면) 받은 차례 그대로 두고 말을 붙이지 않는다.
 */
export function fontRows(catalog: Pick<DocCatalog, 'fonts' | 'docFonts'>, available?: FontShown): FontRow[] {
  const rows = catalog.fonts.map((font) => {
    const families = familiesFor(font);
    const shown = available ? shownFont(families, available) : null;
    return { font, sample: css(families), hint: shown === null ? undefined : `이 컴퓨터에 없어 ${shown}${ro(shown)} 보임` };
  });
  if (!available) return rows;
  const used = new Set(catalog.docFonts.map((f) => f.name));
  const rank = (r: FontRow) => (used.has(r.font) ? 0 : r.hint === undefined ? 1 : 2);
  return rows.map((r, i) => ({ r, i })).sort((a, b) => rank(a.r) - rank(b.r) || a.i - b.i).map(({ r }) => r);
}

// 대체 글꼴 알림: 그린 쪽 SVG의 font-family 목록(rhwp가 만든 "적힌 글꼴, 대체 후보…")에서, 적힌 글꼴이 이 컴퓨터에
// 없을 때 화면이 실제로 쓰는 후보를 고른다. 글자 배치는 핵심부의 너비표가 정하므로 이것은 모양 알림일 뿐이다.
import { SvelteMap } from 'svelte/reactivity';
import type { DocFont } from '../protocol';

export interface Substitute {
  /** 문서에 적힌 글꼴 이름. */
  name: string;
  /** 화면에 보이는 글꼴. */
  shown: string;
}

const GENERIC = new Set(['serif', 'sans-serif', 'monospace']);
/** 같은 글꼴을 앱에 든 영문 이름으로 보이는 것은 대체가 아니다(docfonts.css). */
const SAME: Readonly<Record<string, string>> = { 바탕: 'Batang', 굴림: 'Gulim', 돋움: 'Dotum', 굴림체: 'GulimChe' };
const LABEL: Readonly<Record<string, string>> = {
  Batang: '바탕(앱에 든 무료 글꼴)',
  Gulim: '굴림(앱에 든 무료 글꼴)',
  GulimChe: '굴림(앱에 든 무료 글꼴)',
  Dotum: '돋움(앱에 든 무료 글꼴)',
  Pretendard: 'Pretendard(앱에 든 글꼴)',
  'Noto Serif KR': '본명조',
  'Noto Serif CJK KR': '본명조',
  'Noto Sans KR': '본고딕',
  'Noto Sans CJK KR': '본고딕',
  'Noto Sans KR ExtraLight': '본고딕',
  'Nanum Myeongjo': '나눔명조',
  'Apple SD Gothic Neo': '애플 SD 산돌고딕 Neo',
  AppleMyungjo: '애플 명조',
};

/** "…로/으로 보임"의 조사. 괄호 앞 낱말의 받침을 본다. */
export function ro(word: string): '로' | '으로' {
  const head = word.replace(/\([^)]*\)$/, '').trim();
  const code = head.charCodeAt(head.length - 1);
  const jong = code >= 0xac00 && code <= 0xd7a3 ? (code - 0xac00) % 28 : 0;
  return jong === 0 || jong === 8 ? '로' : '으로';
}

/** CSS `font-family` 값을 이름 목록으로. */
export function familiesOf(value: string): string[] {
  const out: string[] = [];
  for (const m of value.matchAll(/'((?:\\.|[^'\\])*)'|"((?:\\.|[^"\\])*)"|([^,'"]+)/g)) {
    const name = (m[1] ?? m[2] ?? m[3] ?? '').replace(/\\(.)/g, '$1').trim();
    if (name) out.push(name);
  }
  return out;
}

/** 첫 이름이 없을 때 보이는 글꼴의 말. 대체가 아니면 null. */
export function shownFont(families: readonly string[], available: (name: string) => boolean): string | null {
  const [name, ...rest] = families;
  if (name === undefined || GENERIC.has(name) || available(name)) return null;
  const used = rest.find((f) => GENERIC.has(f) || available(f));
  if (used === undefined || GENERIC.has(used)) return '시스템 기본 글꼴';
  return SAME[name] === used ? null : (LABEL[used] ?? used);
}

/**
 * 이 컴퓨터(또는 앱)에 그 글꼴이 있는가. `document.fonts.check`는 없는 이름에도 true라 믿을 수 없어,
 * 앱이 선언한 글꼴 말고는 글 너비가 기본 글꼴과 달라지는지로 가린다.
 */
export function browserFonts(): (name: string) => boolean {
  const known = new Map<string, boolean>();
  let declared: Set<string> | null = null;
  let ctx: CanvasRenderingContext2D | null | undefined;
  const PROBE = 'mmmmWWWWlli10.,가나다라한글';
  const width = (font: string) => {
    ctx!.font = `72px ${font}`;
    return ctx!.measureText(PROBE).width;
  };
  return (name) => {
    let has = known.get(name);
    if (has !== undefined) return has;
    declared ??= new Set([...(document.fonts ?? [])].map((f) => f.family.replace(/^["']|["']$/g, '')));
    ctx ??= document.createElement('canvas').getContext('2d');
    const quoted = `"${name.replace(/[\\"]/g, '\\$&')}"`;
    // 잴 수 없으면 있다고 본다(틀린 알림보다 낫다).
    has = declared.has(name) || !ctx || ['monospace', 'serif', 'sans-serif'].some((base) => width(`${quoted}, ${base}`) !== width(base));
    known.set(name, has);
    return has;
  };
}

export class FontSubs {
  private docs = new SvelteMap<string, Substitute[]>();
  private tried = new Map<string, Set<string>>();
  private names = new SvelteMap<string, readonly DocFont[]>();

  /** 그 이름의 글꼴이 이 컴퓨터나 앱에 있는가. */
  readonly has: (name: string) => boolean;

  constructor(available: (name: string) => boolean = browserFonts()) {
    this.has = available;
  }

  /** 그린 쪽 하나의 글꼴을 더한다. */
  seen(docId: string, page: Element): void {
    let done = this.tried.get(docId);
    if (!done) this.tried.set(docId, (done = new Set()));
    const found: Substitute[] = [];
    for (const el of page.querySelectorAll('[font-family]')) {
      const value = el.getAttribute('font-family') ?? '';
      if (done.has(value)) continue;
      done.add(value);
      const families = familiesOf(value);
      const shown = shownFont(families, this.has);
      if (shown !== null) found.push({ name: families[0]!, shown });
    }
    if (found.length === 0) return;
    const list = [...(this.docs.get(docId) ?? [])];
    for (const f of found) if (!list.some((x) => x.name === f.name)) list.push(f);
    this.docs.set(docId, list);
  }

  /**
   * 문서의 한글 글꼴 표(`doc_catalog`의 `docFonts`). 그린 SVG의 이름은 rhwp가 바꿔 쓴 것(신명 중명조→HY신명조)이나 수식의
   * 정해 둔 글꼴일 수 있다. 그릴 때의 이름으로 찾아 문서에 적힌 이름으로 말하고, 표에 없는 것은 말하지 않는다.
   */
  docFonts(docId: string, fonts: readonly DocFont[]): void {
    this.names.set(docId, fonts);
  }

  /** 그린 쪽에서 찾은 없는 글꼴 수(거르기 전). */
  count(docId: string): number {
    return this.docs.get(docId)?.length ?? 0;
  }

  list(docId: string): readonly Substitute[] {
    const fonts = this.names.get(docId) ?? [];
    return (this.docs.get(docId) ?? []).flatMap(({ name, shown }) => fonts.filter((f) => f.drawn === name).map((f) => ({ name: f.name, shown })));
  }
}

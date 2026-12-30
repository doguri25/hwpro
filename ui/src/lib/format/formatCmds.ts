// 모양 명령의 내용: 명령 표(이름·인자 안내·단축키·지금 값)와 명령 글·단축키를 `EditCmd`로 만드는 계산.
// 틀(걸러 내기·목록)은 chrome/commandList가 맡고, 여기는 항목 배열만 만든다. 화면 글귀는 `formatText`.
import { unknownCommandText } from '../picture/pictureText';
import {
  LINE_PCT_MAX,
  NO_SHADE,
  RATIO_MAX,
  RATIO_MIN,
  SIZE_MAX_HU,
  SIZE_MIN_HU,
  SPACING_MAX,
  SPACING_MIN,
  type Align,
  type CharProps,
  type DocCatalog,
  type EditCmd,
  type FormatState,
  type LineSpacing,
  type ParaProps,
  type TextPos,
} from '../protocol';
import type { CommandItem } from '../chrome/commandList';
import { FORMAT_TEXT, announceText, marginRangeText } from './formatText';
import type { FormatAction } from './shortcuts';
import { fontRows, type FontShown } from '../fonts/sample';
import {
  COLOR_NAMES,
  NO_SHADE_NAME,
  SHADES,
  colorName,
  parseColor,
  parseIndentHu,
  parseLevel,
  parseLineSpacing,
  parseMarginHu,
  parsePercent,
  parseShade,
  parseSizeHu,
  parseSwitch,
  ptText,
  shadeName,
} from './units';

/** 지금 고른 범위(끝이 앞서지 않게 정렬된 것). 앵커·포커스가 같으면 커서다. */
export interface FormatSel {
  start: TextPos;
  end: TextPos;
  /** 고른 칸이다: 글이 없어 처음과 끝이 같아도 커서가 아니다. */
  cell?: true;
}

/**
 * 만든 결과. `say`는 읽어 주기(aria-live) 글이다.
 * `same`은 보냈는데 문서가 바뀌지 않았을 때 대신 읽을 글이다. `own`이면 고른 범위가 아니라 명령에 적은 범위에 입힌다.
 * `pending`은 선택이 없는 글자 명령: 보내지 않고 "다음 글 모양"으로 쌓는다(T15).
 */
export type BuildResult = { cmd: EditCmd; say: string; same?: string; own?: true } | { pending: CharProps; say: string } | { error: string };

/** 줄 차례의 범위와 지금 값(물을 때만 묻는다)으로 명령을 만드는 일. */
export type FormatBuilder = (sel: FormatSel, now: () => Promise<FormatState | null>) => Promise<BuildResult | null>;

export interface FormatCmdDef {
  /** 앞의 `/` 없는 이름. */
  name: string;
  /** 인자 안내. 있으면 인자가 필요한 명령이다(없는 명령은 고르면 바로 실행). */
  guide?: string;
  /** Win/Linux 단축키 표시(mac은 Ctrl→Cmd, Alt→Option). */
  keys?: string;
}

/** 명령 표(목록에 보이는 순서). `/그림`은 M3c 명령이라 여기 없다. */
export const FORMAT_COMMANDS: readonly FormatCmdDef[] = [
  { name: '굵게', keys: 'Ctrl+B' },
  { name: '기울임', keys: 'Ctrl+I' },
  { name: '밑줄', keys: 'Ctrl+U' },
  { name: '취소선', keys: 'Ctrl+Shift+X' },
  { name: '크기', guide: '1~4096pt', keys: 'Alt+Shift+E·R' },
  { name: '글꼴', guide: '이름' },
  { name: '색', guide: '이름 또는 #rrggbb' },
  { name: '형광펜', guide: '이름 또는 #rrggbb, 없음' },
  { name: '자간', guide: '−50~50%', keys: 'Alt+Shift+W·N' },
  { name: '장평', guide: '50~200%', keys: 'Alt+Shift+K·J' },
  { name: '왼쪽', keys: 'Ctrl+Shift+L' },
  { name: '가운데', keys: 'Ctrl+Shift+C' },
  { name: '오른쪽', keys: 'Ctrl+Shift+R' },
  { name: '양쪽', keys: 'Ctrl+Shift+M' },
  { name: '배분' },
  { name: '나눔' },
  { name: '줄간격', guide: '0~500% 또는 20pt', keys: 'Alt+Shift+Z·A' },
  { name: '들여쓰기', guide: 'pt, 음수는 내어쓰기' },
  { name: '왼여백', guide: '0~200pt' },
  { name: '오른여백', guide: '0~200pt' },
  { name: '문단위', guide: '0~200pt' },
  { name: '문단아래', guide: '0~200pt' },
  { name: '글머리표' },
  { name: '번호' },
  { name: '수준', guide: '1~7' },
  { name: '스타일', guide: '이름', keys: 'F6' },
];

const NAMES = new Set(FORMAT_COMMANDS.map((c) => c.name));
/** 글자 모양 명령(문단 모양이 아닌 것). */
const LETTERS = new Set(['굵게', '기울임', '밑줄', '취소선', '크기', '글꼴', '색', '형광펜', '자간', '장평']);
export const isLetterCmdName = (name: string): boolean => LETTERS.has(name);
export const isFormatCmdName = (name: string): boolean => NAMES.has(name);

const TOGGLE_LABEL = { 굵게: 'bold', 기울임: 'italic', 밑줄: 'underline', 취소선: 'strike' } as const;
type ToggleKey = (typeof TOGGLE_LABEL)[keyof typeof TOGGLE_LABEL];
const TOGGLE_NAME: Record<ToggleKey, string> = { bold: '굵게', italic: '기울임', underline: '밑줄', strike: '취소선' };
/** 켜짐·꺼짐·섞임(null). 마크다운의 취소선은 답의 `strike`가 말한다. */
const flagOf = (state: FormatState | null, key: ToggleKey) => (key === 'strike' ? state?.strike : undefined) ?? state?.chars[key];

const ALIGN_BY_NAME: Record<string, Align> = {
  왼쪽: 'left', 가운데: 'center', 오른쪽: 'right', 양쪽: 'justify', 배분: 'distribute', 나눔: 'split',
};
const NAME_BY_ALIGN: Record<Align, string> = {
  left: '왼쪽', center: '가운데', right: '오른쪽', justify: '양쪽', distribute: '배분', split: '나눔',
};

type MarginKey = 'marginLeft' | 'marginRight' | 'spaceBefore' | 'spaceAfter';
const MARGINS: Record<string, { key: MarginKey; label: string }> = {
  왼여백: { key: 'marginLeft', label: '왼쪽 여백' },
  오른여백: { key: 'marginRight', label: '오른쪽 여백' },
  문단위: { key: 'spaceBefore', label: '문단 위 간격' },
  문단아래: { key: 'spaceAfter', label: '문단 아래 간격' },
};

/** 줄 간격을 알 수 없는 문단에서 단계 명령을 시작하는 값(한글 기본). */
const LINE_DEFAULT_PCT = 160;
const LINE_STEP_PCT = 10;
const LINE_STEP_HU = 100;

export const isEmptySel = (sel: FormatSel): boolean =>
  !sel.cell &&
  sel.start.section === sel.end.section &&
  sel.start.para === sel.end.para &&
  sel.start.offset === sel.end.offset &&
  JSON.stringify(sel.start.cell) === JSON.stringify(sel.end.cell);

const chars = (sel: FormatSel, props: CharProps, say: string): BuildResult =>
  isEmptySel(sel)
    ? { pending: props, say }
    : { cmd: { kind: 'FormatChars', start: sel.start, end: sel.end, props }, say };
const paras = (sel: FormatSel, props: ParaProps, say: string): BuildResult => ({
  cmd: { kind: 'FormatParas', start: sel.start, end: sel.end, props },
  say,
});

/** 정확히 같은 이름이 먼저, 없으면 대소문자·공백을 무시하고 하나만 맞을 때. */
function matchName<T>(list: readonly T[], nameOf: (t: T) => string, arg: string): T | null {
  const a = arg.trim();
  const exact = list.find((t) => nameOf(t) === a);
  if (exact !== undefined) return exact;
  const norm = (s: string) => s.replace(/\s+/g, '').toLowerCase();
  const hits = list.filter((t) => norm(nameOf(t)) === norm(a));
  return a !== '' && hits.length === 1 ? hits[0] : null;
}

const err = (error: string): BuildResult => ({ error });
const pctText = (v: number) => `${v}%`;
const lineText = (v: LineSpacing) => (v.kind === 'percent' ? pctText(v.value) : ptText(v.value));

/** 이름과 인자로 명령을 만든다. 범위·이름 검사는 여기서 하고 문구는 `formatText` 그대로다. */
export function buildCmd(
  name: string,
  arg: string,
  sel: FormatSel,
  state: FormatState | null,
  catalog: DocCatalog | null,
): BuildResult {
  const a = arg.trim();
  if (name in TOGGLE_LABEL) {
    const key = TOGGLE_LABEL[name as keyof typeof TOGGLE_LABEL];
    const want = parseSwitch(a);
    if (want === null) return err(FORMAT_TEXT.switchUnreadable);
    const on = want ?? flagOf(state, key) !== true; // 범위 전체가 켜져 있을 때만 끈다. 섞이면 켠다.
    return chars(sel, { [key]: on }, announceText.toggle(name, on));
  }
  if (name in ALIGN_BY_NAME) {
    const align = ALIGN_BY_NAME[name];
    return paras(sel, { align }, announceText.align(align));
  }
  if (name in MARGINS) {
    const { key, label } = MARGINS[name];
    const v = parseMarginHu(a);
    return v === null ? err(marginRangeText(label)) : paras(sel, { [key]: v }, `${label} ${ptText(v)}`);
  }
  switch (name) {
    case '크기': {
      const v = parseSizeHu(a);
      return v === null ? err(FORMAT_TEXT.sizeRange) : chars(sel, { size: v }, announceText.size(v));
    }
    case '글꼴': {
      if (a === '') return err(FORMAT_TEXT.fontNotFound);
      if (catalog === null) return chars(sel, { font: a }, announceText.value('글꼴', a)); // 이름 확인은 백엔드가 한다
      const f = matchName(catalog.fonts, (x) => x, a);
      return f === null ? err(FORMAT_TEXT.fontNotFound) : chars(sel, { font: f }, announceText.value('글꼴', f));
    }
    case '색': {
      const hex = parseColor(a);
      return hex === null
        ? err(FORMAT_TEXT.colorUnreadable)
        : chars(sel, { color: hex }, announceText.value('색', colorName(hex) ?? hex));
    }
    case '형광펜': {
      const shade = parseShade(a);
      if (shade === null) return err(FORMAT_TEXT.shadeUnreadable);
      const say = announceText.shade(shadeName(shade));
      if (shade !== NO_SHADE) return chars(sel, { shade }, say);
      // 한컴에서 칠한 형광펜은 글자 모양이 아니라 지워지지 않는다.
      const left = state?.penMark ? FORMAT_TEXT.penMark : null;
      const erase = (start: TextPos, end: TextPos): BuildResult => ({
        cmd: { kind: 'FormatChars', start, end, props: { shade } }, say: left ? `${say} ${left}` : say, same: left ?? FORMAT_TEXT.noShade,
      });
      if (!isEmptySel(sel)) return erase(sel.start, sel.end);
      // 커서만 있다: 칠한 글 안이면 그 이어진 칠을 지우고, 가장자리나 쌓아 둔 형광펜이면 다음에 칠 글만 칠하지 않는다.
      const run = state?.shadeRun;
      if (run) return { ...erase({ ...sel.start, offset: run[0] }, { ...sel.start, offset: run[1] }), own: true };
      if (state?.chars.shade !== NO_SHADE) return { pending: { shade }, say: left ?? FORMAT_TEXT.shadeOffNext };
      return err(left ?? FORMAT_TEXT.noShadeHere);
    }
    case '자간': {
      const v = parsePercent(a, SPACING_MIN, SPACING_MAX);
      return v === null ? err(FORMAT_TEXT.spacingRange) : chars(sel, { spacing: v }, announceText.value('자간', pctText(v)));
    }
    case '장평': {
      const v = parsePercent(a, RATIO_MIN, RATIO_MAX);
      return v === null ? err(FORMAT_TEXT.ratioRange) : chars(sel, { ratio: v }, announceText.value('장평', pctText(v)));
    }
    case '줄간격': {
      const v = parseLineSpacing(a);
      return v === null ? err(FORMAT_TEXT.linePctRange) : paras(sel, { lineSpacing: v }, announceText.value('줄 간격', lineText(v)));
    }
    case '들여쓰기': {
      const v = parseIndentHu(a);
      return v === null ? err(FORMAT_TEXT.indentRange) : paras(sel, { indent: v }, announceText.value('들여쓰기', ptText(v)));
    }
    case '글머리표':
    case '번호': {
      const bullet = name === '글머리표';
      const want = parseSwitch(a);
      if (want === null) return err(FORMAT_TEXT.switchUnreadable);
      const on = want ?? state?.paras.head !== (bullet ? 'bullet' : 'number'); // 걸친 문단이 모두 켜져 있을 때만 끈다
      if (!on) return paras(sel, { head: { kind: 'off' } }, announceText.toggle(name, false));
      const id = bullet ? catalog?.bullet : catalog?.numbering;
      if (id === null || id === undefined) return err(bullet ? FORMAT_TEXT.noBullet : FORMAT_TEXT.noNumbering);
      return paras(sel, { head: { kind: bullet ? 'bullet' : 'number', value: id } }, announceText.toggle(name, true));
    }
    case '수준': {
      const v = parseLevel(a);
      return v === null ? err(FORMAT_TEXT.levelRange) : paras(sel, { head: { kind: 'level', value: v - 1 } }, announceText.value('수준', String(v)));
    }
    case '스타일': {
      const s = catalog === null || a === '' ? null : matchName(catalog.styles, (x) => x.name, a);
      if (s === null) return err(FORMAT_TEXT.styleNotFound);
      // 스타일은 커서만 있어도 그 문단에 입힌다(다음 글 모양이 아니다).
      return { cmd: { kind: 'ApplyStyle', start: sel.start, end: sel.end, style: s.id }, say: announceText.style(s.name) };
    }
  }
  return err(unknownCommandText(name));
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/**
 * 단계 명령(`by`는 단축키 표의 값: 크기 ±100, 자간·장평 ±1, 줄 간격 ±1)을 실제 값으로 바꾼다.
 * 범위의 첫 글자·첫 문단 값에서 한 칸 옮겨 범위 전체에 입히고, 끝에서는 멈춘다(알리지 않는다).
 * 줄 간격은 퍼센트면 10%p, 고정이면 1pt다. 지금 값을 아직 모르면 null.
 */
export function stepCmd(
  key: 'size' | 'spacing' | 'ratio' | 'line',
  by: number,
  sel: FormatSel,
  state: FormatState | null,
): BuildResult | null {
  if (state === null) return null;
  const dir = by < 0 ? -1 : 1;
  switch (key) {
    case 'size': {
      const v = clamp(state.charsFirst.size + by, SIZE_MIN_HU, SIZE_MAX_HU);
      return chars(sel, { size: v }, announceText.size(v));
    }
    case 'spacing': {
      const v = clamp(state.charsFirst.spacing + by, SPACING_MIN, SPACING_MAX);
      return chars(sel, { spacing: v }, announceText.value('자간', pctText(v)));
    }
    case 'ratio': {
      const v = clamp(state.charsFirst.ratio + by, RATIO_MIN, RATIO_MAX);
      return chars(sel, { ratio: v }, announceText.value('장평', pctText(v)));
    }
    case 'line': {
      const cur = state.parasFirst.lineSpacing;
      const base: LineSpacing = cur.kind === 'other' ? { kind: 'percent', value: LINE_DEFAULT_PCT } : cur;
      const next: LineSpacing =
        base.kind === 'percent'
          ? { kind: 'percent', value: clamp(base.value + dir * LINE_STEP_PCT, 0, LINE_PCT_MAX) }
          : { kind: 'fixed', value: clamp(base.value + dir * LINE_STEP_HU, 0, SIZE_MAX_HU) };
      return paras(sel, { lineSpacing: next }, announceText.value('줄 간격', lineText(next)));
    }
  }
}

/** 단축키가 뜻하는 명령의 이름. 도구나 막대를 여는 글쇠는 빈 글. */
export function actionName(action: FormatAction): string {
  switch (action.t) {
    case 'toggle':
      return TOGGLE_NAME[action.key];
    case 'step':
      return { size: '크기', spacing: '자간', ratio: '장평', line: '줄간격' }[action.key];
    case 'align':
      return NAME_BY_ALIGN[action.value];
    default:
      return '';
  }
}

/**
 * 단축키 동작(`formatKey`의 결과)을 명령으로. 켜고 끄기·단계·정렬만 여기서 만든다.
 * `tool`(글자 도구로 들어가기)과 `bar`(막대에 글 넣기)는 화면을 잇는 쪽이 하므로 null.
 */
export function actionCmd(
  action: FormatAction,
  sel: FormatSel,
  state: FormatState | null,
  catalog: DocCatalog | null,
): BuildResult | null {
  switch (action.t) {
    case 'toggle':
      return buildCmd(TOGGLE_NAME[action.key], '', sel, state, catalog);
    case 'step':
      return stepCmd(action.key, action.by, sel, state);
    case 'align':
      return buildCmd(NAME_BY_ALIGN[action.value], '', sel, state, catalog);
    default:
      return null;
  }
}

// ---- 명령 목록 항목 ----

const ON = '켬';
const OFF = '끔';

const keyLabel = (win: string, mac: boolean): string =>
  mac ? win.replace(/^Ctrl/, 'Cmd').replace(/\bAlt\b/, 'Option') : win;

function colorLabel(hex: string): string {
  return colorName(hex) ?? hex.toLowerCase();
}

/** 지금 값 글. 없으면 undefined(줄에 값을 보이지 않는다). 섞이면 `여러 값`. */
function valueText(name: string, state: FormatState | null, catalog: DocCatalog | null): string | undefined {
  if (state === null) return undefined;
  const c = state.chars;
  const p = state.paras;
  const mixed = FORMAT_TEXT.mixed;
  const flag = (v: boolean | null) => (v === null ? mixed : v ? ON : OFF);
  if (name in TOGGLE_LABEL) return flag(flagOf(state, TOGGLE_LABEL[name as keyof typeof TOGGLE_LABEL]) ?? null);
  if (name in ALIGN_BY_NAME) return p.align === ALIGN_BY_NAME[name] ? ON : undefined;
  if (name in MARGINS) {
    const v = p[MARGINS[name].key];
    return v === null ? mixed : ptText(v);
  }
  switch (name) {
    case '크기': return c.size === null ? mixed : ptText(c.size);
    case '글꼴': return c.font ?? mixed;
    case '색': return c.color === null ? mixed : colorLabel(c.color);
    case '형광펜': return c.shade === null ? mixed : c.shade === NO_SHADE && state.penMark ? FORMAT_TEXT.penMarkNow : shadeName(c.shade);
    case '자간': return c.spacing === null ? mixed : pctText(c.spacing);
    case '장평': return c.ratio === null ? mixed : pctText(c.ratio);
    case '줄간격':
      if (p.lineSpacing === null) return mixed;
      return p.lineSpacing.kind === 'other' ? undefined : lineText(p.lineSpacing);
    case '들여쓰기': return p.indent === null ? mixed : ptText(p.indent);
    case '글머리표': return p.head === null ? mixed : p.head === 'bullet' ? ON : OFF;
    case '번호': return p.head === null ? mixed : p.head === 'number' ? ON : OFF;
    case '수준':
      if (p.level === null || p.head === null) return mixed;
      return p.head === 'none' ? undefined : String(p.level + 1); // 핵심부 수준은 0부터, 화면은 1부터
    case '스타일': {
      if (state.style === null) return mixed;
      return catalog?.styles.find((s) => s.id === state.style)?.name;
    }
  }
  return undefined;
}

/** 이름 뒤에 빈칸까지 쳐서 후보 줄을 보이는 명령. */
export const CANDIDATES = /^\s*\/?\s*(글꼴|색|형광펜|스타일)\s/;

/**
 * 막대 글(`query`, 앞의 `/` 있어도 됨)에 맞는 항목 전체. 걸러 내기는 `CommandList`가 같은 `query`로 한다.
 * - 보통: 명령 줄(`name`에 `/` 없음). 한 줄은 이름 · 인자 안내(`hint`) · 단축키(`keys`) · 지금 값(`value`)이다.
 * - `/글꼴 `·`/색 `·`/형광펜 `·`/스타일 ` 까지 치면 후보 줄(`name`은 `글꼴 맑은 고딕`처럼 명령 글 그대로라 같은 `query`로 걸러진다).
 *   카탈로그가 아직 없으면 후보가 없다(형광펜은 늘 같은 색이라 기다리지 않는다).
 * 편집할 수 없는 범위(`state.locked`)면 모든 줄이, 스타일만 입힐 수 없는 범위(`state.noStyle`)면 스타일 줄과 그 후보가 꺼진다.
 */
export function commandItems(
  state: FormatState | null,
  catalog: DocCatalog | null,
  query: string,
  opts: { mac?: boolean; fonts?: FontShown } = {},
): CommandItem[] {
  const mac = opts.mac ?? false;
  const shut = (name: string) => state?.locked === true || (name === '스타일' && state?.noStyle === true);
  const cand = CANDIDATES.exec(query);
  if (cand) {
    const name = cand[1];
    const row = (arg: string, now: boolean): CommandItem => ({
      id: `arg:${name}:${arg}`, name: `${name} ${arg}`, value: now ? ON : undefined, disabled: shut(name) || undefined,
    });
    if (name === '형광펜') {
      const pen = state?.penMark && state.chars.shade === NO_SHADE ? null : state?.chars.shade;
      return [...SHADES.map((c) => c.name), NO_SHADE_NAME].map((n) => row(n, pen != null && shadeName(pen) === n));
    }
    if (catalog === null) return [];
    if (name === '글꼴') return fontRows(catalog, opts.fonts).map(({ font, sample, hint }) => ({ ...row(font, state?.chars.font === font), label: font, font: sample, hint }));
    if (name === '스타일') return catalog.styles.map((s) => row(s.name, state?.style === s.id));
    const seen = new Set<string>();
    const out: CommandItem[] = [];
    const now = state?.chars.color?.toLowerCase() ?? null;
    for (const hex of [...COLOR_NAMES.map((c) => c.hex), ...catalog.colors.map((h) => h.toLowerCase())]) {
      if (seen.has(hex)) continue;
      seen.add(hex);
      out.push(row(colorLabel(hex), now === hex));
    }
    return out;
  }
  return FORMAT_COMMANDS.map((d) => {
    let disabled = shut(d.name);
    // 글머리표·번호 모양이 문서에 없으면 켤 수 없다(이미 켜져 있어 끄는 길은 막지 않는다).
    if (d.name === '글머리표' && catalog?.bullet === null && state?.paras.head !== 'bullet') disabled = true;
    if (d.name === '번호' && catalog?.numbering === null && state?.paras.head !== 'number') disabled = true;
    return {
      id: `cmd:${d.name}`,
      name: d.name,
      hint: d.guide,
      keys: d.keys === undefined ? undefined : keyLabel(d.keys, mac),
      value: valueText(d.name, state, catalog),
      disabled: disabled || undefined,
    };
  });
}

/**
 * 목록에서 고른 줄이 할 일. 인자가 필요 없는 명령과 후보는 `run`(→ `buildCmd`), 인자를 쳐야 하는 명령은
 * 막대에 `/이름 `을 채우라는 `fill`이다. 모양 명령 줄이 아니면 null(그림 줄 등은 부르는 쪽 몫).
 */
export function pickItem(item: CommandItem): { run: { name: string; arg: string } } | { fill: string } | null {
  if (item.id.startsWith('arg:')) {
    const rest = item.id.slice(4);
    const i = rest.indexOf(':');
    return { run: { name: rest.slice(0, i), arg: rest.slice(i + 1) } };
  }
  if (item.id.startsWith('cmd:')) {
    const name = item.id.slice(4);
    const def = FORMAT_COMMANDS.find((d) => d.name === name);
    if (!def) return null;
    return def.guide === undefined ? { run: { name, arg: '' } } : { fill: `/${name} ` };
  }
  return null;
}


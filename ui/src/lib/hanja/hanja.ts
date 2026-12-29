// 한자 바꾸기(`/한자`, F9): 고른 글이나 커서가 닿은 낱말의 소리로 한자를 찾아 막대 목록의 줄로 만든다.
// 낱말표(`hanja.txt`, `scripts/hanja.mjs`가 만든다)는 처음 쓸 때 한 번 읽는다. 문서는 고치지 않는다.
import type { CommandItem } from '../chrome/commandList';
import { readStored, writeStored } from '../storage';
import { HANJA_TEXT } from './hanjaText';

export interface Hanja {
  hanja: string;
  /** 뜻과 소리("집 가"). 낱말이면 글자마다의 것을 잇는다. */
  hint: string;
}

/** 넣는 꼴: 한자만, 한글(한자). */
export type HanjaForm = 'only' | 'paren';

export class HanjaTable {
  /** 줄의 앞을 찾으려고 맨 앞에도 줄 나눔을 둔다. */
  constructor(private readonly text: string) {}

  private row(sound: string): string[] {
    const at = this.text.indexOf(`\n${sound} `);
    if (at < 0) return [];
    const from = at + sound.length + 2;
    return this.text.slice(from, this.text.indexOf('\n', from)).split(' ');
  }

  has(sound: string): boolean {
    return sound !== '' && this.text.includes(`\n${sound} `);
  }

  /** 그 글자가 처음 나온 줄의 소리와 뜻. */
  private first(ch: string): { sound: string; hint: string } | null {
    const at = this.text.indexOf(` ${ch}/`);
    if (at < 0) return null;
    const line = this.text.lastIndexOf('\n', at) + 1;
    const end = /[ \n]/.exec(this.text.slice(at + ch.length + 2, at + 200))?.index ?? 0;
    return { sound: this.text.slice(line, this.text.indexOf(' ', line)), hint: this.text.slice(at + ch.length + 2, at + ch.length + 2 + end) };
  }

  /** 소리가 `sound`인 한자들. */
  find(sound: string): Hanja[] {
    const brief = (hint: string) => hint.split(',')[0].replaceAll('_', ' ');
    return this.row(sound).map((w) => {
      const [hanja, hint] = w.split('/');
      return { hanja, hint: hint === undefined ? [...hanja].map((c) => brief(this.first(c)?.hint ?? '')).join(' · ') : hint.replaceAll('_', ' ') };
    });
  }

  /** 한자로 적은 낱말의 소리. 낱말로 없으면 글자마다의 첫 소리를 잇는다. 모르는 글자가 있으면 null. */
  soundOf(hanja: string): string | null {
    const at = [`${hanja} `, `${hanja}\n`].map((w) => this.text.indexOf(` ${w}`)).filter((i) => i >= 0);
    if (at.length > 0) {
      const line = this.text.lastIndexOf('\n', Math.min(...at)) + 1;
      return this.text.slice(line, this.text.indexOf(' ', line));
    }
    const sounds = [...hanja].map((c) => this.first(c)?.sound ?? null);
    return sounds.includes(null) ? null : sounds.join('');
  }
}

let table: Promise<HanjaTable> | null = null;
export function loadHanja(): Promise<HanjaTable> {
  table ??= import('./hanja.txt?raw').then(
    (m) => new HanjaTable(`\n${m.default}`),
    (e: unknown) => {
      table = null;
      throw e;
    },
  );
  return table;
}

const HAN = /\p{Script=Han}/u;
const HANGUL = /^[가-힣]$/;
/** 한 번에 찾는 낱말의 길이(낱말표의 가장 긴 것). */
const LONGEST = 4;

/** 바꿀 글의 자리(`word` 안의 글자 순번)와 그 한자들. `sound`가 있으면 한자를 한글로 바꾸는 것이다. */
export interface HanjaPick {
  from: number;
  to: number;
  word: string;
  options: Hanja[];
  sound?: string;
}

/**
 * `word`에서 바꿀 낱말을 고른다. `caret`이 null이면 고른 글이라 통째로만 본다. 아니면 커서에 닿은 것 가운데 가장 긴 것, 없으면 커서 앞의 가까운
 * 것이다("학교는|"의 "학교"). 두 글자가 안 되면 커서 바로 앞의 한 글자까지 본다. 한자면 이어진 한자를 한글로 바꾼다. 없으면 null.
 */
export function pickWord(table: HanjaTable, word: string, caret: number | null): HanjaPick | null {
  const chars = [...word];
  if (caret === null) {
    if (chars.every((c) => HAN.test(c))) return toHangul(table, chars, 0, chars.length);
    const options = table.find(word);
    return options.length > 0 ? { from: 0, to: chars.length, word, options } : null;
  }
  const near = chars[caret - 1] !== undefined && HAN.test(chars[caret - 1]) ? caret - 1 : chars[caret] !== undefined && HAN.test(chars[caret]) ? caret : -1;
  if (near >= 0) {
    let [from, to] = [near, near + 1];
    while (from > 0 && HAN.test(chars[from - 1])) from--;
    while (to < chars.length && HAN.test(chars[to])) to++;
    return toHangul(table, chars, from, to);
  }
  const spans: { from: number; to: number; far: number }[] = [];
  for (let from = 0; from < chars.length; from++) {
    for (let to = from + 1; to <= Math.min(chars.length, from + LONGEST) && HANGUL.test(chars[to - 1]); to++) {
      const far = to < caret ? caret - to : from > caret ? from - caret + LONGEST : 0;
      // 한 글자는 커서에 닿은 것만: 조사까지 한자로 보지 않는다.
      if (to - from === 1 && far > 0) continue;
      spans.push({ from, to, far });
    }
  }
  const long = (s: { from: number; to: number }) => s.to - s.from;
  // 닿은 것이 먼저, 그 안에서 긴 것, 그다음 커서에서 끝나는 것. 한 글자는 맨 뒤다.
  spans.sort((a, b) => Number(long(a) === 1) - Number(long(b) === 1) || a.far - b.far || long(b) - long(a) || Math.abs(a.to - caret) - Math.abs(b.to - caret) || a.from - b.from);
  for (const { from, to } of spans) {
    const text = chars.slice(from, to).join('');
    if (table.has(text)) return { from, to, word: text, options: table.find(text) };
  }
  return null;
}

function toHangul(table: HanjaTable, chars: string[], from: number, to: number): HanjaPick | null {
  const word = chars.slice(from, to).join('');
  const sound = table.soundOf(word);
  return sound === null ? null : { from, to, word, options: [], sound };
}

const FORM_KEY = 'bitgeul.hanja.form';
const lastForm = (): HanjaForm => (readStored(FORM_KEY) === 'paren' ? 'paren' : 'only');
export const rememberForm = (f: HanjaForm): void => writeStored(FORM_KEY, f);

/** 줄 하나가 넣는 글. */
export interface HanjaRow {
  text: string;
  form: HanjaForm | null;
  item: CommandItem;
}

/** 막대 목록의 줄. `query`는 뜻이나 소리의 낱말들("집", "괄호 값")로 거른다. 지난번에 고른 꼴이 앞에 온다. */
export function hanjaRows(pick: HanjaPick, query: string): HanjaRow[] {
  const always = true;
  if (pick.sound !== undefined) return [{ text: pick.sound, form: null, item: { id: 'hanja:sound', name: pick.sound, label: pick.sound, hint: HANJA_TEXT.toHangul(pick.word), always } }];
  const words = query.trim().split(/\s+/).filter((w) => w !== '');
  const forms: HanjaForm[] = lastForm() === 'paren' ? ['paren', 'only'] : ['only', 'paren'];
  return forms.flatMap((form) =>
    pick.options.flatMap(({ hanja, hint }, i) => {
      const text = form === 'only' ? hanja : `${pick.word}(${hanja})`;
      const about = form === 'only' ? hint : `${HANJA_TEXT.paren} · ${hint}`;
      if (!words.every((w) => about.includes(w) || text.includes(w))) return [];
      return [{ text, form, item: { id: `hanja:${form}:${i}`, name: text, label: text, hint: about, always } }];
    }),
  );
}

// `/링크`와 `/책갈피`의 인자 읽기와 명령 목록의 줄. 여는 주소인지는 핵심부가 가른다: 여기서는 사람이 적은 것을 주소 꼴로 바꾸기만 한다.
import type { CommandItem } from '../chrome/commandList';
import { BOOKMARK_NAME_MAX, type BookmarkItem } from '../protocol';
import { ANCHOR_TEXT, BOOKMARK_BAR, LINK_BAR } from './anchorText';

const { link: L, bookmark: B } = ANCHOR_TEXT;

/** `/링크` 뒤의 글: 아직 적지 않았다, 뗀다, 주소로 읽었다, 파일 이름이다, 주소가 아니다. */
export type LinkAsk = { kind: 'ask' } | { kind: 'off' } | { kind: 'to'; address: string } | { kind: 'file' } | { kind: 'bad' };

/** 도메인이 없는 끝 이름이라 웹 주소일 수 없다. */
const FILE = /^[^/?#:@\\]+\.(hwpx?|hwtx?|hml|cell|pdf|docx?|xls[xm]?|csv|pptx?|od[tsp]|rtf|txt|jpe?g|png|gif|bmp|svg|mp[34]|wav)$/i;
/** 번호나 날짜다(`3.1`, `2026.12.30`): 숫자로 끝나는 웹 주소의 이름은 IP 주소뿐이다. */
function isNumber(name: string): boolean {
  const parts = name.replace(/:\d+$/, '').split('.');
  return /^\d+$/.test(parts[parts.length - 1]) && !(parts.length === 4 && parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) <= 255));
}
const OFF = ['없음', '없애기', '지우기', '떼기'];

/** 적은 주소에 빠진 앞머리를 붙인다: `example.com`은 `https://`, `a@example.com`은 `mailto:`. `#이름`은 책갈피다. */
export function readLink(arg: string): LinkAsk {
  const s = arg.trim();
  if (s === '') return { kind: 'ask' };
  if (OFF.includes(s)) return { kind: 'off' };
  if (s.startsWith('#')) return s.length > 1 ? { kind: 'to', address: `#${s.slice(1).trim()}` } : { kind: 'ask' };
  if (/\s/.test(s)) return { kind: 'bad' };
  if (/^(https?:\/\/|mailto:)./i.test(s)) return { kind: 'to', address: s };
  if (/^[^@/?#:]+@[^@/?#:]+\.[^@/?#:.]+$/.test(s)) return { kind: 'to', address: `mailto:${s}` };
  const name = s.split(/[/?#]/, 1)[0];
  if (FILE.test(name)) return { kind: 'file' };
  if (isNumber(name)) return { kind: 'bad' };
  // 앞머리 없이 적은 웹 주소: 점이 든 이름과, 있으면 포트와 길.
  return /^[^\s./?#:@\\]+(\.[^\s./?#:@\\]+)+(:\d+)?([/?#].*)?$/.test(s) ? { kind: 'to', address: `https://${s}` } : { kind: 'bad' };
}

/** `/책갈피` 뒤의 글: 아직 적지 않았다, 이름이다, 지울 이름이다(비었을 수 있다). */
export type BookmarkAsk = { kind: 'ask' } | { kind: 'name'; name: string } | { kind: 'drop'; name: string };

export function readBookmark(arg: string): BookmarkAsk {
  // 붙여 넣은 글의 보이지 않는 글자는 이름에 두지 않는다.
  const s = arg.replace(/[\p{Cc}\p{Cf}]/gu, '').trim();
  if (s === '') return { kind: 'ask' };
  const drop = /^지우기(?:\s+([\s\S]*))?$/.exec(s);
  return drop ? { kind: 'drop', name: (drop[1] ?? '').trim() } : { kind: 'name', name: s };
}

export const tooLong = (name: string): boolean => [...name].length > BOOKMARK_NAME_MAX;

/** 막대의 글이 인자를 적는 데까지 왔는가. 그때 목록은 통째로 그 명령의 것이다. */
export const isAnchorBar = (raw: string): boolean => [LINK_BAR, BOOKMARK_BAR].some((b) => raw.trimStart().startsWith(b));

const has = (name: string, query: string) => name.toLowerCase().includes(query.toLowerCase());
const value = (b: BookmarkItem) => (b.page === null ? {} : { value: B.page(b.page + 1) });

/** `/링크 ` 뒤의 줄. `now`는 고른 글(커서)에 걸린 주소다. `marks`는 문서 안의 갈 곳이고, 책갈피가 없는 형식이면(`titles`) 제목이다. 주소를 적는 동안에는 줄이 없어 Enter가 적은 주소를 그대로 보낸다. */
export function linkRows(arg: string, marks: readonly BookmarkItem[], now: string | undefined, titles = false): CommandItem[] {
  const s = arg.trim();
  const always = true;
  const off: CommandItem[] = now === undefined ? [] : [{ id: 'link:off', name: L.offName, hint: L.offHint, always }];
  const to = (list: readonly BookmarkItem[]) => list.map((b): CommandItem => ({ id: `link:mark:${marks.indexOf(b)}`, name: `${L.commandName} #${b.name}`, hint: titles ? L.toTitle : L.toMark, ...value(b), always }));
  if (s === '') return [{ id: 'link:guide', name: L.guideName, hint: now === undefined ? L.guideHint : L.now(now), always }, ...off, ...to(marks)];
  if (OFF.some((o) => o.startsWith(s))) return off;
  if (!s.startsWith('#') && readLink(s).kind !== 'bad') return [];
  const query = s.replace(/^#\s*/, '');
  // 이름을 끝까지 적었으면 그것이 먼저다.
  return to(marks.filter((b) => has(b.name, query)).sort((a, b) => Number(b.name === query) - Number(a.name === query)));
}

/** `/책갈피 ` 뒤의 줄. 있는 이름이면 그 자리로 가고, 없는 이름이면 맨 앞에 새로 다는 줄이 선다. `edit`이 아니면(보기만) 가는 줄뿐이다. */
export function bookmarkRows(arg: string, marks: readonly BookmarkItem[], edit: boolean): CommandItem[] {
  const always = true;
  const ask = readBookmark(arg);
  const drops = edit ? marks.filter((b) => !b.fixed && b.at) : [];
  if (ask.kind === 'drop') {
    const named = (list: readonly BookmarkItem[]) => list.some((b) => b.name === ask.name);
    // 지울 수 없는 책갈피의 이름을 끝까지 적었다: 그 글자가 든 다른 책갈피를 지우지 않고, 적은 글이 그대로 가서 까닭을 듣는다.
    if (named(marks) && !named(drops)) return [];
    // 이름을 끝까지 적었으면 그것이 먼저다.
    return drops
      .filter((b) => has(b.name, ask.name))
      .sort((a, b) => Number(b.name === ask.name) - Number(a.name === ask.name))
      .map((b) => ({ id: `bookmark:drop:${marks.indexOf(b)}`, name: `${B.dropName} ${b.name}`, hint: B.dropHint, ...value(b), always }));
  }
  const go = (list: readonly BookmarkItem[]) =>
    list.map((b): CommandItem => ({ id: `bookmark:go:${marks.indexOf(b)}`, name: `${B.commandName} ${b.name}`, hint: B.goHint, ...value(b), ...(b.at ? {} : { disabled: true }), always }));
  if (ask.kind === 'ask') {
    return [
      ...(edit ? [{ id: 'bookmark:guide', name: B.guideName, hint: B.newHint, always }] : []),
      ...go(marks),
      ...(drops.length > 0 ? [{ id: 'bookmark:drop', name: B.dropName, hint: B.dropHint, always }] : []),
    ];
  }
  const exact = marks.filter((b) => b.name === ask.name);
  const rest = marks.filter((b) => b.name !== ask.name && has(b.name, ask.name));
  const make: CommandItem[] = exact.length === 0 && edit ? [{ id: 'bookmark:new', name: `${B.commandName} ${ask.name}`, hint: B.newHint, always }] : [];
  return [...go(exact), ...make, ...go(rest)];
}

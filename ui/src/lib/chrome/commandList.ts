// 명령 목록 틀의 계산(내용은 모른다): 걸러 내기, 화살표 이동, 놓을 자리.

/** 목록 한 줄. 내용(이름·안내·단축키·지금 값)은 부르는 쪽이 정한다. */
export interface CommandItem {
  id: string;
  name: string;
  /** 같은 명령의 다른 이름. 목록에는 `name`만 보이고, 이것을 쳐도 그 줄이 걸린다. */
  alias?: string;
  hint?: string;
  keys?: string;
  value?: string;
  disabled?: boolean;
  /** 이름(`/이름`) 대신 보일 글(기호 목록의 글자). */
  label?: string;
  /** `label`을 이 글꼴로 그린다(글꼴 목록의 견본). CSS `font-family` 값. */
  font?: string;
  /** 부르는 쪽이 이미 걸렀다: 막대 글로 다시 거르지 않고 준 차례대로 둔다. */
  always?: boolean;
}

/** 화면(뷰포트) px의 네모. `DOMRect`도 그대로 받는다. */
export interface ListRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export type ListKey = 'ArrowUp' | 'ArrowDown' | 'Home' | 'End';

/** 한 줄 높이와 위아래 안쪽 여백(px). 자리 계산과 스타일이 같은 값을 쓴다. */
export const ROW_H = 36;
export const LIST_PAD = 6;
/** 한 번에 보이는 줄 수. 넘치면 스크롤한다. */
export const MAX_ROWS = 8;

const norm = (s: string) => s.trim().replace(/^\/+/, '').trim().toLowerCase();

const namesOf = (it: CommandItem): string[] => [it.name, it.alias ?? ''].map((n) => n.toLowerCase());

/** 친 글이 그 줄의 이름(또는 다른 이름) 그대로인가. */
export const isExact = (it: CommandItem, query: string): boolean => norm(query) !== '' && namesOf(it).includes(norm(query));

/**
 * 이름 그대로가 맨 먼저, 그다음이 앞부분 맞춤, 가운데 포함. 각각 원래 차례를 지킨다.
 * 다른 이름(`alias`)도 이름과 같이 맞춘다. 앞의 `/`와 앞뒤 공백은 무시하고 대소문자는 가리지 않는다. 비면 모두. 초성 맞춤은 하지 않는다.
 */
export function filterItems(items: readonly CommandItem[], query: string): CommandItem[] {
  const q = norm(query);
  if (q === '') return [...items];
  const exact: CommandItem[] = [];
  const starts: CommandItem[] = [];
  const contains: CommandItem[] = [];
  for (const it of items) {
    const names = namesOf(it);
    if (it.always) exact.push(it);
    else if (names.includes(q)) exact.push(it);
    else if (names.some((n) => n.startsWith(q))) starts.push(it);
    else if (names.some((n) => n.includes(q))) contains.push(it);
  }
  return [...exact, ...starts, ...contains];
}

/**
 * ↑↓·Home·End로 옮길 다음 줄. `n`은 줄 수이거나 줄 배열이다(배열이면 `disabled`는 건너뛴다).
 * ↑↓는 끝에서 돌아가고, `i`가 범위 밖(-1 포함)이면 ↓는 처음, ↑는 끝에서 시작한다.
 * 갈 곳이 없으면(줄이 없거나 모두 꺼짐) -1.
 */
export function moveActive(i: number, n: number | readonly { disabled?: boolean }[], key: ListKey): number {
  const count = typeof n === 'number' ? n : n.length;
  const on = (k: number) => typeof n === 'number' || !n[k]?.disabled;
  if (count <= 0) return -1;
  if (key === 'Home') {
    for (let k = 0; k < count; k++) if (on(k)) return k;
    return -1;
  }
  if (key === 'End') {
    for (let k = count - 1; k >= 0; k--) if (on(k)) return k;
    return -1;
  }
  const step = key === 'ArrowDown' ? 1 : -1;
  const from = i >= 0 && i < count ? i : step === 1 ? -1 : count;
  for (let d = 1; d <= count; d++) {
    const k = (((from + step * d) % count) + count) % count;
    if (on(k)) return k;
  }
  return -1;
}

export interface ListPlace {
  left: number;
  top: number;
  width: number;
  /** 목록 높이. 줄이 `MAX_ROWS`를 넘거나 자리가 모자라면 줄어들고 안쪽이 스크롤한다. */
  height: number;
  side: 'above' | 'below';
}

/**
 * 막대 위에 둔다. 위에 자리가 없고 아래가 넉넉하면 아래로 뒤집는다.
 * 둘 다 모자라면 넓은 쪽에 두고 높이를 줄인다(안쪽 스크롤). 가로는 막대 너비로 하되 보이는 영역 안으로 자른다.
 * 줄이 없으면 높이 0. `barRect`·`view`는 같은 좌표계(화면 px).
 */
export function placeList(barRect: ListRect, view: ListRect, rows: number, gap = 8): ListPlace {
  const width = Math.max(0, Math.min(barRect.width, view.width));
  const left = Math.max(view.left, Math.min(barRect.left, view.left + view.width - width));
  const visible = Math.min(Math.max(0, Math.floor(rows)), MAX_ROWS);
  const want = visible === 0 ? 0 : visible * ROW_H + LIST_PAD * 2;
  const spaceAbove = barRect.top - view.top - gap;
  const spaceBelow = view.top + view.height - (barRect.top + barRect.height) - gap;
  const below = (h: number): ListPlace => ({ left, width, height: h, top: barRect.top + barRect.height + gap, side: 'below' });
  const above = (h: number): ListPlace => ({ left, width, height: h, top: barRect.top - gap - h, side: 'above' });
  if (want <= spaceAbove) return above(want);
  if (want <= spaceBelow) return below(want);
  // 어느 쪽에도 다 안 들어간다: 넓은 쪽에 줄이되, 줄이 하나는 보이게 한다.
  const minH = ROW_H + LIST_PAD * 2;
  const useAbove = spaceAbove >= spaceBelow;
  const room = Math.max(useAbove ? spaceAbove : spaceBelow, 0);
  const h = Math.min(want, Math.max(room, minH));
  return useAbove ? above(h) : below(h);
}

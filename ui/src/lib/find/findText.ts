// 찾기·바꾸기 화면 글귀. 계획서 "글귀" 표의 글자 그대로.
import type { FindMatch, FindOptions, SelRect } from '../protocol';

const num = (n: number) => n.toLocaleString('en-US');

/** 막대 오른쪽 차례 글: '3 / 12', '없음', '…', ''. `current`는 0부터이고, 찾은 곳 사이에 서 있으면 -1이다('12곳'). */
export function countText(current: number, total: number, state: 'idle' | 'searching' | 'ready'): string {
  if (state === 'idle') return '';
  if (state === 'searching') return '…';
  if (total <= 0) return '없음';
  if (current < 0) return `${num(total)}곳`;
  return `${num(current + 1)} / ${num(total)}`;
}

/** 찾은 곳이 든 그릇의 이름. 막대와 알림에 이 차례로 적는다. */
const PLACE_NAMES = { body: '본문', header: '머리말', footer: '꼬리말', footnote: '각주', endnote: '미주', textBox: '글상자', caption: '캡션' } as const;
type Place = keyof typeof PLACE_NAMES;

/** 찾은 곳들을 센 것. */
export interface FindTally {
  /** 그릇마다의 수(있는 것만). */
  places: { place: Place; count: number }[];
  /** 지금 화면에 없는 쪽의 것(어느 쪽인지 모르는 것과 `hidden`은 뺀다). */
  away: number;
  /** 화면 밖까지 이어지는 표나 문단 안에 있고 네모를 몰라, 다른 쪽일 수 있는 것. */
  unsure: number;
  /** 어느 쪽에도 그려지지 않는 것. */
  hidden: number;
  locked: number;
}

/** 쪽마다 그려지는 것인가. */
export const onEveryPage = (m: FindMatch): boolean => m.zone === 'header' || m.zone === 'footer';

/**
 * `view`는 지금 보이는 쪽(처음과 끝, 0부터), `rects`는 아는 네모. 찾은 것의 쪽은 그것이 든 표나 문단의 처음과 끝이라, 여러 쪽에 걸치면
 * 네모가 놓인 쪽을 본다.
 */
export function tallyOf(matches: readonly FindMatch[], view: readonly [number, number] | null, rects?: (i: number) => SelRect[] | undefined): FindTally {
  const where = (m: FindMatch, i: number): 'away' | 'unsure' | null => {
    if (!view || m.page === null || m.lastPage === null) return null;
    const out = (a: number, b: number) => b < view[0] || a > view[1];
    if (out(m.page, m.lastPage)) return 'away';
    if (onEveryPage(m) || (m.page >= view[0] && m.lastPage <= view[1])) return null;
    const known = rects?.(i);
    if (!known || known.length === 0) return 'unsure';
    return known.every((r) => out(r.page, r.page)) ? 'away' : null;
  };
  const places = matches.map(where);
  const count = (f: (m: FindMatch) => boolean) => matches.filter(f).length;
  return {
    places: (Object.keys(PLACE_NAMES) as Place[]).map((place) => ({ place, count: count((m) => (m.zone ?? 'body') === place) })).filter((p) => p.count > 0),
    away: places.filter((p) => p === 'away').length,
    unsure: places.filter((p) => p === 'unsure').length,
    hidden: count((m) => m.hidden === true),
    locked: count((m) => m.locked),
  };
}

const onlyBody = (t: FindTally): boolean => t.places.every((p) => p.place === 'body');
const placeList = (places: FindTally['places'], by: string): string => places.map((p) => `${PLACE_NAMES[p.place]} ${num(p.count)}곳`).join(by);

/** 지금 차례의 그릇 이름. 본문이면 빈 글. */
export function placeText(m: FindMatch | undefined): string {
  return m?.zone ? (m.hidden ? `안 보이는 ${PLACE_NAMES[m.zone]}` : PLACE_NAMES[m.zone]) : '';
}

/** 막대에서 알아듣지 못한 말(긴 것은 앞부분만). */
const stray = (rest: string): string => {
  const chars = [...rest];
  return chars.length > 30 ? `${chars.slice(0, 30).join('')}…` : rest;
};
export const unreadText = (rest: string): string => (rest === '' ? '' : `알아듣지 못한 말: ${stray(rest)}`);

/** 막대 아래의 작은 글줄: 알아듣지 못한 말, 켠 찾는 법, 그릇마다의 수, 화면에 없는 것과 잠긴 것의 수. 말할 것이 없으면 빈 글. */
export function whereText(t: FindTally, options: FindOptions, shown: number, total: number, rest = ''): string {
  return [
    unreadText(rest),
    options.ignoreSpace && '띄어쓰기 무시',
    options.matchCase && '대소문자 가림',
    options.wholeWord && '온 낱말',
    !onlyBody(t) && placeList(t.places, ' · '),
    t.away > 0 && `다른 쪽 ${num(t.away)}곳${t.unsure > 0 ? ' 이상' : ''}`,
    t.hidden > 0 && `안 보이는 ${num(t.hidden)}곳`,
    t.locked > 0 && `잠긴 ${num(t.locked)}곳`,
    total > shown && `앞 ${num(shown)}곳만 표시`,
  ].filter(Boolean).join(' · ');
}

/** 화면 읽기(aria-live)용 글. `stepped`면 차례를 옮긴 것이고 `at`은 지금 곳이다. */
export function liveText(current: number, total: number, stepped: boolean, tally?: FindTally, at?: FindMatch): string {
  if (total <= 0) return '찾은 곳이 없습니다.';
  const place = placeText(at);
  if (stepped && current >= 0) return `${num(current + 1)}번째${place && `, ${place}`}, 모두 ${num(total)}곳`;
  if (!tally) return `${num(total)}곳을 찾았습니다.`;
  const more = [!onlyBody(tally) && placeList(tally.places, ', '), tally.hidden > 0 && `안 보이는 ${num(tally.hidden)}곳`, tally.locked > 0 && `잠긴 ${num(tally.locked)}곳`].filter(Boolean).join(', ');
  // 많으면 앞의 것만 받는다. 센 것은 받은 것뿐이다.
  const got = tally.places.reduce((sum, p) => sum + p.count, 0);
  const front = got < total ? `앞 ${num(got)}곳` : '';
  const rest = more ? [front && `${front} 가운데`, `${more}.`].filter(Boolean).join(' ') : front && `${front}만 표시합니다.`;
  return `${num(total)}곳을 찾았습니다.${rest && ` ${rest}`}`;
}

/** 잠겨서 바꾸지 못한 곳(없으면 빈 글). */
export const lockedKept = (k: number) => (k > 0 ? `잠긴 ${num(k)}곳은 그대로입니다.` : '');

/** 이미 바꿀 말과 같아 두는 곳(없으면 빈 글). */
export const sameKept = (k: number) => (k > 0 ? `이미 같은 ${num(k)}곳은 그대로입니다.` : '');

/** 되돌리기 기록에서 사라진 앞의 고침(없으면 빈 글). */
export const forgotText = (k: number) => (k > 0 ? `앞의 고침 ${num(k)}번은 이제 되돌릴 수 없습니다.` : '');

/** 문서가 고쳐지며 자리를 잃은 뺀 곳(없으면 빈 글). */
export const freedText = (k: number) => (k > 0 ? `빼 둔 ${num(k)}곳이 풀렸습니다` : '');
export const freedNotice = (k: number) => `바꾸지 않았습니다. ${freedText(k)}. 확인하고 Enter를 다시 눌러 주세요.`;

/** `done`은 바꾼 곳들을 센 것이다. */
export function replacedNotice(replaced: number, done?: FindTally): string {
  const zones = done?.places.filter((p) => p.place !== 'body') ?? [];
  const unseen = !done
    ? ''
    : [
        done.away > 0 && `다른 쪽의 것이 ${num(done.away)}곳`,
        done.unsure > 0 && `다른 쪽일 수 있는 것이 ${num(done.unsure)}곳`,
        done.hidden > 0 && `어느 쪽에도 안 보이는 것이 ${num(done.hidden)}곳`,
      ].filter(Boolean).join(', ');
  return `${num(replaced)}곳을 바꿨습니다${zones.length > 0 ? `(${placeList(zones, ', ')})` : ''}.` + (unseen && ` 이 가운데 ${unseen}입니다.`);
}

export function nothingToReplaceNotice(same: number, locked: number): string {
  return [same > 0 ? '바꿀 곳이 없습니다.' : '바꿀 수 있는 곳이 없습니다.', sameKept(same), lockedKept(locked)].filter(Boolean).join(' ');
}

const WORD_GUIDE = '따옴표 뒤에 띄어쓰기 무시, 대소문자 가리기, 온 낱말을 적을 수 있습니다.';
export const unreadNotice = (rest: string): string => `바꾸지 않았습니다. 알아듣지 못한 말이 있습니다: ${stray(rest)}. ${WORD_GUIDE}`;

export const STALE_NOTICE = '문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.';

export const LEFT_NOTICE = '바꾸지 않았습니다. 바꾸기 전에 탭을 떠났습니다.';

/** 찾은 곳이 없을 때 막대 아래의 작은 글줄. */
export const NONE_HINT = '닫는 따옴표 뒤에 띄어쓰기 무시라고 적으면 빈칸을 빼고 찾습니다.';

export const FIND_GUIDE = `따옴표 안의 말을 찾습니다. Enter 다음, Shift+Enter 앞, Esc 닫기. ${WORD_GUIDE}`;
export const REPLACE_GUIDE = `둘째 따옴표의 말로 바꿉니다. 찾은 곳을 누르면 빼거나 넣습니다. Enter로 바꿉니다. ${WORD_GUIDE}`;
export const REPLACE_LABEL = '바꾸기';

// `/기호`(`/특수문자`)의 기호표: 공문에 자주 쓰는 것. 이름으로 거르고, 최근 쓴 것이 앞에 온다.
import type { CommandItem } from '../chrome/commandList';
import { readStored, writeStored } from '../storage';

export interface Sym {
  ch: string;
  name: string;
}

const listed: [string, string][] = [
  ['○', '흰 동그라미 원'], ['●', '검은 동그라미 원'], ['◎', '겹 동그라미 원'],
  ['□', '흰 네모 사각형'], ['■', '검은 네모 사각형'], ['◇', '흰 마름모'], ['◆', '검은 마름모'],
  ['△', '흰 세모 삼각형 위'], ['▲', '검은 세모 삼각형 위'], ['▽', '흰 세모 삼각형 아래'], ['▼', '검은 세모 삼각형 아래'],
  ['▷', '흰 세모 삼각형 오른쪽'], ['▶', '검은 세모 삼각형 오른쪽'],
  ['※', '참고 당구장'], ['☆', '흰 별'], ['★', '검은 별'],
  ['→', '화살표 오른쪽'], ['←', '화살표 왼쪽'], ['↑', '화살표 위'], ['↓', '화살표 아래'], ['↔', '화살표 양쪽 좌우'], ['⇒', '화살표 겹 오른쪽'],
  ['·', '가운뎃점 점'], ['…', '말줄임표 점'],
  ['「', '괄호 낫표 열기 홑'], ['」', '괄호 낫표 닫기 홑'], ['『', '괄호 낫표 열기 겹'], ['』', '괄호 낫표 닫기 겹'],
  ['【', '괄호 검은 대괄호 열기'], ['】', '괄호 검은 대괄호 닫기'], ['〈', '괄호 홑화살괄호 열기'], ['〉', '괄호 홑화살괄호 닫기'],
  ['《', '괄호 겹화살괄호 열기'], ['》', '괄호 겹화살괄호 닫기'],
  ...[...'①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳'].map((c, i): [string, string] => [c, `원 숫자 동그라미 번호 ${i + 1}`]),
  ...[...'㉠㉡㉢㉣㉤㉥㉦㉧㉨㉩㉪㉫㉬㉭'].map((c, i): [string, string] => [c, `원 자음 동그라미 ${'ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ'[i]}`]),
  ['㎡', '단위 제곱미터 넓이'], ['㎥', '단위 세제곱미터 부피'], ['㎞', '단위 킬로미터'], ['㎝', '단위 센티미터'], ['㎜', '단위 밀리미터'],
  ['㎏', '단위 킬로그램'], ['℃', '단위 섭씨 온도'], ['%', '단위 퍼센트'], ['‰', '단위 퍼밀'],
  ['×', '수학 곱하기'], ['÷', '수학 나누기'], ['±', '수학 더하기 빼기'], ['≤', '수학 작거나 같다 이하'], ['≥', '수학 크거나 같다 이상'],
  ['≠', '수학 같지 않다'], ['≒', '수학 거의 같다 약'], ['∴', '수학 그러므로'],
  ['§', '절 조항 섹션'], ['¶', '문단'], ['†', '칼표 십자'],
  ['₩', '화폐 원 돈'], ['€', '화폐 유로 돈'], ['¥', '화폐 엔 위안 돈'],
  ['☎', '전화'], ['☞', '손가락 가리키기'], ['✓', '체크 확인 표시'],
];

export const SYMBOLS: readonly Sym[] = listed.map(([ch, name]) => ({ ch, name }));

const RECENT_KEY = 'bitgeul.symbols.recent';
const RECENT_MAX = 16;

function recent(): string[] {
  try {
    const v: unknown = JSON.parse(readStored(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

export function rememberSymbol(ch: string): void {
  writeStored(RECENT_KEY, JSON.stringify([ch, ...recent().filter((c) => c !== ch)].slice(0, RECENT_MAX)));
}

/** 띄어 쓴 낱말이 모두 이름에 든 기호(글자 그대로 쳐도 된다). 최근 쓴 것이 앞, 나머지는 표의 차례. */
export function findSymbols(query: string): Sym[] {
  const q = query.trim();
  const words = q.split(/\s+/).filter((w) => w !== '');
  const used = recent();
  const rank = (s: Sym) => {
    const i = used.indexOf(s.ch);
    return i < 0 ? used.length : i;
  };
  return SYMBOLS.filter((s) => s.ch === q || words.every((w) => s.name.includes(w))).sort((a, b) => rank(a) - rank(b));
}

export const symbolId = (ch: string) => `sym:${ch.codePointAt(0)!.toString(16)}`;

/** 막대 목록의 줄. 걸러 내기는 여기서 끝냈으므로 목록이 다시 거르지 않는다(`always`). */
export function symbolItems(query: string, opts: { disabled?: boolean }): CommandItem[] {
  return findSymbols(query).map((s) => ({
    id: symbolId(s.ch),
    name: s.ch,
    label: s.ch,
    hint: s.name,
    always: true,
    ...(opts.disabled ? { disabled: true } : {}),
  }));
}

export const symbolOfId = (id: string): string | null => (id.startsWith('sym:') ? String.fromCodePoint(Number.parseInt(id.slice(4), 16)) : null);

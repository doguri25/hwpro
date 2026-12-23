// 글자·문단 모양 단축키 해석. 키 이벤트를 하나의 모양 동작으로 바꾸는 순수 함수(화면과 무관).
// 한컴 대응은 모두 "한컴에서 확인할 것"이다(조사 C 단축키 표, 기억에 기댄 것).
import type { Align } from '../protocol';
import { shortcutLetter } from '../keys';

export type FormatAction =
  /** `strike`는 마크다운에서만 듣는다(부르는 쪽이 가린다). */
  | { t: 'toggle'; key: 'bold' | 'italic' | 'underline' | 'strike' }
  | { t: 'step'; key: 'size' | 'spacing' | 'ratio' | 'line'; by: number }
  | { t: 'align'; value: Align }
  | { t: 'tool' }
  /** 서식 복사·붙이기(고른 곳이 있으면 붙이기). */
  | { t: 'painter' }
  | { t: 'bar'; text: string };

export interface FormatKey {
  action: FormatAction;
  /** Win/Linux 표시. 예: `Ctrl+B`, `Alt+Shift+E`. */
  win: string;
  /** mac 표시. 예: `Cmd+B`, `Option+Shift+E`. */
  mac: string;
  /** 가림에 쓰는 `event.code`. */
  code: string;
  /** 한컴 쪽 대응(한컴에서 확인할 것). 같으면 같다고, 모르면 빈 글. */
  hancom: string;
}

const HANCOM_CHECK = '한컴에서 확인할 것';

const toggles = [
  ['bold', 'B'],
  ['italic', 'I'],
  ['underline', 'U'],
] as const;
const steps = [
  ['size', 'E', 100, 'R'],
  ['spacing', 'W', 1, 'N'],
  ['ratio', 'K', 1, 'J'],
  ['line', 'Z', 1, 'A'],
] as const;
const aligns: [Align, string][] = [
  ['left', 'L'],
  ['center', 'C'],
  ['right', 'R'],
  ['justify', 'M'],
];

function build(): FormatKey[] {
  const out: FormatKey[] = [];
  const add = (action: FormatAction, win: string, mac: string, code: string) =>
    out.push({ action, win, mac, code, hancom: HANCOM_CHECK });
  for (const [key, L] of toggles) {
    const action: FormatAction = { t: 'toggle', key };
    add(action, `Ctrl+${L}`, `Cmd+${L}`, `Key${L}`);
    add(action, `Alt+Shift+${L}`, `Option+Shift+${L}`, `Key${L}`);
  }
  for (const [key, up, by, down] of steps) {
    add({ t: 'step', key, by }, `Alt+Shift+${up}`, `Option+Shift+${up}`, `Key${up}`);
    add({ t: 'step', key, by: -by }, `Alt+Shift+${down}`, `Option+Shift+${down}`, `Key${down}`);
  }
  for (const [value, L] of aligns) {
    add({ t: 'align', value }, `Ctrl+Shift+${L}`, `Cmd+Shift+${L}`, `Key${L}`);
  }
  add({ t: 'toggle', key: 'strike' }, 'Ctrl+Shift+X', 'Cmd+Shift+X', 'KeyX');
  add({ t: 'painter' }, 'Alt+C', 'Option+C', 'KeyC');
  add({ t: 'tool' }, 'Alt+L', 'Option+L', 'KeyL');
  add({ t: 'bar', text: '/' }, 'Alt+T', 'Option+T', 'KeyT');
  add({ t: 'bar', text: '/스타일 ' }, 'F6', 'F6', 'F6');
  return out;
}

/** 단축키 표 그대로(꾸러미·기술문서가 쓴다). */
export const FORMAT_KEYS: FormatKey[] = build();

type KeyLike = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey' | 'isComposing'> & {
  code?: string;
};

const byCombo = (kind: 'ctrl' | 'ctrlShift' | 'altShift' | 'alt' | 'plain') => {
  const m = new Map<string, FormatAction>();
  for (const k of FORMAT_KEYS) {
    const w = k.win;
    const c =
      w.startsWith('Ctrl+Shift+') ? 'ctrlShift'
      : w.startsWith('Ctrl+') ? 'ctrl'
      : w.startsWith('Alt+Shift+') ? 'altShift'
      : w.startsWith('Alt+') ? 'alt'
      : 'plain';
    if (c === kind) m.set(k.code, k.action);
  }
  return m;
};
const CTRL = byCombo('ctrl');
const CTRL_SHIFT = byCombo('ctrlShift');
const ALT_SHIFT = byCombo('altShift');
const ALT = byCombo('alt');
const PLAIN = byCombo('plain');

/**
 * 모양 단축키를 동작으로 푼다. 맞지 않으면 null(호출한 쪽은 `preventDefault` 하지 않는다).
 * Ctrl/Cmd+글자(B·I·U)는 `shortcutLetter`(key가 ASCII면 key, 아니면 code), 나머지는 `event.code`로만 가린다 —
 * mac Option은 `key`를 다른 글자로 바꾸기 때문이다. Ctrl+Alt(AltGr)는 쓰지 않는다. Ctrl/Cmd+숫자는 탭·확대라 건드리지 않는다.
 * 한글 조합 중이면 null.
 */
export function formatKey(e: KeyLike, mac: boolean): FormatAction | null {
  if (e.isComposing) return null;
  const code = e.code ?? '';

  if (!e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey) return PLAIN.get(code) ?? null;

  const mod = mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  if (mod && !e.altKey) {
    if (e.shiftKey) return CTRL_SHIFT.get(code) ?? null;
    const L = shortcutLetter(e);
    if (L === null) return null;
    return CTRL.get(`Key${L.toUpperCase()}`) ?? null;
  }

  const alt = e.altKey && !e.ctrlKey && !e.metaKey;
  if (alt) return (e.shiftKey ? ALT_SHIFT : ALT).get(code) ?? null;
  return null;
}

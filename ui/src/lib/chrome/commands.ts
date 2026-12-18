// 입력 막대의 명령("/그림", "/굵게", "/표" 따위). 그림은 M3c, 글자·문단 모양은 M3d(이름 표는 format/formatCmds), 표는 M3e(table/tableCmds),
// 기록 부채(`/기록`)는 M3g.
import { isFormatCmdName } from '../format/formatCmds';
import { HISTORY_TEXT } from '../history/historyText';
import { TABLE_COMMANDS, isTableCmdName, tableItemId, type TableGroup } from '../table/tableCmds';
import type { CommandItem } from './commandList';
import { NEW_DOC_TEXT } from './newDocText';

export type BarCommand =
  | { kind: 'picture' }
  | { kind: 'newDoc'; format: 'hwpx' | 'hwp' }
  | { kind: 'open' }
  | { kind: 'history' }
  | { kind: 'format'; name: string; arg: string }
  | { kind: 'table'; name: string; arg: string }
  | { kind: 'unknown'; name: string };

/** 명령 글(앞의 `/`는 있어도 없어도 된다)을 읽는다. 이름은 첫 낱말, 인자는 그 뒤(앞뒤 공백만 지우고 가운데 공백은 지킨다). */
export function parseCommand(text: string): BarCommand {
  const t = text.trim().replace(/^\//, '').trim();
  const m = /^(\S*)\s*([\s\S]*)$/.exec(t);
  const name = m?.[1] ?? '';
  if (name === '그림') return { kind: 'picture' };
  const rest = (m?.[2] ?? '').trim();
  // 새문서는 인자 없음(hwpx) 또는 `hwp`·`hwpx`만 받는다. 열기는 인자를 받지 않는다.
  if (name === '새문서') {
    const f = rest.toLowerCase();
    if (f === '' || f === 'hwpx') return { kind: 'newDoc', format: 'hwpx' };
    if (f === 'hwp') return { kind: 'newDoc', format: 'hwp' };
    return { kind: 'unknown', name: t };
  }
  if (name === '열기') return rest === '' ? { kind: 'open' } : { kind: 'unknown', name: t };
  // 기록 부채 펼치기. 인자를 받지 않는다.
  if (name === HISTORY_TEXT.commandName) return rest === '' ? { kind: 'history' } : { kind: 'unknown', name: t };
  if (isFormatCmdName(name)) return { kind: 'format', name, arg: (m?.[2] ?? '').trim() };
  if (isTableCmdName(name)) return { kind: 'table', name, arg: (m?.[2] ?? '').trim() };
  return { kind: 'unknown', name };
}

/** 명령 목록의 표 무리. `group`을 주면 그 무리(넣기: Alt+Insert, 지우기: Alt+Delete)만 보인다. */
export function tableCommandItems(group?: TableGroup): CommandItem[] {
  return TABLE_COMMANDS.filter((d) => group === undefined || d.group === group).map((d) => ({
    id: tableItemId(d.name),
    name: d.name,
    hint: d.guide,
  }));
}

/** 명령 목록의 문서 줄(`/새문서`·`/열기`). 문서를 고치는 명령이 아니라서 잠긴 문서·보기 전용·칸 선택 중에도 켜져 있다. 맥은 `Cmd+N`·`Cmd+O`(M3d 모양 명령의 표기와 같다). */
export function docCommandItems(opts: { mac?: boolean } = {}): CommandItem[] {
  const mac = opts.mac ?? false;
  return [
    { id: 'newDoc', name: '새문서', hint: NEW_DOC_TEXT.commandHint, keys: mac ? 'Cmd+N' : 'Ctrl+N' },
    { id: 'open', name: '열기', hint: NEW_DOC_TEXT.openCommandHint, keys: mac ? 'Cmd+O' : 'Ctrl+O' },
  ];
}

/**
 * 명령 목록의 기록 줄(`/기록`: 지금 탭의 기록 부채 펼치기). 문서를 고치지 않으므로 보기 전용·잠긴 문서에서도 켜져 있고,
 * 지난 모습이 없어도 켜져 있다(펼치면 빈 상태를 보인다). 여는 글쇠는 두지 않는다(계획 "정해 둔 것").
 */
export function historyCommandItems(): CommandItem[] {
  return [{ id: 'history', name: HISTORY_TEXT.commandName, hint: HISTORY_TEXT.commandHint }];
}

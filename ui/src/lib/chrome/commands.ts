// 입력 막대의 명령("/그림", "/굵게", "/표" 따위). 그림은 M3c, 글자·문단 모양은 M3d(이름 표는 format/formatCmds), 표는 M3e(table/tableCmds).
import { isFormatCmdName } from '../format/formatCmds';
import { TABLE_COMMANDS, isTableCmdName, tableItemId, type TableGroup } from '../table/tableCmds';
import type { CommandItem } from './commandList';

export type BarCommand =
  | { kind: 'picture' }
  | { kind: 'format'; name: string; arg: string }
  | { kind: 'table'; name: string; arg: string }
  | { kind: 'unknown'; name: string };

/** 명령 글(앞의 `/`는 있어도 없어도 된다)을 읽는다. 이름은 첫 낱말, 인자는 그 뒤(앞뒤 공백만 지우고 가운데 공백은 지킨다). */
export function parseCommand(text: string): BarCommand {
  const t = text.trim().replace(/^\//, '').trim();
  const m = /^(\S*)\s*([\s\S]*)$/.exec(t);
  const name = m?.[1] ?? '';
  if (name === '그림') return { kind: 'picture' };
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

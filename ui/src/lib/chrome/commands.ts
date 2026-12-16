// 입력 막대의 명령("/그림" 따위). 첫 명령은 그림이다.
export type BarCommand = { kind: 'picture' } | { kind: 'unknown'; name: string };

/** 명령 글(앞의 `/`는 있어도 없어도 된다)을 읽는다. 이름은 첫 낱말. */
export function parseCommand(text: string): BarCommand {
  const t = text.trim().replace(/^\//, '').trim();
  const name = t.split(/\s+/)[0] ?? '';
  if (name === '그림') return { kind: 'picture' };
  return { kind: 'unknown', name };
}

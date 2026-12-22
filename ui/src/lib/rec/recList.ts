// `rec_list`의 차례를 새것부터로 맞춘다. 녹음한 때(`startedAtMs`)가 오면 그것으로, 없으면(옛 핵심부는 오래된 것부터 준다) 뒤집는다.
export function newestFirst<T extends object>(list: readonly T[]): T[] {
  const at = (r: T) => (r as { startedAtMs?: number }).startedAtMs;
  if (list.every((r) => typeof at(r) === 'number')) return [...list].sort((a, b) => at(b)! - at(a)!);
  return [...list].reverse();
}

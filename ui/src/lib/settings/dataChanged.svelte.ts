// 앱이 이 컴퓨터에 둔 것이 달라졌다는 신호(API 키를 저장·삭제, 음성 모델을 받음·지움). 크기 목록을 보이는 구역이 다시 센다.
let version = $state(0);

export function dataChanged(): void {
  version += 1;
}

/** `$effect` 안에서 읽으면 달라질 때마다 다시 돈다. */
export function dataVersion(): number {
  return version;
}

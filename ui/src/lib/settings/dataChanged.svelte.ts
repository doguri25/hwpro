// 앱이 이 컴퓨터에 둔 것이 달라졌다는 신호(API 키를 저장·삭제, 음성 모델을 받음·지움). 크기 목록을 보이는 구역이 다시 센다.
let version = $state(0);

export function dataChanged(): void {
  version += 1;
}

/** `$effect` 안에서 읽으면 달라질 때마다 다시 돈다. */
export function dataVersion(): number {
  return version;
}

// "모두 제거"가 지우고 답했다: 지운 것을 보이던 구역들(키·음성 모델·기본 앱)이 다시 읽는다.
let wipes = $state(0);

export function wiped(): void {
  wipes += 1;
}

export function wipedVersion(): number {
  return wipes;
}

// 지우는 동안에는 설정을 닫지 않는다(닫으면 취소된 것처럼 보이는데 지우기는 끝까지 간다).
let wiping = $state(false);

export function setWiping(on: boolean): void {
  wiping = on;
}

export function isWiping(): boolean {
  return wiping;
}

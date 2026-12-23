// 작은 설정을 다시 켜도 남기는 곳(localStorage). 못 쓰는 환경(막힘·가득 참)에서도 앱은 그대로 켜져야 하므로 늘 감싼다.
export function readStored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeStored(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* 저장하지 못하면 다음에 기본값일 뿐이다 */
  }
}

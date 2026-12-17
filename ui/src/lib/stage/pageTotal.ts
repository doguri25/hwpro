// 쪽 수 표시 "지금 쪽/전체 쪽"의 지금 쪽: 편집으로 쪽이 줄어 전체보다 커지지 않게 맞춘다.
export function shownPage(page: number, total: number): number {
  return total > 0 ? Math.min(page, total) : page;
}

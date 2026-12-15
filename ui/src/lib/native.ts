// 앱 껍데기(Tauri)와 만나는 곳. Task 11이 쓰는 모양만 빈 구현으로 둔다. Task 10이 이어 받아 채운다.

/** 파일을 창 위로 끌고 올 때(over=true)와 벗어나거나 놓았을 때(over=false) 알린다. 해제 함수를 돌려준다. */
export function onDragHover(_cb: (over: boolean) => void): () => void {
  return () => {};
}

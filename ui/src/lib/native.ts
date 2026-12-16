// 앱 껍데기(Tauri)와 만나는 곳. 브라우저(개발 서버·Playwright)에서는 모두 빈 구현이다.
// 화면부는 파일 경로를 다루지 않는다: 끌어 놓기 경로는 Rust가 받아 문서를 열고, 여기서는 "위에 있는가"만 듣는다.
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { DocSummary } from './protocol';

/** Rust가 문서를 만들었을 때(끌어 놓기·실행 인자·두 번째 실행·macOS 열기) 오는 이벤트. */
export const DOCS_ADDED = 'bitgeul://docs-added';

/**
 * 앱을 끝내려는데(창 닫기·끝내기) 저장할 곳 필요·문제인 문서가 있어 Rust가 끝내기를 멈췄을 때 오는 이벤트.
 * 페이로드: `{ docs: [{ docId, name }] }`(연 순서).
 */
export const EXIT_BLOCKED = 'bitgeul://exit-blocked';

export interface ExitBlocked {
  docs: { docId: string; name: string }[];
}

/** 끝내기가 멈췄을 때 알린다. 브라우저에서는 아무 일도 없다. 해제 함수를 돌려준다. */
export function onExitBlocked(cb: (p: ExitBlocked) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<ExitBlocked>(EXIT_BLOCKED, (ev) => cb(ev.payload)));
}

/** "저장하지 않고 끝내기": Rust가 확인 표시를 세우고 앱을 끝낸다. 브라우저에서는 아무 일도 없다. */
export async function confirmExit(): Promise<void> {
  if (!isTauri()) return;
  await invoke('exit_confirmed');
}

/** 끌어 놓기 이벤트 종류가 "창 위에 있음"인지. 알 수 없는 종류는 null(바꾸지 않음). */
export function hoverOf(type: string): boolean | null {
  if (type === 'enter' || type === 'over') return true;
  if (type === 'leave' || type === 'drop') return false;
  return null;
}

/** 해제 함수를 바로 돌려주되, 구독은 비동기로 끝난다. 해제가 먼저 오면 구독이 끝나는 대로 푼다. */
function subscribe(start: () => Promise<() => void>): () => void {
  let off: (() => void) | null = null;
  let disposed = false;
  start().then(
    (un) => {
      if (disposed) un();
      else off = un;
    },
    () => {},
  );
  return () => {
    disposed = true;
    off?.();
    off = null;
  };
}

/** 문서가 화면 밖에서 생겼을 때 알린다. 해제 함수를 돌려준다. */
export function onDocsAdded(cb: (docs: DocSummary[]) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<DocSummary[]>(DOCS_ADDED, (ev) => cb(ev.payload)));
}

/** 파일을 창 위로 끌고 올 때(over=true)와 벗어나거나 놓았을 때(over=false) 알린다. 해제 함수를 돌려준다. */
export function onDragHover(cb: (over: boolean) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() =>
    getCurrentWindow().onDragDropEvent((ev) => {
      const over = hoverOf(ev.payload.type);
      if (over !== null) cb(over);
    }),
  );
}

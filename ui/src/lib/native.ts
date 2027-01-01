// 앱 껍데기(Tauri)와 만나는 곳. 브라우저(개발 서버·Playwright)에서는 모두 빈 구현이다.
// 화면부는 파일 경로를 다루지 않는다: 끌어 놓기 경로는 Rust가 받아 문서를 열고, 여기서는 "위에 있는가"만 듣는다.
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { APP_MENU } from './appMenu';
import type { DocSummary, UpdateStatus } from './protocol';

/** Rust가 문서를 만들었을 때(끌어 놓기·실행 인자·두 번째 실행·macOS 열기) 오는 이벤트. */
export const DOCS_ADDED = 'bitgeul://docs-added';

/**
 * 앱을 끝내려는데(창 닫기·끝내기) 물어야 할 때 Rust가 보내는 이벤트. 페이로드: `{ docs: [{ docId, name }], busy }`(연 순서).
 * `busy`가 아니면 저장할 곳 필요·문제인 문서가 있어 끝내기를 멈췄다. `busy`면 하던 일이 남아 아직 기다리는 중이고, 다 되면
 * 저절로 끝난다.
 */
export const EXIT_BLOCKED = 'bitgeul://exit-blocked';

export interface ExitBlocked {
  docs: { docId: string; name: string }[];
  busy?: boolean;
}

/** 끝내기가 멈췄을 때 알린다. 브라우저에서는 아무 일도 없다. 해제 함수를 돌려준다. */
export function onExitBlocked(cb: (p: ExitBlocked) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<ExitBlocked>(EXIT_BLOCKED, (ev) => cb(ev.payload)));
}

/**
 * "저장하지 않고 끝내기"(`discard`: 카드에 적힌, 버릴 문서)·"기다리지 않고 끝내기"(빈 목록): Rust가 앱을 끝낸다. 버리지 않은 문서의
 * 글은 저장하고 끝낸다. 브라우저에서는 아무 일도 없다.
 */
export async function confirmExit(discard: string[] = []): Promise<void> {
  if (!isTauri()) return;
  await invoke('exit_confirmed', { discard });
}

/** 카드의 "취소": 끝내는 중이면 끝내기를 거둔다. */
export async function cancelExit(): Promise<void> {
  if (!isTauri()) return;
  await invoke('exit_cancelled');
}

/**
 * 앱을 끝내기 전에(창이 살아 있을 때) Rust가 화면에 "마무리"를 시키는 이벤트. 페이로드: `{ token }`.
 * 화면은 조합 확정·편집 줄 비우기와 내려간 편집 세션이 다 보내기를 기다린 뒤 `exit_settled { token }`으로 답한다.
 * Rust는 남은 일이 있다는 말(`EXIT_WAITING`의 답)이 5초 동안 없으면 저장으로 간다(답이 없어도 앱은 끝난다).
 */
export const EXIT_SETTLE = 'bitgeul://exit-settle';

/** 마무리하는 동안 Rust가 1초마다 남은 일을 묻는 이벤트. 페이로드: `{ token }`. 답은 `exit_busy { token, docs }`. */
export const EXIT_WAITING = 'bitgeul://exit-waiting';

/** 끝내기 마무리 하나: 단계를 차례로 기다리고(오류는 삼킨다) 반드시 한 번 답한다. 답 보내기 실패도 삼킨다. */
export async function answerExitSettle(
  token: number,
  steps: (() => Promise<void>)[],
  reply: (token: number) => Promise<unknown>,
): Promise<void> {
  try {
    for (const step of steps) {
      try {
        await step();
      } catch {
        // 한 단계가 실패해도 다음 단계와 답은 간다.
      }
    }
  } finally {
    await reply(token).catch(() => {});
  }
}

/** 끝내기 마무리 이벤트를 듣는다. `steps`는 이벤트마다 불러 그때의 단계를 받는다. 브라우저에서는 아무 일도 없다. */
export function onExitSettle(steps: () => (() => Promise<void>)[]): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() =>
    listen<{ token: number }>(EXIT_SETTLE, (ev) => {
      void answerExitSettle(ev.payload.token, steps(), (token) => invoke('exit_settled', { token }));
    }),
  );
}

/** 마무리하는 동안의 물음에 답한다. `owing`은 아직 핵심부에 닿지 않은 일이 있는 문서. 브라우저에서는 아무 일도 없다. */
export function onExitWaiting(owing: () => string[]): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() =>
    listen<{ token: number }>(EXIT_WAITING, (ev) => {
      void invoke('exit_busy', { token: ev.payload.token, docs: owing() }).catch(() => {});
    }),
  );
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

/** 맥의 메뉴 막대에서 우리 일을 골랐을 때 알린다(`appMenu.ts`의 이름). 해제 함수를 돌려준다. */
export function onAppMenu(cb: (id: string) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<string>(APP_MENU, (ev) => cb(ev.payload)));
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

/** Rust가 그림 묶음을 받았을 때(앱 끌어 놓기) 오는 이벤트. 좌표는 창 논리 px, 경로는 오지 않는다. */
export const PICTURES_DROPPED = 'bitgeul://pictures-dropped';

export interface PicturesDropped {
  dropId: number;
  x: number;
  y: number;
  count: number;
  /** 함께 놓아 새 탭으로 여는 문서 수. */
  docs?: number;
}

/** 그림을 놓았을 때 알린다. 브라우저에서는 아무 일도 없다. 해제 함수를 돌려준다. */
export function onPicturesDropped(cb: (p: PicturesDropped) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<PicturesDropped>(PICTURES_DROPPED, (ev) => cb(ev.payload)));
}

/** 웹 주소나 메일 주소를 시스템의 브라우저(메일 프로그램)로 연다. 앱이 주소를 다시 가리고, 열지 못하면 거절한다. 브라우저에서는 새 창. */
export async function openLink(url: string): Promise<void> {
  if (isTauri()) await invoke('open_link', { url });
  else window.open(url, '_blank', 'noopener,noreferrer');
}

/** 업데이트 상태가 바뀔 때마다 오는 이벤트. 페이로드: `UpdateStatus`. */
export const UPDATE_EVENT = 'bitgeul://update';

/** 업데이트 상태를 듣는다. 브라우저에서는 아무 일도 없다. 해제 함수를 돌려준다. */
export function onUpdate(cb: (s: UpdateStatus) => void): () => void {
  if (!isTauri()) return () => {};
  return subscribe(() => listen<UpdateStatus>(UPDATE_EVENT, (ev) => cb(ev.payload)));
}

/** 끝내기 문지기를 거쳐 앱을 다시 켠다(저장할 곳이 필요한 문서가 있으면 Rust가 묻는다). 브라우저에서는 아무 일도 없다. */
export async function restartApp(): Promise<void> {
  if (!isTauri()) return;
  await invoke('restart_app');
}

/**
 * 운영체제 클립보드의 글을 읽는다(없으면 null). 웹뷰는 메뉴에서 `navigator.clipboard.readText()`를 막거나 따로 물으므로
 * 앱에서는 Rust(`src-tauri/src/clipboard.rs`)가 읽는다. 붙여넣기를 고른 그 순간에만 부른다.
 */
export async function clipRead(): Promise<string | null> {
  if (!isTauri()) return navigator.clipboard.readText();
  return invoke<string | null>('clip_read');
}

/**
 * 운영체제 클립보드의 지금. 글은 화면으로 오지 않는다. 앞에 물은 것과 다르면 그 사이 바뀌었다. 바뀐 횟수(수)이고(맥은 이 앱의 쓰기도
 * 세고 리눅스는 밖의 것만 센다), 셀 수 없는 웨이랜드에서는 든 글의 지문(글, 든 글이 없으면 빈 글)이다. 알 수 없으면(브라우저, 답이
 * 늦다) null.
 */
export async function clipMark(): Promise<number | string | null> {
  if (!isTauri()) return null;
  return (await invoke<number | string | null>('clip_mark')) ?? null;
}

/** 운영체제 클립보드에 글을 쓴다. 못 쓰면 던진다. */
export async function clipWrite(text: string): Promise<void> {
  if (!isTauri()) return navigator.clipboard.writeText(text);
  await invoke('clip_write', { text });
}

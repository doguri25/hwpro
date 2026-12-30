// 골라진 그림의 손잡이 계산(순수 함수). 네모는 모두 쪽 px(쪽 왼쪽 위가 0,0)다.
import type { Rect } from '../chrome/contextTool';
import { HU_PER_PX, PICTURE_MIN_PX, type EditCmd, type PicRef, type TableCellBox } from '../protocol';

export type Handle = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';

/** 손잡이 여덟, 왼쪽 위부터 시계 방향(화면에 놓는 차례이자 이름표 차례). */
export const HANDLES: readonly Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];

/**
 * 덧그림 글귀의 기본값(계획 "글귀" 표 그대로). `PictureOverlay`는 `labels` 속성으로 받고 없으면 이것을 쓴다.
 * 글귀 표 전체(`pictureText.ts`)가 생기면 화면 잇기가 그쪽 값을 넘긴다.
 */
export const OVERLAY_TEXT: { handles: Record<Handle, string>; locked: string } = {
  handles: {
    nw: '크기 조절: 왼쪽 위',
    n: '크기 조절: 위',
    ne: '크기 조절: 오른쪽 위',
    e: '크기 조절: 오른쪽',
    se: '크기 조절: 오른쪽 아래',
    s: '크기 조절: 아래',
    sw: '크기 조절: 왼쪽 아래',
    w: '크기 조절: 왼쪽',
  },
  locked: '잠긴 그림입니다. 고칠 수 없습니다.',
};

/** 끌어서 넘지 않을 쪽 크기. `left`와 `top`이 있으면 그보다 왼쪽이나 위로 가지 못한다(칸 안의 그림). */
export interface Room {
  width: number;
  height: number;
  left?: number;
  top?: number;
}

/** 새 표의 칸 안 여백(HU): 왼쪽 1.8mm, 위 0.5mm. 화면은 그 칸의 여백을 모른다. */
const CELL_PAD = { left: 510, top: 141 };

/**
 * 칸 안에 떠 있는 그림이 갈 수 있는 왼쪽과 위의 끝(쪽 px). 문서에는 칸 안쪽보다 왼쪽이나 위인 자리를 적지 못한다. 위쪽 끝은 그 문단의 위라, 칸의 맨
 * 위에 있는 문단(`para`가 0)일 때만 안다. 모르면 무한대다(지금 자리에서 더 가지 않는다).
 */
export function cellEdge(cell: TableCellBox | undefined, para: number): { left: number; top: number } {
  return {
    left: cell ? cell.x + CELL_PAD.left / HU_PER_PX : Infinity,
    top: cell?.align === 'top' && para === 0 ? cell.y + CELL_PAD.top / HU_PER_PX : Infinity,
  };
}

/**
 * 끌기 결과 네모(쪽 px). 모서리는 시작 비율 유지, 변은 한 축, 가장 작게 PICTURE_MIN_PX.
 * `free`(글상자)면 모서리도 두 변을 따로 바꾼다. 손잡이의 맞은편이 고정된다. inline(글자처럼)이면 어느 손잡이든 왼쪽 위가 고정되고 크기만 바뀐다.
 * `page`(쪽 크기)를 주면 쪽 끝에서 멈춘다. 이미 넘친 것은 지금 크기까지 된다. 왼쪽이나 위의 끝(`Room`)에 닿은 뒤로는 오른쪽이나 아래로 커진다: 핵심부가
 * 자리를 거기까지만 옮기고 크기는 그대로 입힌다.
 */
export function resize(
  start: Rect,
  h: Handle,
  dx: number,
  dy: number,
  inline: boolean,
  free = false,
  page: Room = { width: Infinity, height: Infinity },
): Rect {
  const west = h === 'nw' || h === 'w' || h === 'sw';
  const east = h === 'ne' || h === 'e' || h === 'se';
  const north = h === 'nw' || h === 'n' || h === 'ne';
  const south = h === 'sw' || h === 's' || h === 'se';
  // 고정된 맞은편에서 쪽 끝까지. 글자처럼 놓인 것은 커지면 다음 쪽으로 넘어가니 높이는 쪽 하나까지다.
  const minL = page.left === undefined ? null : Math.min(start.left, page.left);
  const minT = page.top === undefined ? null : Math.min(start.top, page.top);
  const maxW = Math.max(start.width, west && !inline ? (minL === null ? start.left + start.width : page.width - minL) : page.width - start.left);
  const maxH = Math.max(start.height, inline ? page.height : north ? (minT === null ? start.top + start.height : page.height - minT) : page.height - start.top);
  // 손잡이를 바깥으로 끌면 커진다.
  let width = start.width + (east ? dx : west ? -dx : 0);
  let height = start.height + (south ? dy : north ? -dy : 0);
  if (!free && (east || west) && (north || south)) {
    // 모서리: 많이 바뀐 축을 따르고 비율을 지킨다. 짧은 변이 가장 작은 크기에서 멈춘다.
    const sw = width / start.width;
    const sh = height / start.height;
    const min = Math.max(PICTURE_MIN_PX / start.width, PICTURE_MIN_PX / start.height);
    const max = Math.min(maxW / start.width, maxH / start.height);
    const s = Math.max(Math.min(Math.abs(sw - 1) >= Math.abs(sh - 1) ? sw : sh, max), min);
    width = start.width * s;
    height = start.height * s;
  } else {
    width = Math.max(Math.min(width, maxW), PICTURE_MIN_PX);
    height = Math.max(Math.min(height, maxH), PICTURE_MIN_PX);
  }
  if (inline) return { left: start.left, top: start.top, width, height };
  const left = west ? Math.max(start.left + start.width - width, minL ?? -Infinity) : start.left;
  const top = north ? Math.max(start.top + start.height - height, minT ?? -Infinity) : start.top;
  return { left, top, width, height };
}

/** 몸통 끌기(떠 있는 그림만). 쪽 네모 안으로 자른다(쪽보다 큰 그림은 왼쪽·위에 붙인다). */
export function move(start: Rect, dx: number, dy: number, page: { width: number; height: number }): Rect {
  const clamp = (v: number, size: number, max: number) => Math.max(0, Math.min(v, max - size));
  return {
    left: clamp(start.left + dx, start.width, page.width),
    top: clamp(start.top + dy, start.height, page.height),
    width: start.width,
    height: start.height,
  };
}

/** 쪽 px → HU 반올림(-0은 0으로). */
const hu = (px: number) => Math.round(px * HU_PER_PX) + 0;

/** 시작·끝 네모 → SetPicture(바뀐 것만, HU 반올림). 글자처럼이면 자리는 보내지 않는다. 바뀐 것이 없으면 null. */
export function toCommand(target: PicRef, start: Rect, end: Rect, inline: boolean): EditCmd | null {
  const sized = hu(end.width) !== hu(start.width) || hu(end.height) !== hu(start.height);
  const dx = inline ? 0 : hu(end.left - start.left);
  const dy = inline ? 0 : hu(end.top - start.top);
  if (!sized && dx === 0 && dy === 0) return null;
  return {
    kind: 'SetPicture',
    target,
    width: sized ? hu(end.width) : null,
    height: sized ? hu(end.height) : null,
    natural: false,
    dx,
    dy,
    placement: null,
  };
}

import { describe, expect, test } from 'vitest';
import { PICTURES_DROPPED, confirmExit, onDocsAdded, onPicturesDropped, onDragHover, onExitBlocked, onExitSettle, hoverOf } from './native';

describe('native: 브라우저에서는 빈 구현', () => {
  test('끌어 놓기 종류별 반응', () => {
    expect(hoverOf('enter')).toBe(true);
    expect(hoverOf('over')).toBe(true);
    expect(hoverOf('leave')).toBe(false);
    expect(hoverOf('drop')).toBe(false);
    expect(hoverOf('other')).toBeNull();
  });
  test('Tauri 밖에서 구독해도 해제 함수가 돌아온다', () => {
    expect(typeof onDragHover(() => {})).toBe('function');
    expect(typeof onDocsAdded(() => {})).toBe('function');
    expect(typeof onExitBlocked(() => {})).toBe('function');
  });
  test('Tauri 밖의 끝내기 확인은 아무 일도 없다', async () => {
    await expect(confirmExit()).resolves.toBeUndefined();
  });
});

describe('native: 그림 끌어 놓기', () => {
  test('onPicturesDropped is a no-op outside Tauri', () => {
    let called = 0;
    const off = onPicturesDropped(() => void called++);
    expect(typeof off).toBe('function');
    off();
    expect(called).toBe(0);
    expect(PICTURES_DROPPED).toBe('bitgeul://pictures-dropped');
  });
});

describe('native: 끝내기 마무리는 브라우저에서 빈 구현', () => {
  test('Tauri 밖에서 구독해도 해제 함수가 돌아오고 아무것도 부르지 않는다', async () => {
    let called = 0;
    const off = onExitSettle(() => [async () => void called++]);
    expect(typeof off).toBe('function');
    off();
    expect(called).toBe(0);
  });
});

import { afterEach, expect, test } from 'vitest';
import { keepsNativeMenu } from './nativeMenu';

afterEach(() => (document.body.innerHTML = ''));

test('the web page menu (back, reload) opens only on visible text fields', () => {
  document.body.innerHTML = `
    <div id="paper"><svg><text id="glyph">가</text></svg></div>
    <textarea class="surface" id="hidden"></textarea>
    <button id="btn"><span id="label">저장</span></button>
    <input id="bar"><input id="key" type="password"><input id="num" type="number"><textarea id="memo"></textarea>
    <input id="check" type="checkbox"><input id="off" disabled>`;
  const at = (id: string) => keepsNativeMenu(document.getElementById(id));
  expect(['bar', 'key', 'num', 'memo'].map(at)).toEqual([true, true, true, true]);
  expect(['paper', 'glyph', 'hidden', 'btn', 'label', 'check', 'off'].map(at)).toEqual(Array(7).fill(false));
  expect(keepsNativeMenu(null)).toBe(false);
  expect(keepsNativeMenu(document)).toBe(false);
});

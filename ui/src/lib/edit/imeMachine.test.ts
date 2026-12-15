import { describe, expect, it } from 'vitest';
import { initialIme, stepIme, type ImeOut, type InputEv } from './imeMachine';

/** 사건 열을 차례로 넣고 나온 열(out)을 이어 붙여 돌려준다. */
function run(evs: InputEv[]) {
  let s = initialIme();
  const out: ImeOut[] = [];
  const prevent: boolean[] = [];
  for (const ev of evs) {
    const r = stepIme(s, ev);
    s = r.s;
    out.push(...r.out);
    prevent.push(r.preventDefault);
  }
  return { s, out, prevent };
}

const start: InputEv = { t: 'compositionstart' };
const upd = (data: string): InputEv => ({ t: 'compositionupdate', data });
const end = (data: string): InputEv => ({ t: 'compositionend', data });
const inp = (inputType: string, isComposing = true): InputEv => ({ t: 'input', inputType, isComposing });
const bi = (inputType: string, data: string | null, isComposing: boolean): InputEv => ({ t: 'beforeinput', inputType, data, isComposing });
const kd = (key: string, keyCode: number, isComposing: boolean): InputEv => ({ t: 'keydown', key, keyCode, isComposing });

const committed = (out: ImeOut[]) => out.filter((o) => o.o === 'commit').map((o) => (o as { text: string }).text);

describe('imeMachine', () => {
  it('fcitx5 order', () => {
    const { out } = run([start, upd('ㅎ'), upd('하'), upd('한'), end('한')]);
    expect(out).toEqual([
      { o: 'compose', text: 'ㅎ' }, { o: 'compose', text: '하' }, { o: 'compose', text: '한' },
      { o: 'commit', text: '한' }, { o: 'clear' },
    ]);
  });

  it('ibus empty compositionend then commit', () => {
    const { out } = run([start, upd('한'), end(''), inp('insertFromComposition'), end('한')]);
    expect(out).toEqual([
      { o: 'compose', text: '한' }, { o: 'compose', text: '' },
      { o: 'commit', text: '한' }, { o: 'clear' },
    ]);
    expect(committed(out)).toHaveLength(1);
  });

  it('backspace empties composition', () => {
    const { out, s } = run([start, upd('ㅎ'), inp('deleteCompositionText'), end('')]);
    expect(out).toEqual([{ o: 'compose', text: 'ㅎ' }, { o: 'compose', text: '' }]);
    expect(s.composing).toBe(false);
    expect(s.preview).toBe('');
  });

  it('enter during composition', () => {
    const { out } = run([start, upd('한'), end('한'), kd('Enter', 13, false)]);
    expect(out).toEqual([
      { o: 'compose', text: '한' }, { o: 'commit', text: '한' }, { o: 'clear' },
      { o: 'key', e: { key: 'Enter', keyCode: 13 } },
    ]);
  });

  it('keydown 229 ignored', () => {
    expect(run([kd('Process', 229, true)]).out).toEqual([]);
    // 조합 여부와 무관
    expect(run([kd('Process', 229, false)]).out).toEqual([]);
    expect(run([start, upd('ㅎ'), kd('Unidentified', 229, true)]).out).toEqual([{ o: 'compose', text: 'ㅎ' }]);
    expect(run([kd('a', 65, true)]).out).toEqual([]);
  });

  it('latin beforeinput becomes type', () => {
    const r = run([bi('insertText', 'a', false)]);
    expect(r.out).toEqual([{ o: 'type', text: 'a' }]);
    expect(r.prevent).toEqual([true]);
  });

  it('insertFromComposition ignored', () => {
    const r = run([inp('insertFromComposition'), inp('insertCompositionText'), inp('deleteCompositionText'), bi('insertFromComposition', '한', true)]);
    expect(r.out).toEqual([]);
  });

  it('paste', () => {
    const r = run([{ t: 'paste', text: '가\n나' }]);
    expect(r.out).toEqual([{ o: 'paste', text: '가\n나' }]);
    expect(r.prevent).toEqual([true]);
    const r2 = run([bi('insertFromPaste', null, false)]);
    expect(r2.out).toEqual([]);
    expect(r2.prevent).toEqual([true]);
  });

  it('empty paste emits nothing but prevents default', () => {
    const r = run([{ t: 'paste', text: '' }]);
    expect(r.out).toEqual([]);
    expect(r.prevent).toEqual([true]);
  });

  it('chromium commit order', () => {
    const { out } = run([start, upd('한'), inp('insertCompositionText'), end('한')]);
    expect(out).toEqual([{ o: 'compose', text: '한' }, { o: 'commit', text: '한' }, { o: 'clear' }]);
    expect(committed(out)).toHaveLength(1);
  });

  it('rapid typing', () => {
    const evs: InputEv[] = [];
    for (const ch of '안녕하세요') evs.push(start, upd(ch), end(ch));
    const { out } = run(evs);
    expect(committed(out)).toEqual(['안', '녕', '하', '세', '요']);
    expect(committed(out).join('')).toBe('안녕하세요');
  });

  it('compositionend without start still commits once', () => {
    const { out, s } = run([end('한')]);
    expect(out).toEqual([{ o: 'commit', text: '한' }, { o: 'clear' }]);
    expect(s.composing).toBe(false);
  });

  it('compositionend empty without composing emits nothing', () => {
    expect(run([end('')]).out).toEqual([]);
  });

  it('beforeinput insertText while composing emits no type', () => {
    const r = run([start, upd('ㅎ'), bi('insertText', 'ㅎ', true)]);
    expect(r.out).toEqual([{ o: 'compose', text: 'ㅎ' }]);
    expect(r.prevent[2]).toBe(false);
  });

  it('WebKitGTK insertFromComposition after commit gives no second text', () => {
    const { out } = run([
      start, upd('한'), end('한'), inp('insertFromComposition', true), inp('insertFromComposition', false),
      bi('insertFromComposition', '한', false),
    ]);
    expect(committed(out)).toEqual(['한']);
    expect(out.filter((o) => o.o === 'type')).toEqual([]);
  });

  it('blur emits nothing and keeps state', () => {
    const r = run([start, upd('ㅎ'), { t: 'blur' }]);
    expect(r.out).toEqual([{ o: 'compose', text: 'ㅎ' }]);
    expect(r.s).toEqual({ composing: true, preview: 'ㅎ' });
  });

  it('does not mutate the input state', () => {
    const s0 = initialIme();
    const frozen = Object.freeze({ ...s0 });
    const r = stepIme(frozen, start);
    expect(r.s.composing).toBe(true);
    expect(frozen.composing).toBe(false);
  });

  it('plain keydown becomes key', () => {
    expect(run([kd('ArrowLeft', 37, false)]).out).toEqual([{ o: 'key', e: { key: 'ArrowLeft', keyCode: 37 } }]);
  });
});

import { describe, expect, it } from 'vitest';
import { initialIme, settles, stepIme, type ImeOut, type InputEv } from './imeMachine';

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

  // 실제 앱에서 적은 사건 차례(docs/dev/M2-조사.md 7.6). 글쇠(229)가 앞서지 않은 확정은 웹킷이 스스로 한 것이다.
  const process = kd('Unidentified', 229, false);
  const typing = kd('Unidentified', 229, true);
  const own = [typing, upd('글'), end('글')]; // 누르거나 창을 떠날 때 웹킷이 확정한다
  it.each<[string, InputEv[], string[]]>([
    ['fcitx5: 오른쪽 누르기, 창 떠나기. 입력기가 같은 글을 또 확정한다', [start, ...own, process, bi('insertFromComposition', '글', true), end('글')], ['글']],
    ['ibus: 오른쪽 누르기. 입력기는 버린다', [start, ...own, process, start, upd('이'), typing, end(''), process, end('이')], ['글', '이']],
    ['겹친 확정이 오지 않으면 같은 글자를 다시 칠 수 있다', [start, ...own, process, start, upd('글'), typing, end('글')], ['글', '글']],
    ['겹친 확정은 한 번만 버린다', [start, ...own, process, end('글'), process, end('글')], ['글', '글']],
    ['다른 글은 버리지 않는다', [start, ...own, process, end('漢')], ['글', '漢']],
    ['ibus: 글쇠로 확정한 같은 글자를 잇달아 친다', [process, start, upd('글'), typing, end(''), process, end('글'), process, start, upd('글'), typing, end(''), process, end('글')], ['글', '글']],
    ['fcitx5: 왼쪽 누르기. 입력기만 확정한다', [start, typing, upd('글'), typing, end('글')], ['글']],
  ])('%s', (_name, evs, want) => {
    const { out, s } = run(evs);
    expect(committed(out)).toEqual(want);
    expect(s.composing).toBe(false);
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
    expect(r.s).toMatchObject({ composing: true, preview: 'ㅎ', held: '' });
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

// 맥의 두벌식은 글자를 칸에 바로 넣고(insertText) 그 자리를 고쳐 쓴다(insertReplacementText). 조합 사건은 오지 않는다.
// 사건 차례는 scripts/mac-ime가 진짜 입력기로 적은 것 그대로다(2026-12-23, macOS 15).
describe('imeMachine: 맥의 고쳐 쓰기', () => {
  const put = (data: string) => bi('insertText', data, false);
  const fix = (data: string) => bi('insertReplacementText', data, false);
  const ime = kd('ㄱ', 229, false);
  const mac = (evs: InputEv[]) => {
    let s = initialIme();
    const out: ImeOut[] = [];
    const prevent: boolean[] = [];
    for (const ev of evs) {
      // 입력칸처럼, 끝맺는 글쇠는 들고 있는 글자부터 끝맺고 제 일을 한다. 글자를 지운 Backspace는 거기서 끝난다.
      if (ev.t === 'keydown' && s.held !== '' && settles({ ...ev, ctrlKey: false, metaKey: false })) {
        const r = stepIme(s, { t: 'settle', erase: ev.key === 'Backspace' }, true);
        s = r.s;
        out.push(...r.out);
        if (r.preventDefault) {
          prevent.push(true);
          continue;
        }
      }
      const r = stepIme(s, ev, true);
      s = r.s;
      out.push(...r.out);
      prevent.push(r.preventDefault);
    }
    return { s, out, prevent };
  };

  it('음절을 고쳐 쓰는 동안은 조합이고, 다음 글자가 오면 확정한다', () => {
    const r = mac([put('ㄱ'), ime, fix('가'), ime, fix('간'), ime, fix('가'), put('나'), ime]);
    expect(r.out).toEqual([
      { o: 'compose', text: 'ㄱ' }, { o: 'compose', text: '가' }, { o: 'compose', text: '간' }, { o: 'compose', text: '가' },
      { o: 'commit', text: '가' }, { o: 'compose', text: '나' },
    ]);
    // 입력기는 제가 넣은 글자가 칸에 있는지 본다. 막거나 비우면 방식을 바꾸다 글자를 흘린다.
    expect(r.prevent).not.toContain(true);
    expect(r.out).not.toContainEqual({ o: 'clear' });
    expect(r.s.held).toBe('나');
  });

  it('띄어쓰기: 글쇠가 먼저 확정하고 빈칸은 한 번만 들어간다', () => {
    const r = mac([put('ㄱ'), ime, fix('가'), ime, fix('가'), kd(' ', 32, false), put(' '), put('ㄴ')]);
    expect(r.out.slice(2)).toEqual([
      { o: 'compose', text: '가' }, { o: 'commit', text: '가' }, { o: 'clear' }, { o: 'key', e: { key: ' ', keyCode: 32 } },
      { o: 'type', text: ' ' }, { o: 'compose', text: 'ㄴ' },
    ]);
  });

  it('Backspace: 자모는 입력기가 고쳐 쓰고, 마지막 자모는 들고 있던 글자를 버린다', () => {
    const r = mac([put('ㄱ'), ime, fix('가'), ime, fix('ㄱ'), kd('Backspace', 229, false), fix('ㄱ'), kd('Backspace', 8, false), kd('Backspace', 8, false), put('ㄴ')]);
    expect(r.out.slice(3)).toEqual([
      { o: 'compose', text: 'ㄱ' }, { o: 'compose', text: '', erased: true }, { o: 'clear' },
      { o: 'key', e: { key: 'Backspace', keyCode: 8 } }, { o: 'compose', text: 'ㄴ' },
    ]);
    expect(r.prevent[7]).toBe(true);
  });

  it('Shift만 누른 것은 끝맺지 않는다(가 → 갂)', () => {
    const r = mac([put('ㄱ'), fix('가'), kd('Shift', 16, false), fix('갂')]);
    expect(r.out.filter((o) => o.o !== 'key')).toEqual(['ㄱ', '가', '갂'].map((text) => ({ o: 'compose', text })));
    expect(r.s.held).toBe('갂');
  });

  it('초점이 빠지거나 붙여넣거나 조합 방식으로 바뀌면 먼저 확정한다', () => {
    expect(mac([put('ㄱ'), fix('가'), { t: 'blur' }]).out.slice(2)).toEqual([{ o: 'commit', text: '가' }, { o: 'clear' }]);
    expect(mac([put('ㄱ'), { t: 'paste', text: '글' }]).out.slice(1)).toEqual([{ o: 'commit', text: 'ㄱ' }, { o: 'clear' }, { o: 'paste', text: '글' }]);
    expect(mac([put('ㄱ'), start, upd('ㅏ'), end('ㅏ')]).out.slice(1)).toEqual([
      { o: 'commit', text: 'ㄱ' }, { o: 'compose', text: 'ㅏ' }, { o: 'commit', text: 'ㅏ' }, { o: 'clear' },
    ]);
  });

  it('들고 있는 글자 없이 고쳐 쓰기가 오면 새 글자로 받는다(글이 사라지지 않게)', () => {
    expect(mac([fix('가'), put('나')]).out).toEqual([{ o: 'compose', text: '가' }, { o: 'commit', text: '가' }, { o: 'compose', text: '나' }]);
  });

  it('한글 한 글자가 아닌 것은 지금처럼 바로 넣는다', () => {
    const r = mac([put('ㄱ'), put('1'), put('안녕'), put('a')]);
    expect(r.out.slice(1)).toEqual([{ o: 'commit', text: 'ㄱ' }, { o: 'clear' }, { o: 'type', text: '1' }, { o: 'type', text: '안녕' }, { o: 'type', text: 'a' }]);
    expect(r.prevent).toEqual([false, true, true, true]);
  });

  it('다른 곳(우분투)에서는 한글도 바로 넣는다', () => {
    expect(run([put('가')]).out).toEqual([{ o: 'type', text: '가' }]);
    expect(run([fix('가')]).out).toEqual([]);
  });
});

// 입력 상태 기계 (DOM과 무관한 순수 함수). 규칙의 근거: docs/dev/M2-조사.md 7.2~7.3.
// 숨은 textarea에서 온 사건을 받아, 편집 세션이 할 일(ImeOut)로 바꿔 준다.
//
// 맥의 두벌식은 두 가지로 글을 넣는다(scripts/mac-ime의 기록). 조합 사건으로 넣거나, 글자를 칸에 바로 넣고(insertText) 그 자리를
// 고쳐 쓴다(insertReplacementText). 어느 쪽인지는 입력기가 정하고 치는 도중에도 바뀐다. 고쳐 쓰는 동안의 글자는 칸에 둔 채
// `held`로 들고 조합처럼 미리 보이다가, 다음 글자나 입력기가 놓은 글쇠가 오면 확정한다. 그사이 칸을 비우거나 막으면 입력기가
// 제 글자를 찾지 못해 글이 사라진다.

export type InputEv =
  | { t: 'compositionstart' } | { t: 'compositionupdate'; data: string } | { t: 'compositionend'; data: string }
  | { t: 'beforeinput'; inputType: string; data: string | null; isComposing: boolean }
  | { t: 'input'; inputType: string; isComposing: boolean }
  | { t: 'keydown'; key: string; keyCode: number; isComposing: boolean }
  | { t: 'paste'; text: string } | { t: 'blur' }
  | { t: 'settle'; erase: boolean }; // 들고 있는 글자를 끝맺는 글쇠(`settles`). erase: 그 글자를 지운다

export type ImeOut =
  | { o: 'compose'; text: string; erased?: true } // 미리보기 갱신("" = 취소, erased: 글쇠로 지웠다)
  | { o: 'commit'; text: string }    // 확정 글자
  | { o: 'type'; text: string }      // 입력기를 거치지 않은 글자
  | { o: 'paste'; text: string }
  | { o: 'key'; e: { key: string; keyCode: number } } // editKeys로 넘길 글쇠
  | { o: 'clear' };                  // textarea 비우기

export interface ImeState {
  composing: boolean;
  preview: string;
  /** 맥의 고쳐 쓰기: 칸에 있고 아직 확정하지 않은 글자. 없으면 ''. */
  held: string;
  /** 마지막 미리보기 뒤에 입력기가 쓴 글쇠(229)가 왔다: 뒤따르는 확정은 입력기의 것이다. */
  keyed: boolean;
  /** 이미 넣은 글. 새 조합 없이 같은 글로 한 번 더 온 확정은 버린다. 없으면 ''. */
  again: string;
}

export function initialIme(): ImeState {
  return { composing: false, preview: '', held: '', keyed: false, again: '' };
}

/** 고쳐 쓰기로 들어오는 글자(한글 음절이나 자모 하나). */
const HANGUL = /^[\u1100-\u11ff\u3131-\u318e\ua960-\ua97f\uac00-\ud7a3\ud7b0-\ud7ff]$/;
const BARE_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'Fn']);

/** 이 글쇠가 고쳐 쓰던 글자를 끝맺는가. 229는 입력기가 쓴 글쇠이고, 꾸밈 글쇠만 누른 것은 된소리를 치는 중일 수 있다. */
export function settles(e: { key: string; keyCode: number; ctrlKey: boolean; metaKey: boolean }): boolean {
  return !BARE_KEYS.has(e.key) && (e.keyCode !== 229 || e.ctrlKey || e.metaKey);
}

interface Step { s: ImeState; out: ImeOut[]; preventDefault: boolean }

/** `inPlace`: 입력기가 글자를 고쳐 쓰는 곳인가(맥). */
export function stepIme(s: ImeState, ev: InputEv, inPlace = false): Step {
  if (inPlace && ev.t === 'beforeinput' && !ev.isComposing && ev.data !== null && HANGUL.test(ev.data)) {
    const next = ev.inputType === 'insertText';
    if (next || ev.inputType === 'insertReplacementText') {
      const done: ImeOut[] = next && s.held !== '' ? [{ o: 'commit', text: s.held }] : [];
      return { s: { ...s, held: ev.data }, out: [...done, { o: 'compose', text: ev.data }], preventDefault: false };
    }
  }
  if (s.held === '' || !ends(ev)) return step(s, ev);
  const free = { ...s, held: '' };
  if (ev.t === 'settle' && ev.erase) return { s: free, out: [{ o: 'compose', text: '', erased: true }, { o: 'clear' }], preventDefault: true };
  const r = step(free, ev);
  const done: ImeOut[] = [{ o: 'commit', text: s.held }];
  // 조합이 시작되는 칸은 비우지 않는다(조합이 끝날 때 비운다).
  if (ev.t !== 'compositionstart') done.push({ o: 'clear' });
  return { ...r, out: [...done, ...r.out] };
}

/** 들고 있는 글자를 끝맺는 사건인가. 글쇠는 `settle`로 온다. */
function ends(ev: InputEv): boolean {
  if (ev.t === 'beforeinput') return !ev.isComposing && (ev.inputType === 'insertText' || ev.inputType === 'insertReplacementText');
  return ev.t === 'settle' || ev.t === 'paste' || ev.t === 'blur' || ev.t === 'compositionstart';
}

function step(s: ImeState, ev: InputEv): Step {
  const same = (out: ImeOut[] = [], preventDefault = false): Step => ({ s, out, preventDefault });
  switch (ev.t) {
    case 'compositionstart':
      return { s: { ...s, composing: true, preview: '', again: '' }, out: [], preventDefault: false };
    case 'compositionupdate':
      // start 없이 update만 와도(미리보기 꺼진 쪽) 조합 중으로 본다.
      return { s: { ...s, composing: true, preview: ev.data, keyed: false, again: ev.data === '' ? s.again : '' }, out: [{ o: 'compose', text: ev.data }], preventDefault: false };
    case 'compositionend': {
      const next = { ...s, composing: false, preview: '' };
      if (ev.data !== '') {
        if (ev.data === s.again) return { s: { ...next, keyed: false, again: '' }, out: [{ o: 'clear' }], preventDefault: false };
        // 확정. 조합 중이었는지와 무관하게 한 번. 글쇠 없이 왔으면 웹킷이 스스로 확정한 것이라, 입력기가 같은 글을 늦게 또 보낼 수
        // 있다(docs/dev/M2-조사.md 7.6).
        const again = s.keyed ? '' : ev.data;
        return { s: { ...next, keyed: false, again }, out: [{ o: 'commit', text: ev.data }, { o: 'clear' }], preventDefault: false };
      }
      // 빈 끝: 취소. ibus는 확정 앞에 빈 끝을 하나 더 보내므로 조합 중일 때만 미리보기를 비운다.
      return { s: next, out: s.composing ? [{ o: 'compose', text: '' }] : [], preventDefault: false };
    }
    case 'input':
      // insertCompositionText·deleteCompositionText·insertFromComposition 등은 모두 무시.
      return same();
    case 'beforeinput':
      if (ev.inputType === 'insertText' && !ev.isComposing) {
        if (ev.data === null || ev.data === '') return same([], true);
        return same([{ o: 'type', text: ev.data }], true);
      }
      if (ev.inputType === 'insertFromPaste') return same([], true); // 붙여넣기는 paste 사건이 처리
      return same();
    case 'paste':
      return same(ev.text === '' ? [] : [{ o: 'paste', text: ev.text }], true);
    case 'keydown':
      if (ev.keyCode === 229) return { s: { ...s, keyed: true }, out: [], preventDefault: false };
      if (ev.isComposing) return same();
      return same([{ o: 'key', e: { key: ev.key, keyCode: ev.keyCode } }]);
    case 'blur':
    case 'settle':
      // WebKitGTK가 확정 compositionend를 먼저 보내므로 여기서는 하지 않는다.
      return same();
  }
}

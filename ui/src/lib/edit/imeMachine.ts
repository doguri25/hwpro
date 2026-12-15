// 입력 상태 기계 (DOM과 무관한 순수 함수). 규칙의 근거: docs/dev/M2-조사.md 7.2~7.3.
// 숨은 textarea에서 온 사건을 받아, 편집 세션이 할 일(ImeOut)로 바꿔 준다.

export type InputEv =
  | { t: 'compositionstart' } | { t: 'compositionupdate'; data: string } | { t: 'compositionend'; data: string }
  | { t: 'beforeinput'; inputType: string; data: string | null; isComposing: boolean }
  | { t: 'input'; inputType: string; isComposing: boolean }
  | { t: 'keydown'; key: string; keyCode: number; isComposing: boolean }
  | { t: 'paste'; text: string } | { t: 'blur' };

export type ImeOut =
  | { o: 'compose'; text: string }   // 미리보기 갱신("" = 취소)
  | { o: 'commit'; text: string }    // 확정 글자
  | { o: 'type'; text: string }      // 입력기를 거치지 않은 글자
  | { o: 'paste'; text: string }
  | { o: 'key'; e: { key: string; keyCode: number } } // editKeys로 넘길 글쇠
  | { o: 'clear' };                  // textarea 비우기

export interface ImeState { composing: boolean; preview: string }

export function initialIme(): ImeState {
  return { composing: false, preview: '' };
}

interface Step { s: ImeState; out: ImeOut[]; preventDefault: boolean }

export function stepIme(s: ImeState, ev: InputEv): Step {
  const same = (out: ImeOut[] = [], preventDefault = false): Step => ({ s, out, preventDefault });
  switch (ev.t) {
    case 'compositionstart':
      return { s: { composing: true, preview: '' }, out: [], preventDefault: false };
    case 'compositionupdate':
      // start 없이 update만 와도(미리보기 꺼진 쪽) 조합 중으로 본다.
      return { s: { composing: true, preview: ev.data }, out: [{ o: 'compose', text: ev.data }], preventDefault: false };
    case 'compositionend': {
      const next = { composing: false, preview: '' };
      if (ev.data !== '') {
        // 확정. 조합 중이었는지와 무관하게 한 번.
        return { s: next, out: [{ o: 'commit', text: ev.data }, { o: 'clear' }], preventDefault: false };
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
      if (ev.isComposing || ev.keyCode === 229) return same();
      return same([{ o: 'key', e: { key: ev.key, keyCode: ev.keyCode } }]);
    case 'blur':
      // WebKitGTK가 확정 compositionend를 먼저 보내므로 여기서는 하지 않는다.
      return same();
  }
}

import { describe, expect, test } from 'vitest';
import { docCaps } from '../format/docCaps';
import { canLook, inlineMark, isMarkCmdName, onlyMarks } from './inlineMarks';

/** 한 글자씩 친 것으로 보고 처음 완성된 표시의 (열쇠, 안쪽 글, 친 글자 수)를 준다. */
function typedOne(text: string): [string, string, string] | null {
  for (let i = 0; i < text.length; i++) {
    const m = inlineMark(text.slice(0, i), text[i]);
    if (m) return [m.key, Array.from(text).slice(m.open + m.size, m.end - m.size).join(''), text.slice(0, i + 1)];
  }
  return null;
}

describe('inlineMark', () => {
  test('닫는 기호를 친 때 완성된다', () => {
    expect(typedOne('**굵게**')).toEqual(['bold', '굵게', '**굵게**']);
    expect(typedOne('앞 *기운 글* 뒤')).toEqual(['italic', '기운 글', '앞 *기운 글*']);
    expect(typedOne('앞 `a*b*c` 뒤')).toEqual(['code', 'a*b*c', '앞 `a*b*c`']);
    expect(typedOne('이것은**굵게**')).toEqual(['bold', '굵게', '이것은**굵게**']);
    expect(typedOne('("**말**")')).toEqual(['bold', '말', '("**말**']);
    expect(typedOne('😀 *가*')).toEqual(['italic', '가', '😀 *가*']);
  });

  test('곱하기·별표·막은 기호·빈 것은 글로 둔다', () => {
    for (const t of ['2*3*4', '2**3**4', '가*나*', '* 가 *', '** 가**', '**가 **', '****', '**', '``', '` `', '\\*가*', '\\**가**', '\\`가`', '*가\\*', '`가 *나* 다', '***가***']) {
      expect(typedOne(t), t).toBeNull();
    }
  });

  test('한 번에 온 글에서는 처음 완성된 것까지의 길이를 준다', () => {
    expect(inlineMark('앞 *', '*글** 뒤 *둘*')).toEqual({ key: 'bold', size: 2, open: 2, end: 7, typed: 4 });
    expect(inlineMark('**글**', ' 뒤')).toBeNull(); // 이미 있던 기호는 다시 보지 않는다.
  });

  test('마크다운에 적을 수 있는 이름과 값', () => {
    expect(['굵게', '기울임', '취소선', '밑줄', '크기'].map(isMarkCmdName)).toEqual([true, true, true, false, false]);
    expect(onlyMarks({ bold: true, strike: false, size: null })).toBe(true);
    expect(onlyMarks({ bold: true, size: 1200 })).toBe(false);
  });

  test('형식마다 보낼 수 있는 모양 명령', () => {
    const names = ['굵게', '밑줄', '크기', '글꼴', '형광펜', '장평', '가운데', '줄간격', '스타일', ''];
    const of = (format: string) => names.filter((n) => canLook(docCaps(format), n));
    expect(of('md')).toEqual(['굵게']);
    expect(of('odt')).toEqual(names.slice(0, 6));
    expect(of('hwpx')).toEqual(names);
  });
});

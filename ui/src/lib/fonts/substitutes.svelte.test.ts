import { describe, expect, it } from 'vitest';
import { familiesOf, ro, shownFont, FontSubs } from './substitutes.svelte';

const has = (...names: string[]) => (n: string) => names.includes(n);
const same = (...names: string[]) => names.map((name) => ({ name, drawn: name }));

describe('대체 글꼴', () => {
  it('font-family 목록을 읽는다(따옴표와 역슬래시 포함)', () => {
    expect(familiesOf("'함초롬바탕','Haansoft Batang','Tom\\'s, Hand',serif")).toEqual(['함초롬바탕', 'Haansoft Batang', "Tom's, Hand", 'serif']);
  });

  it('조사를 받침에 맞춘다', () => {
    expect([ro('본명조'), ro('본고딕'), ro('바탕(앱에 든 무료 글꼴)'), ro('Pretendard(앱에 든 글꼴)')]).toEqual(['로', '으로', '으로', '로']);
  });

  it('적힌 글꼴이 없으면 목록에서 처음 있는 글꼴을 말한다', () => {
    expect(shownFont(['함초롬바탕', 'Haansoft Batang', 'Batang', 'serif'], has('Batang'))).toBe('바탕(앱에 든 무료 글꼴)');
    expect(shownFont(['휴먼명조', 'Noto Serif CJK KR', 'serif'], has('Noto Serif CJK KR'))).toBe('본명조');
    expect(shownFont(['없는글꼴', 'serif'], has())).toBe('시스템 기본 글꼴');
  });

  it('적힌 글꼴이 있거나 같은 이름의 앱 글꼴이면 세지 않는다', () => {
    expect(shownFont(['함초롬바탕', 'serif'], has('함초롬바탕'))).toBeNull();
    expect(shownFont(['바탕', 'Batang', 'serif'], has('Batang'))).toBeNull();
    expect(shownFont(['Gulim', 'serif'], has('Gulim'))).toBeNull();
  });

  it('그린 쪽에서 쓰인 글꼴만 문서마다 모은다', () => {
    const subs = new FontSubs(has('Batang'));
    const page = (...families: string[]) => {
      const root = document.createElement('div');
      for (const f of families) {
        const t = document.createElement('text');
        t.setAttribute('font-family', f);
        root.append(t);
      }
      return root;
    };
    subs.seen('a', page("'함초롬바탕','Batang',serif", "'함초롬바탕','Batang',serif", "'Batang',serif"));
    subs.seen('a', page("'휴먼명조',serif"));
    // 문서 글꼴을 아직 모르면 아무것도 말하지 않는다.
    expect(subs.list('a')).toEqual([]);
    expect(subs.count('a')).toBe(2);
    subs.docFonts('a', same('함초롬바탕', '휴먼명조'));
    expect(subs.list('a')).toEqual([
      { name: '함초롬바탕', shown: '바탕(앱에 든 무료 글꼴)' },
      { name: '휴먼명조', shown: '시스템 기본 글꼴' },
    ]);
    expect(subs.list('b')).toEqual([]);
  });

  it('문서 글꼴 표에 없는 이름(그리는 쪽이 바꿔 쓴 이름)은 보이지 않는다', () => {
    const subs = new FontSubs(has('Batang'));
    const root = document.createElement('div');
    for (const f of ["'Palatino Linotype','Batang',serif", "'Haansoft Batang','한컴바탕','Batang',serif", "'함초롬바탕','Batang',serif"]) {
      const t = document.createElement('text');
      t.setAttribute('font-family', f);
      root.append(t);
    }
    subs.seen('a', root);
    subs.docFonts('a', same('함초롬바탕'));
    expect(subs.list('a').map((x) => x.name)).toEqual(['함초롬바탕']);
  });

  it('그릴 때 이름이 바뀌는 글꼴은 문서에 적힌 이름으로 알린다', () => {
    const subs = new FontSubs(has('Batang'));
    const root = document.createElement('div');
    for (const f of ["'HY신명조','Batang',serif", "'HY견고딕',sans-serif"]) {
      const t = document.createElement('text');
      t.setAttribute('font-family', f);
      root.append(t);
    }
    subs.seen('a', root);
    // 두 이름이 한 글꼴로 그려질 수 있다(둘 다 글에 쓰인 때. 쓰지 않는 이름은 핵심부가 보내지 않는다). HY견고딕은 문서에 없다.
    subs.docFonts('a', [{ name: '신명 중명조', drawn: 'HY신명조' }, { name: '신명 태명조', drawn: 'HY신명조' }]);
    expect(subs.list('a')).toEqual(['신명 중명조', '신명 태명조'].map((name) => ({ name, shown: '바탕(앱에 든 무료 글꼴)' })));
  });
});

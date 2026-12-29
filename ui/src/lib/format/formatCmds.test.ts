import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { filterItems } from '../chrome/commandList';
import { FIXED_FONTS } from '../protocol';
import type { CharMix, CharVals, DocCatalog, FormatState, ParaMix, ParaVals, TextPos } from '../protocol';
import {
  FORMAT_COMMANDS,
  actionCmd,
  buildCmd,
  commandItems,
  isFormatCmdName,
  pickItem,
  stepCmd,
  type FormatSel,
} from './formatCmds';
import { FORMAT_TEXT } from './formatText';
import { withPending } from './pending';
import { FORMAT_KEYS } from './shortcuts';
import { SHADES } from './units';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const RANGE: FormatSel = { start: pos(0, 0), end: pos(1, 3) };
const CARET: FormatSel = { start: pos(0, 2), end: pos(0, 2) };

const CV: CharVals = { font: '함초롬바탕', size: 1000, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100, strike: false, shade: 'none' };
const PV: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
function st(o: { chars?: Partial<CharMix>; first?: Partial<CharVals>; paras?: Partial<ParaMix>; pfirst?: Partial<ParaVals>; style?: number | null; locked?: boolean } = {}): FormatState {
  return {
    docId: 'd1', revision: 1,
    chars: { ...CV, ...o.chars }, charsFirst: { ...CV, ...o.first },
    paras: { ...PV, ...o.paras }, parasFirst: { ...PV, ...o.pfirst },
    style: o.style === undefined ? 0 : o.style, locked: o.locked ?? false, pageBreak: false,
  };
}
const CAT: DocCatalog = {
  docId: 'd1', revision: 1,
  styles: [{ id: 0, name: '본문' }, { id: 1, name: '제목 1' }, { id: 2, name: '제목 2' }],
  fonts: ['함초롬바탕', ...FIXED_FONTS.filter((f) => f !== '함초롬바탕')],
  docFonts: [],
  colors: ['#c00000'], bullet: 1, numbering: 2, fontAddable: true,
};

describe('size', () => {
  test('size parse and range text', () => {
    expect(buildCmd('크기', '12.5', RANGE, st(), CAT)).toMatchObject({
      cmd: { kind: 'FormatChars', start: RANGE.start, end: RANGE.end, props: { size: 1250 } },
    });
    expect(buildCmd('크기', '0', RANGE, st(), CAT)).toEqual({ error: '크기는 1pt부터 4096pt까지 넣을 수 있습니다.' });
    expect(buildCmd('크기', '', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.sizeRange });
    expect(buildCmd('크기', '4097', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.sizeRange });
    expect(buildCmd('크기', '4096', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { size: 409_600 } } });
    expect(buildCmd('크기', '1', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { size: 100 } } });
  });
  test('say reads the size', () => {
    expect(buildCmd('크기', '12', RANGE, st(), CAT)).toMatchObject({ say: '크기 12pt' });
  });
});

describe('font', () => {
  test('font name with spaces', () => {
    expect(buildCmd('글꼴', '맑은 고딕', RANGE, st(), CAT)).toMatchObject({ cmd: { kind: 'FormatChars', props: { font: '맑은 고딕' } } });
    expect(buildCmd('글꼴', '  맑은 고딕  ', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { font: '맑은 고딕' } } });
    expect(buildCmd('글꼴', '없는것', RANGE, st(), CAT)).toEqual({
      error: '그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.',
    });
    expect(buildCmd('글꼴', '', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.fontNotFound });
  });
  test('loose match only when exactly one', () => {
    expect(buildCmd('글꼴', '맑은고딕', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { font: '맑은 고딕' } } });
    const dup: DocCatalog = { ...CAT, fonts: ['Arial', 'ARIAL', 'Arial Black'] };
    expect(buildCmd('글꼴', 'arial', RANGE, st(), dup)).toEqual({ error: FORMAT_TEXT.fontNotFound });
    expect(buildCmd('글꼴', 'Arial', RANGE, st(), dup)).toMatchObject({ cmd: { props: { font: 'Arial' } } });
    expect(buildCmd('글꼴', 'ARIAL', RANGE, st(), dup)).toMatchObject({ cmd: { props: { font: 'ARIAL' } } });
  });
  test('without catalog the name goes to the backend as is', () => {
    expect(buildCmd('글꼴', '아무거나', RANGE, st(), null)).toMatchObject({ cmd: { props: { font: '아무거나' } } });
  });
});

describe('color', () => {
  test('color names and hex', () => {
    expect(buildCmd('색', '빨강', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { color: '#ff0000' } } });
    expect(buildCmd('색', '#C00000', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { color: '#c00000' } } });
    expect(buildCmd('색', '#abc', RANGE, st(), CAT)).toEqual({
      error: '색은 이름(검정·빨강·파랑·초록·회색·흰색)이나 #rrggbb로 넣을 수 있습니다.',
    });
    expect(buildCmd('색', '', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.colorUnreadable });
  });
});

describe('spacing and ratio', () => {
  test('ranges', () => {
    expect(buildCmd('자간', '-50', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { spacing: -50 } } });
    expect(buildCmd('자간', '50%', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { spacing: 50 } } });
    expect(buildCmd('자간', '51', RANGE, st(), CAT)).toEqual({ error: '자간은 -50%부터 50%까지 넣을 수 있습니다.' });
    expect(buildCmd('장평', '49', RANGE, st(), CAT)).toEqual({ error: '장평은 50%부터 200%까지 넣을 수 있습니다.' });
    expect(buildCmd('장평', '200', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { ratio: 200 } } });
  });
});

describe('toggle rule', () => {
  test('toggle rule mixed turns on', () => {
    expect(buildCmd('굵게', '', RANGE, st({ chars: { bold: null } }), CAT)).toMatchObject({ cmd: { props: { bold: true } }, say: '굵게 켬' });
    expect(buildCmd('굵게', '', RANGE, st({ chars: { bold: true } }), CAT)).toMatchObject({ cmd: { props: { bold: false } }, say: '굵게 끔' });
    expect(buildCmd('굵게', '', RANGE, st({ chars: { bold: false } }), CAT)).toMatchObject({ cmd: { props: { bold: true } } });
    expect(buildCmd('기울임', '', RANGE, st({ chars: { italic: true } }), CAT)).toMatchObject({ cmd: { props: { italic: false } }, say: '기울임 끔' });
    expect(buildCmd('밑줄', '', RANGE, st({ chars: { underline: null } }), CAT)).toMatchObject({ cmd: { props: { underline: true } } });
  });
  test('켬과 끔을 적으면 뒤집지 않고 그대로 한다', () => {
    for (const [name, key] of [['굵게', 'bold'], ['기울임', 'italic'], ['밑줄', 'underline'], ['취소선', 'strike']] as const) {
      for (const now of [true, false, null]) {
        const put = (arg: string) => buildCmd(name, arg, RANGE, st({ chars: { [key]: now } }), CAT);
        for (const arg of ['끔', ' 끄기 ', '없음']) expect(put(arg), `${name} ${arg} ${now}`).toMatchObject({ cmd: { props: { [key]: false } }, say: `${name} 끔` });
        for (const arg of ['켬', '켜기']) expect(put(arg), `${name} ${arg} ${now}`).toMatchObject({ cmd: { props: { [key]: true } }, say: `${name} 켬` });
        expect(put('빨강')).toEqual({ error: FORMAT_TEXT.switchUnreadable });
      }
    }
    for (const [name, head] of [['글머리표', 'bullet'], ['번호', 'number']] as const) {
      for (const now of [head, 'none', null] as const) {
        const put = (arg: string) => buildCmd(name, arg, RANGE, st({ paras: { head: now } }), CAT);
        expect(put('끔')).toMatchObject({ cmd: { props: { head: { kind: 'off' } } }, say: `${name} 끔` });
        expect(put('켬')).toMatchObject({ cmd: { props: { head: { kind: head } } }, say: `${name} 켬` });
        expect(put('3')).toEqual({ error: FORMAT_TEXT.switchUnreadable });
      }
    }
  });
  test('no state yet turns on', () => {
    expect(buildCmd('굵게', '', RANGE, null, null)).toMatchObject({ cmd: { props: { bold: true } } });
  });
});

describe('caret means pending, not a command', () => {
  test('char commands become pending next-text shape', () => {
    expect(buildCmd('굵게', '', CARET, st(), CAT)).toEqual({ pending: { bold: true }, say: '굵게 켬' });
    expect(buildCmd('크기', '14', CARET, st(), CAT)).toMatchObject({ pending: { size: 1400 } });
  });
  test('para commands still go to the caret paragraph', () => {
    expect(buildCmd('가운데', '', CARET, st(), CAT)).toMatchObject({ cmd: { kind: 'FormatParas', start: CARET.start, end: CARET.end } });
  });
  test('errors stay errors on a caret', () => {
    expect(buildCmd('크기', '0', CARET, st(), CAT)).toEqual({ error: FORMAT_TEXT.sizeRange });
  });
});

describe('align', () => {
  test.each([
    ['왼쪽', 'left', '왼쪽 정렬'],
    ['가운데', 'center', '가운데 정렬'],
    ['오른쪽', 'right', '오른쪽 정렬'],
    ['양쪽', 'justify', '양쪽 정렬'],
    ['배분', 'distribute', '배분 정렬'],
    ['나눔', 'split', '나눔 정렬'],
  ] as const)('%s', (name, align, say) => {
    expect(buildCmd(name, '', RANGE, st(), CAT)).toEqual({
      cmd: { kind: 'FormatParas', start: RANGE.start, end: RANGE.end, props: { align } }, say,
    });
  });
});

describe('line spacing, indent, margins', () => {
  test('line spacing pt is fixed', () => {
    expect(buildCmd('줄간격', '20pt', RANGE, st(), CAT)).toMatchObject({ cmd: { kind: 'FormatParas', props: { lineSpacing: { kind: 'fixed', value: 2000 } } } });
    expect(buildCmd('줄간격', '160', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'percent', value: 160 } } } });
    expect(buildCmd('줄간격', '501', RANGE, st(), CAT)).toEqual({ error: '줄 간격은 0%부터 500%까지 넣을 수 있습니다.' });
    expect(buildCmd('줄간격', '4097pt', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.linePctRange });
  });
  test('indent negative is hanging', () => {
    expect(buildCmd('들여쓰기', '10', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { indent: 1000 } } });
    expect(buildCmd('들여쓰기', '-10', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { indent: -1000 } } });
    expect(buildCmd('들여쓰기', '-201', RANGE, st(), CAT)).toEqual({ error: '들여쓰기는 -200pt부터 200pt까지 넣을 수 있습니다.' });
  });
  test('margins carry their own names in the range text', () => {
    expect(buildCmd('왼여백', '12', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { marginLeft: 1200 } } });
    expect(buildCmd('오른여백', '12', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { marginRight: 1200 } } });
    expect(buildCmd('문단위', '5', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { spaceBefore: 500 } } });
    expect(buildCmd('문단아래', '5', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { spaceAfter: 500 } } });
    expect(buildCmd('왼여백', '-1', RANGE, st(), CAT)).toEqual({ error: '왼쪽 여백은 0pt부터 200pt까지 넣을 수 있습니다.' });
    expect(buildCmd('오른여백', '201', RANGE, st(), CAT)).toEqual({ error: '오른쪽 여백은 0pt부터 200pt까지 넣을 수 있습니다.' });
    expect(buildCmd('문단위', '201', RANGE, st(), CAT)).toEqual({ error: '문단 위 간격은 0pt부터 200pt까지 넣을 수 있습니다.' });
    expect(buildCmd('문단아래', '201', RANGE, st(), CAT)).toEqual({ error: '문단 아래 간격은 0pt부터 200pt까지 넣을 수 있습니다.' });
  });
});

describe('bullets, numbering, level', () => {
  test('bullet toggle uses catalog id', () => {
    expect(buildCmd('글머리표', '', RANGE, st(), CAT)).toMatchObject({ cmd: { kind: 'FormatParas', props: { head: { kind: 'bullet', value: 1 } } }, say: '글머리표 켬' });
    expect(buildCmd('번호', '', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'number', value: 2 } } }, say: '번호 켬' });
    expect(buildCmd('글머리표', '', RANGE, st(), { ...CAT, bullet: null })).toEqual({ error: '이 문서에는 글머리표 모양이 없습니다.' });
    expect(buildCmd('번호', '', RANGE, st(), { ...CAT, numbering: null })).toEqual({ error: '이 문서에는 번호 모양이 없습니다.' });
  });
  test('all bullet turns off even without a bullet shape', () => {
    const s = st({ paras: { head: 'bullet' } });
    expect(buildCmd('글머리표', '', RANGE, s, { ...CAT, bullet: null })).toMatchObject({ cmd: { props: { head: { kind: 'off' } } }, say: '글머리표 끔' });
    expect(buildCmd('글머리표', '', RANGE, s, CAT)).toMatchObject({ cmd: { props: { head: { kind: 'off' } } } });
    expect(buildCmd('번호', '', RANGE, st({ paras: { head: 'number' } }), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'off' } } } });
  });
  test('mixed or other heads turn on; the other kind replaces', () => {
    expect(buildCmd('글머리표', '', RANGE, st({ paras: { head: null } }), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'bullet', value: 1 } } } });
    expect(buildCmd('번호', '', RANGE, st({ paras: { head: 'bullet' } }), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'number', value: 2 } } } });
  });
  test('level n is sent as n-1', () => {
    expect(buildCmd('수준', '1', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'level', value: 0 } } } });
    expect(buildCmd('수준', '7', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { head: { kind: 'level', value: 6 } } }, say: '수준 7' });
    expect(buildCmd('수준', '0', RANGE, st(), CAT)).toEqual({ error: '수준은 1부터 7까지 넣을 수 있습니다.' });
    expect(buildCmd('수준', '8', RANGE, st(), CAT)).toEqual({ error: FORMAT_TEXT.levelRange });
  });
});

describe('style', () => {
  test('style by name', () => {
    expect(buildCmd('스타일', '본문', RANGE, st(), CAT)).toEqual({
      cmd: { kind: 'ApplyStyle', start: RANGE.start, end: RANGE.end, style: 0 }, say: '스타일 본문',
    });
    expect(buildCmd('스타일', '제목 2', RANGE, st(), CAT)).toMatchObject({ cmd: { style: 2 } });
    expect(buildCmd('스타일', '제목2', RANGE, st(), CAT)).toMatchObject({ cmd: { style: 2 } });
    expect(buildCmd('스타일', '없는 스타일', RANGE, st(), CAT)).toEqual({ error: '그런 스타일이 없습니다. 목록에서 골라 주세요.' });
  });
  test('style on a caret is a command, not pending', () => {
    expect(buildCmd('스타일', '본문', CARET, st(), CAT)).toMatchObject({ cmd: { kind: 'ApplyStyle' } });
  });
  test('no catalog cannot resolve a style', () => {
    expect(buildCmd('스타일', '본문', RANGE, st(), null)).toEqual({ error: FORMAT_TEXT.styleNotFound });
  });
});

describe('형광펜', () => {
  const pen = (arg: string, s = st(), sel = RANGE) => buildCmd('형광펜', arg, sel, s, CAT);
  test('이름이나 #rrggbb로 칠한다', () => {
    expect(pen('노랑')).toMatchObject({ cmd: { kind: 'FormatChars', props: { shade: '#ffff00' } }, say: '형광펜 노랑' });
    expect(pen(' #CDF2E4 ')).toMatchObject({ cmd: { props: { shade: '#cdf2e4' } }, say: '형광펜 연두' });
    expect(pen('#12ab34')).toMatchObject({ cmd: { props: { shade: '#12ab34' } }, say: '형광펜 #12ab34' });
    expect(SHADES.map((c) => c.name)).toEqual(['노랑', '연두', '하늘', '분홍', '주황', '회색']);
  });
  test('회색은 글자 색의 회색과 다른 옅은 회색이다', () => {
    expect(pen('회색')).toMatchObject({ cmd: { props: { shade: '#d9d9d9' } } });
    expect(buildCmd('색', '회색', RANGE, st(), CAT)).toMatchObject({ cmd: { props: { color: '#808080' } } });
  });
  test('검정·흰색과 모르는 말은 보내지 않고 까닭을 말한다', () => {
    for (const bad of ['', '검정', '흰색', '#000000', '#FFFFFF', '빨강', '#fff', 'none']) expect(pen(bad), bad).toEqual({ error: FORMAT_TEXT.shadeUnreadable });
  });
  test('없음은 지우고, 지울 것이 없으면 그렇게 말한다', () => {
    expect(pen('없음')).toMatchObject({ cmd: { props: { shade: 'none' } }, say: '형광펜을 지웠습니다.', same: '지울 형광펜이 없습니다.' });
  });
  test('커서만 있으면: 칠한 글 안은 그 칠을 지우고, 가장자리는 다음 글만, 칠이 없으면 아무 일도 하지 않는다', () => {
    const yellow = st({ chars: { shade: '#ffff00' } });
    expect(pen('없음', { ...yellow, shadeRun: [1, 4] }, CARET)).toEqual({
      cmd: { kind: 'FormatChars', start: pos(0, 1), end: pos(0, 4), props: { shade: 'none' } }, own: true, say: '형광펜을 지웠습니다.', same: '지울 형광펜이 없습니다.',
    });
    expect(pen('없음', yellow, CARET)).toEqual({ pending: { shade: 'none' }, say: FORMAT_TEXT.shadeOffNext });
    expect(pen('없음', st(), CARET)).toEqual({ error: FORMAT_TEXT.noShadeHere });
    // 형광펜을 쌓아 둔 채면 칠한 글 안이라도 쌓은 것만 거둔다.
    expect(pen('없음', withPending({ ...yellow, shadeRun: [1, 4] }, { shade: '#ffcfe1' })!, CARET)).toMatchObject({ pending: { shade: 'none' } });
    expect(withPending({ ...yellow, shadeRun: [1, 4] }, { bold: true })).toMatchObject({ shadeRun: [1, 4] });
  });
  test('한컴에서 칠한 형광펜은 지우지 못한다고 말한다', () => {
    const marked = (chars: Partial<CharMix> = {}): FormatState => ({ ...st({ chars }), penMark: true });
    expect(pen('없음', marked())).toMatchObject({ cmd: { props: { shade: 'none' } }, say: `형광펜을 지웠습니다. ${FORMAT_TEXT.penMark}`, same: FORMAT_TEXT.penMark });
    expect(pen('없음', marked(), CARET)).toEqual({ error: FORMAT_TEXT.penMark });
    const now = (s: FormatState) => [commandItems(s, CAT, '/').find((i) => i.name === '형광펜')!.value, commandItems(s, null, '/형광펜 ').filter((i) => i.value).map((i) => i.name)];
    expect(now(marked())).toEqual(['한컴에서 칠함', []]);
    expect(now(marked({ shade: '#ffff00' }))).toEqual(['노랑', ['형광펜 노랑']]);
  });
  test('목록의 지금 값', () => {
    const row = (shade: string | null) => commandItems(st({ chars: { shade } }), CAT, '/').find((i) => i.name === '형광펜')!;
    expect(['#ffff00', '#12ab34', null, 'none'].map((x) => row(x).value)).toEqual(['노랑', '#12ab34', '여러 값', '없음']);
    expect(row('none')).toMatchObject({ hint: '이름 또는 #rrggbb, 없음' });
    expect(pickItem(row('none'))).toEqual({ fill: '/형광펜 ' });
  });
  test('후보는 문서 목록을 기다리지 않고, 지금 색에 켬이 붙는다', () => {
    const rows = commandItems(st({ chars: { shade: '#ffff00' } }), null, '/형광펜 ');
    expect(rows.map((i) => [i.name, i.value])).toEqual([
      ['형광펜 노랑', '켬'], ['형광펜 연두', undefined], ['형광펜 하늘', undefined], ['형광펜 분홍', undefined],
      ['형광펜 주황', undefined], ['형광펜 회색', undefined], ['형광펜 없음', undefined],
    ]);
    expect(filterItems(rows, '/형광펜 분').map((i) => i.name)).toEqual(['형광펜 분홍']);
    expect(pickItem(rows[0])).toEqual({ run: { name: '형광펜', arg: '노랑' } });
    expect(commandItems(st(), null, '/형광펜 ').at(-1)).toMatchObject({ name: '형광펜 없음', value: '켬' });
    expect(commandItems(st({ locked: true }), CAT, '/형광펜 ').every((i) => i.disabled)).toBe(true);
  });
});

describe('unknown name', () => {
  test('is the M3c wording', () => {
    expect(buildCmd('표', '', RANGE, st(), CAT)).toEqual({ error: '아직 없는 명령입니다: /표' });
    expect(isFormatCmdName('굵게')).toBe(true);
    expect(isFormatCmdName('그림')).toBe(false);
    expect(isFormatCmdName('')).toBe(false);
  });
});

describe('step', () => {
  test('step uses first value and clamps', () => {
    const big = st({ first: { size: 409_600 } });
    expect(stepCmd('size', +100, RANGE, big)).toMatchObject({ cmd: { kind: 'FormatChars', props: { size: 409_600 } } });
    const small = st({ first: { size: 100 } });
    expect(stepCmd('size', -100, RANGE, small)).toMatchObject({ cmd: { props: { size: 100 } } });
    expect(stepCmd('size', +100, RANGE, st({ first: { size: 1000 } }))).toMatchObject({ cmd: { props: { size: 1100 } }, say: '크기 11pt' });
    // 섞인 범위: 첫 글자 값에서 옮겨 범위 전체에 입힌다
    expect(stepCmd('size', -100, RANGE, st({ chars: { size: null }, first: { size: 1400 } }))).toMatchObject({ cmd: { props: { size: 1300 } } });
  });
  test('spacing and ratio step by 1 and stop at the ends', () => {
    expect(stepCmd('spacing', +1, RANGE, st({ first: { spacing: 50 } }))).toMatchObject({ cmd: { props: { spacing: 50 } } });
    expect(stepCmd('spacing', -1, RANGE, st({ first: { spacing: -50 } }))).toMatchObject({ cmd: { props: { spacing: -50 } } });
    expect(stepCmd('spacing', +1, RANGE, st({ first: { spacing: 3 } }))).toMatchObject({ cmd: { props: { spacing: 4 } } });
    expect(stepCmd('ratio', +1, RANGE, st({ first: { ratio: 200 } }))).toMatchObject({ cmd: { props: { ratio: 200 } } });
    expect(stepCmd('ratio', -1, RANGE, st({ first: { ratio: 50 } }))).toMatchObject({ cmd: { props: { ratio: 50 } } });
    expect(stepCmd('ratio', -1, RANGE, st({ first: { ratio: 100 } }))).toMatchObject({ cmd: { props: { ratio: 99 } } });
  });
  test('line spacing: 10%p for percent, 1pt for fixed, clamped', () => {
    const pct = (value: number) => st({ pfirst: { lineSpacing: { kind: 'percent', value } } });
    const fix = (value: number) => st({ pfirst: { lineSpacing: { kind: 'fixed', value } } });
    expect(stepCmd('line', +1, RANGE, pct(160))).toMatchObject({ cmd: { kind: 'FormatParas', props: { lineSpacing: { kind: 'percent', value: 170 } } } });
    expect(stepCmd('line', -1, RANGE, pct(160))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'percent', value: 150 } } } });
    expect(stepCmd('line', +1, RANGE, pct(495))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'percent', value: 500 } } } });
    expect(stepCmd('line', -1, RANGE, pct(5))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'percent', value: 0 } } } });
    expect(stepCmd('line', +1, RANGE, fix(2000))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'fixed', value: 2100 } } } });
    expect(stepCmd('line', -1, RANGE, fix(2000))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'fixed', value: 1900 } } } });
    expect(stepCmd('line', +1, RANGE, fix(409_600))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'fixed', value: 409_600 } } } });
    expect(stepCmd('line', -1, RANGE, fix(50))).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'fixed', value: 0 } } } });
  });
  test('line spacing from an unreadable kind starts at 160%', () => {
    const other = st({ pfirst: { lineSpacing: { kind: 'other' } } });
    expect(stepCmd('line', +1, RANGE, other)).toMatchObject({ cmd: { props: { lineSpacing: { kind: 'percent', value: 170 } } } });
  });
  test('caret char step is pending; no state does nothing', () => {
    expect(stepCmd('size', +100, CARET, st({ first: { size: 1000 } }))).toMatchObject({ pending: { size: 1100 } });
    expect(stepCmd('size', +100, RANGE, null)).toBeNull();
    expect(stepCmd('line', +1, RANGE, null)).toBeNull();
  });
});

describe('actionCmd maps every shortcut action', () => {
  test('toggle, step, align', () => {
    expect(actionCmd({ t: 'toggle', key: 'bold' }, RANGE, st({ chars: { bold: null } }), CAT)).toMatchObject({ cmd: { props: { bold: true } } });
    expect(actionCmd({ t: 'step', key: 'size', by: 100 }, RANGE, st(), CAT)).toMatchObject({ cmd: { props: { size: 1100 } } });
    expect(actionCmd({ t: 'align', value: 'center' }, RANGE, st(), CAT)).toMatchObject({ cmd: { props: { align: 'center' } } });
  });
  test('tool and bar are the caller\'s job', () => {
    expect(actionCmd({ t: 'tool' }, RANGE, st(), CAT)).toBeNull();
    expect(actionCmd({ t: 'bar', text: '/' }, RANGE, st(), CAT)).toBeNull();
  });
  test('every FORMAT_KEYS action except tool/bar yields something', () => {
    for (const k of FORMAT_KEYS) {
      const r = actionCmd(k.action, RANGE, st(), CAT);
      if (k.action.t === 'tool' || k.action.t === 'bar' || k.action.t === 'painter') expect(r).toBeNull();
      else expect(r, k.win).not.toBeNull();
    }
  });
});

describe('글꼴 목록', () => {
  const rows = (fonts?: (n: string) => boolean) => commandItems(st({ chars: { font: '궁서' } }), CAT, '/글꼴 ', { fonts });
  test('줄마다 이름만 보이고 제 글꼴로 그린다', () => {
    const row = rows().find((i) => i.name === '글꼴 궁서')!;
    expect(row).toMatchObject({ label: '궁서', value: '켬' });
    expect(row.font).toMatch(/^'궁서'/);
  });
  test('없는 글꼴은 무엇으로 보이는지 적고 뒤로 보낸다', () => {
    const got = rows((n) => ['궁서', '나눔고딕', 'Batang'].includes(n));
    const at = (n: string) => got.findIndex((i) => i.label === n);
    expect(got[at('궁서')].hint).toBeUndefined();
    expect(got[at('휴먼명조')].hint).toMatch(/^이 컴퓨터에 없어 바탕.*으로 보임$/);
    expect(at('나눔고딕')).toBeLessThan(at('휴먼명조'));
  });
});

describe('items', () => {
  const names = (q: string, s = st(), c: DocCatalog | null = CAT) => commandItems(s, c, q).map((i) => i.name);
  test('command table order and names', () => {
    expect(names('/')).toEqual(FORMAT_COMMANDS.map((c) => c.name));
    expect(names('/')).toEqual([
      '굵게', '기울임', '밑줄', '취소선', '크기', '글꼴', '색', '형광펜', '자간', '장평', '왼쪽', '가운데', '오른쪽', '양쪽', '배분', '나눔',
      '줄간격', '들여쓰기', '왼여백', '오른여백', '문단위', '문단아래', '글머리표', '번호', '수준', '스타일',
    ]);
  });
  test('취소선: 한글 문서는 글자 값을, 마크다운은 `strike`를 본다', () => {
    const row = (x: FormatState) => commandItems(x, CAT, '/').find((i) => i.name === '취소선')!;
    expect(row(st())).toMatchObject({ value: '끔', keys: 'Ctrl+Shift+X' });
    expect(row(st({ chars: { strike: true } })).value).toBe('켬');
    expect(row(st({ chars: { strike: null } })).value).toBe('여러 값');
    expect(buildCmd('취소선', '', RANGE, st({ chars: { strike: null } }), CAT)).toMatchObject({ cmd: { props: { strike: true } }, say: '취소선 켬' });
    expect(buildCmd('취소선', '', RANGE, st({ chars: { strike: true } }), CAT)).toMatchObject({ cmd: { props: { strike: false } }, say: '취소선 끔' });
    expect(actionCmd({ t: 'toggle', key: 'strike' }, RANGE, st(), CAT)).toMatchObject({ cmd: { props: { strike: true } } });
    const s: FormatState = { ...st(), strike: true, code: false };
    expect(row(s).value).toBe('켬');
    expect(pickItem(row(s))).toEqual({ run: { name: '취소선', arg: '' } });
    const sel = { start: { section: 0, para: 0, offset: 0, cell: [] }, end: { section: 0, para: 0, offset: 1, cell: [] } };
    expect(buildCmd('취소선', '', sel, s, CAT)).toMatchObject({ cmd: { props: { strike: false } }, say: '취소선 끔' });
    // 커서만 있으면 다음에 칠 글의 모양으로 쌓이고, 그 값 위에서 다시 누르면 꺼진다.
    const caret = { start: sel.start, end: sel.start };
    expect(buildCmd('취소선', '', caret, { ...s, strike: false }, CAT)).toMatchObject({ pending: { strike: true } });
    expect(withPending({ ...s, strike: false }, { strike: true })).toMatchObject({ strike: true });
    // 한글 문서의 답에는 `strike`가 없다: 얹은 뒤에도 없고 글자 값만 바뀐다.
    const over = withPending(st(), { strike: true, shade: '#ffff00' })!;
    expect(over.chars).toMatchObject({ strike: true, shade: '#ffff00' });
    expect('strike' in over).toBe(false);
  });
  test('스타일을 입힐 수 없는 자리면 스타일 줄과 그 후보만 꺼진다', () => {
    const s: FormatState = { ...st(), noStyle: true };
    const shut = (q: string, x = s) => commandItems(x, CAT, q).filter((i) => i.disabled).map((i) => i.name);
    expect(shut('/')).toEqual(['스타일']);
    expect(shut('/스타일 ')).toEqual(CAT.styles.map((x) => `스타일 ${x.name}`));
    expect([shut('/글꼴 '), shut('/', st()), shut('/스타일 ', st())]).toEqual([[], [], []]);
    expect(commandItems(s, CAT, '/').find((i) => i.name === '스타일')!.value).toBe('본문');
  });
  test('names never carry the slash', () => {
    for (const n of names('/')) expect(n.startsWith('/')).toBe(false);
  });
  test('row has hint, keys, value', () => {
    const it = (n: string, s = st()) => commandItems(s, CAT, '/').find((i) => i.name === n)!;
    expect(it('크기')).toMatchObject({ hint: '1~4096pt', keys: 'Alt+Shift+E·R', value: '10pt' });
    expect(it('굵게')).toMatchObject({ hint: undefined, keys: 'Ctrl+B', value: '끔' });
    expect(it('자간')).toMatchObject({ hint: '−50~50%', keys: 'Alt+Shift+W·N', value: '0%' });
    expect(it('장평')).toMatchObject({ hint: '50~200%', keys: 'Alt+Shift+K·J', value: '100%' });
    expect(it('가운데')).toMatchObject({ keys: 'Ctrl+Shift+C', value: undefined });
    expect(it('양쪽')).toMatchObject({ keys: 'Ctrl+Shift+M', value: '켬' });
    expect(it('줄간격')).toMatchObject({ hint: '0~500% 또는 20pt', keys: 'Alt+Shift+Z·A', value: '160%' });
    expect(it('들여쓰기')).toMatchObject({ hint: 'pt, 음수는 내어쓰기', value: '0pt' });
    expect(it('왼여백')).toMatchObject({ hint: '0~200pt', value: '0pt' });
    expect(it('수준')).toMatchObject({ hint: '1~7' });
    expect(it('스타일')).toMatchObject({ hint: '이름', keys: 'F6', value: '본문' });
    expect(it('글꼴')).toMatchObject({ hint: '이름', value: '함초롬바탕' });
    expect(it('색')).toMatchObject({ hint: '이름 또는 #rrggbb', value: '검정' });
  });
  test('mac keys use Cmd and Option', () => {
    const its = commandItems(st(), CAT, '/', { mac: true });
    expect(its.find((i) => i.name === '굵게')!.keys).toBe('Cmd+B');
    expect(its.find((i) => i.name === '크기')!.keys).toBe('Option+Shift+E·R');
    expect(its.find((i) => i.name === '가운데')!.keys).toBe('Cmd+Shift+C');
    expect(its.find((i) => i.name === '스타일')!.keys).toBe('F6');
  });
  test('items show 여러 값 for mixed', () => {
    const s = st({ chars: { bold: null, size: null, font: null, color: null, spacing: null }, paras: { lineSpacing: null, indent: null, head: null, level: null }, style: null });
    const v = (n: string) => commandItems(s, CAT, '/').find((i) => i.name === n)!.value;
    for (const n of ['굵게', '크기', '글꼴', '색', '자간', '줄간격', '들여쓰기', '글머리표', '번호', '수준', '스타일']) expect(v(n), n).toBe('여러 값');
  });
  test('value texts: on/off, color name or hex, level +1, fixed spacing', () => {
    const s = st({ chars: { bold: true, color: '#c00000' }, paras: { head: 'bullet', level: 1, lineSpacing: { kind: 'fixed', value: 2000 } } });
    const v = (n: string) => commandItems(s, CAT, '/').find((i) => i.name === n)!.value;
    expect(v('굵게')).toBe('켬');
    expect(v('색')).toBe('#c00000');
    expect(v('글머리표')).toBe('켬');
    expect(v('번호')).toBe('끔');
    expect(v('수준')).toBe('2');
    expect(v('줄간격')).toBe('20pt');
    expect(commandItems(st({ chars: { color: '#ff0000' } }), CAT, '/').find((i) => i.name === '색')!.value).toBe('빨강');
  });
  test('level shows nothing without a head', () => {
    expect(commandItems(st(), CAT, '/').find((i) => i.name === '수준')!.value).toBeUndefined();
  });
  test('locked state disables every row', () => {
    expect(commandItems(st({ locked: true }), CAT, '/').every((i) => i.disabled)).toBe(true);
    expect(commandItems(st(), CAT, '/').some((i) => i.disabled)).toBe(false);
  });
  test('missing bullet or numbering shape disables only those rows', () => {
    const c = { ...CAT, bullet: null };
    const its = commandItems(st(), c, '/');
    expect(its.find((i) => i.name === '글머리표')!.disabled).toBe(true);
    expect(its.find((i) => i.name === '번호')!.disabled).toBeFalsy();
    // 이미 켜져 있으면(끄는 길) 막지 않는다
    expect(commandItems(st({ paras: { head: 'bullet' } }), c, '/').find((i) => i.name === '글머리표')!.disabled).toBeFalsy();
  });
  test('no state yet: rows still list with no values', () => {
    const its = commandItems(null, null, '/');
    expect(its).toHaveLength(FORMAT_COMMANDS.length);
    expect(its.every((i) => i.value === undefined && !i.disabled)).toBe(true);
  });
  test('filtering the bar text works with filterItems', () => {
    const its = commandItems(st(), CAT, '/가');
    expect(filterItems(its, '/가').map((i) => i.name)).toEqual(['가운데']);
    expect(filterItems(its, '/간격').map((i) => i.name)).toEqual(['줄간격']);
  });
});

describe('candidate lists after the name and a space', () => {
  test('font candidates come from the catalog', () => {
    const its = commandItems(st(), CAT, '/글꼴 ');
    expect(its.map((i) => i.name)).toEqual(CAT.fonts.map((f) => `글꼴 ${f}`));
    expect(filterItems(its, '/글꼴 맑').map((i) => i.name)).toEqual(['글꼴 맑은 고딕']);
    expect(its.find((i) => i.name === '글꼴 함초롬바탕')!.value).toBe('켬');
  });
  test('style candidates carry the id and the current mark', () => {
    const its = commandItems(st({ style: 1 }), CAT, '스타일 ');
    expect(its.map((i) => i.name)).toEqual(['스타일 본문', '스타일 제목 1', '스타일 제목 2']);
    expect(its.find((i) => i.name === '스타일 제목 1')!.value).toBe('켬');
    expect(filterItems(its, '스타일 제').map((i) => i.name)).toEqual(['스타일 제목 1', '스타일 제목 2']);
  });
  test('color candidates: six names then document colors, no duplicates', () => {
    const its = commandItems(st(), { ...CAT, colors: ['#c00000', '#FF0000'] }, '/색 ');
    expect(its.map((i) => i.name)).toEqual([
      '색 검정', '색 빨강', '색 파랑', '색 초록', '색 회색', '색 흰색', '색 #c00000',
    ]);
  });
  test('no catalog yet: no candidates', () => {
    expect(commandItems(st(), null, '/글꼴 ')).toEqual([]);
    expect(commandItems(st(), null, '/스타일 ')).toEqual([]);
  });
  test('a name without the trailing space still lists commands', () => {
    expect(commandItems(st(), CAT, '/글꼴').map((i) => i.name)).toContain('글꼴');
    expect(commandItems(st(), CAT, '/크기 ').map((i) => i.name)).toContain('크기');
  });
  test('pickItem: no-arg command runs, arg command fills the bar, candidate runs with its arg', () => {
    const its = commandItems(st(), CAT, '/');
    expect(pickItem(its.find((i) => i.name === '굵게')!)).toEqual({ run: { name: '굵게', arg: '' } });
    expect(pickItem(its.find((i) => i.name === '가운데')!)).toEqual({ run: { name: '가운데', arg: '' } });
    expect(pickItem(its.find((i) => i.name === '크기')!)).toEqual({ fill: '/크기 ' });
    expect(pickItem(its.find((i) => i.name === '글꼴')!)).toEqual({ fill: '/글꼴 ' });
    const fonts = commandItems(st(), CAT, '/글꼴 ');
    expect(pickItem(fonts.find((i) => i.name === '글꼴 맑은 고딕')!)).toEqual({ run: { name: '글꼴', arg: '맑은 고딕' } });
    const styles = commandItems(st(), CAT, '/스타일 ');
    expect(pickItem(styles[1])).toEqual({ run: { name: '스타일', arg: '제목 1' } });
    const colors = commandItems(st(), CAT, '/색 ');
    expect(pickItem(colors[1])).toEqual({ run: { name: '색', arg: '빨강' } });
    const docColor = commandItems(st(), CAT, '/색 ').find((i) => i.name === '색 #c00000')!;
    expect(pickItem(docColor)).toEqual({ run: { name: '색', arg: '#c00000' } });
  });
  test('pickItem on a foreign item is null', () => {
    expect(pickItem({ id: 'picture', name: '그림' })).toBeNull();
  });
});

describe('integration with the fake backend', () => {
  test('a built command is accepted by the fake and says what happened', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const doc = fake.addFormatSample('s.hwp');
    const id = doc.docId;
    const sel: FormatSel = { start: pos(1, 0), end: pos(2, 3) };
    const state = await fake.docFormat(id, sel.start, sel.end);
    const catalog = await fake.docCatalog(id);
    const b = buildCmd('굵게', '', sel, state, catalog);
    if (!('cmd' in b)) throw new Error('cmd expected');
    const r = await fake.docEdit(id, [b.cmd]);
    expect(r.skipped).toBe(0);
    expect((await fake.docFormat(id, sel.start, sel.end)).chars.bold).toBe(true);
    const lvl = buildCmd('수준', '2', { start: pos(0, 0), end: pos(4, 0) }, state, catalog);
    if (!('cmd' in lvl)) throw new Error('cmd expected');
    const lr = await fake.docEdit(id, [lvl.cmd]);
    expect(lr.skipped).toBe(1); // 잠긴 문단 하나
  });
});

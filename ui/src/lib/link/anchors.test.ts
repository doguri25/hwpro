// `/링크`와 `/책갈피`의 인자 읽기, 목록의 줄, 책갈피 읽기.
import { describe, expect, test, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { parseCommand } from '../chrome/commands';
import { filterItems } from '../chrome/commandList';
import type { BookmarkItem, TextPos } from '../protocol';
import { bookmarkRows, isAnchorBar, linkRows, readBookmark, readLink, tooLong } from './anchors';
import { ANCHOR_TEXT } from './anchorText';
import { Bookmarks } from './bookmarks.svelte';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const mark = (name: string, page: number | null = 0, more: Partial<BookmarkItem> = {}): BookmarkItem => ({ name, at: body(0, 1), page, ...more });

describe('적은 주소 읽기', () => {
  test.each([
    ['example.com', 'https://example.com'],
    ['www.example.com/길?a=1#둘', 'https://www.example.com/길?a=1#둘'],
    ['예시.한국', 'https://예시.한국'],
    ['example.com:8080/x', 'https://example.com:8080/x'],
    ['192.168.0.1', 'https://192.168.0.1'],
    ['10.0.0.7:8080/x', 'https://10.0.0.7:8080/x'],
    ['http://example.com', 'http://example.com'],
    ['HTTPS://example.com/A', 'HTTPS://example.com/A'],
    ['mailto:a@example.com', 'mailto:a@example.com'],
    ['a.b@example.com', 'mailto:a.b@example.com'],
    ['#둘째 장', '#둘째 장'],
    ['# 둘째 장', '#둘째 장'],
  ])('%s은 %s', (arg, address) => {
    expect(readLink(arg)).toEqual({ kind: 'to', address });
  });

  test.each(['결론', 'C:\\자료\\a.exe', 'file:///home/a', 'javascript:alert(1)', 'example .com', '/home/a.txt', 'https://', 'a@b', '.com', '3.1', '2026.12.30', '2026.12.30.', '1.2.3.4.5', '300.1.1.1'])('%s은 주소가 아니다', (arg) => {
    expect(readLink(arg)).toEqual({ kind: 'bad' });
  });

  test.each(['붙임1.hwp', '계획(안).HWPX', '2026.12.보고서.pdf', '명단.xlsx', '사진.jpg', '서식.hwt', '보고.docx', '명단.csv', '메모.txt', '사진.gif', '녹음.mp3', '영상.MP4', '문서.hml', '표.cell', '표.ods', '셈.xlsm', '붙임1.hwp#2쪽', '붙임1.hwp?a'])('%s은 파일 이름이다', (arg) => {
    expect(readLink(arg)).toEqual({ kind: 'file' });
    expect(linkRows(arg, [], undefined)).toEqual([]);
  });

  test('길이 붙은 파일과, 도메인이 있는 끝 이름은 웹 주소다', () => {
    for (const s of ['example.com/붙임1.hwp', 'example.com?파일=명단.csv', 'example.zip', '빛글.md', 'pdf.example.com']) expect(readLink(s)).toEqual({ kind: 'to', address: `https://${s}` });
  });

  test('비었으면 묻고, 없음과 그 비슷한 말은 뗀다', () => {
    expect(['', '  ', '#'].map((s) => readLink(s).kind)).toEqual(['ask', 'ask', 'ask']);
    expect(['없음', '없애기', '지우기', '떼기'].map((s) => readLink(s).kind)).toEqual(['off', 'off', 'off', 'off']);
  });
});

test('적은 책갈피 이름 읽기: 보이지 않는 글자는 빼고, 지우기는 뒤의 이름을 지운다', () => {
  expect(readBookmark(' 둘째\u200b 장 ')).toEqual({ kind: 'name', name: '둘째 장' });
  expect(readBookmark('')).toEqual({ kind: 'ask' });
  expect(readBookmark('지우기')).toEqual({ kind: 'drop', name: '' });
  expect(readBookmark('지우기  둘째 장')).toEqual({ kind: 'drop', name: '둘째 장' });
  expect(readBookmark('지우기연습')).toEqual({ kind: 'name', name: '지우기연습' });
  expect([tooLong('가'.repeat(100)), tooLong('가'.repeat(101))]).toEqual([false, true]);
});

test('막대의 이름과 목록이 바뀌는 때', () => {
  expect(parseCommand('/링크 example.com')).toEqual({ kind: 'link', arg: 'example.com' });
  expect(parseCommand('/책갈피 둘째  장')).toEqual({ kind: 'bookmark', arg: '둘째  장' });
  expect(['/링크', '/링크 ', '/책갈피 가', '/책갈', '/링크드'].map(isAnchorBar)).toEqual([false, true, true, false, false]);
});

const ids = (rows: { id: string }[]) => rows.map((r) => r.id);
const names = (rows: { name: string }[]) => rows.map((r) => r.name);

describe('목록의 줄', () => {
  const marks = [mark('머리말'), mark('둘째 장', 2), mark('장', null)];

  test('/링크: 안내, 떼기, 책갈피. 주소를 적으면 줄이 없어 Enter가 그대로 보낸다', () => {
    expect(linkRows('', marks, undefined).map((r) => [r.name, r.value])).toEqual([
      ['링크 주소', undefined], ['링크 #머리말', '1쪽'], ['링크 #둘째 장', '3쪽'], ['링크 #장', undefined],
    ]);
    const now = linkRows('', [], 'https://example.com');
    expect(names(now)).toEqual(['링크 주소', '링크 없음']);
    expect(now[0].hint).toBe('지금은 https://example.com');
    expect(ids(linkRows('없', marks, 'https://example.com'))).toEqual(['link:off']);
    expect(linkRows('example.com', marks, 'https://example.com')).toEqual([]);
    expect(names(linkRows('#장', marks, undefined))).toEqual(['링크 #장', '링크 #둘째 장']);
    expect(names(linkRows('둘', marks, undefined))).toEqual(['링크 #둘째 장']);
    // 부르는 쪽이 거른 줄이라 막대 글로 다시 거르지 않는다.
    expect(filterItems(linkRows('둘', marks, undefined), '/링크 둘')).toHaveLength(1);
  });

  test('/책갈피: 없는 이름이면 새로 다는 줄이 먼저, 있는 이름이면 가는 줄이 먼저', () => {
    expect(names(bookmarkRows('', marks, true))).toEqual(['책갈피 이름', '책갈피 머리말', '책갈피 둘째 장', '책갈피 장', '책갈피 지우기']);
    expect(names(bookmarkRows('', [], true))).toEqual(['책갈피 이름']);
    expect(ids(bookmarkRows('장', marks, true))).toEqual(['bookmark:go:2', 'bookmark:go:1']);
    expect(ids(bookmarkRows('둘', marks, true))).toEqual(['bookmark:new', 'bookmark:go:1']);
    // 보기만 되는 문서에는 가는 줄뿐이다.
    expect(ids(bookmarkRows('', marks, false))).toEqual(['bookmark:go:0', 'bookmark:go:1', 'bookmark:go:2']);
    expect(ids(bookmarkRows('둘', marks, false))).toEqual(['bookmark:go:1']);
  });

  test('지울 수 없는 책갈피는 지우는 줄이 없고, 갈 수 없는 책갈피의 줄은 꺼진다', () => {
    const some = [mark('가', 0, { fixed: true }), mark('나', null, { at: null, fixed: true }), mark('다')];
    expect(names(bookmarkRows('지우기', some, true))).toEqual(['책갈피 지우기 다']);
    // 이름을 끝까지 적었으면 그것이 먼저고, 그것을 지울 수 없으면 그 글자가 든 다른 것을 지우지 않는다.
    const like = [mark('둘째 장'), mark('장'), mark('머리말 앞'), mark('머리말', 0, { fixed: true })];
    expect(names(bookmarkRows('지우기 장', like, true))).toEqual(['책갈피 지우기 장', '책갈피 지우기 둘째 장']);
    expect(names(bookmarkRows('지우기 머리', like, true))).toEqual(['책갈피 지우기 머리말 앞']);
    expect(bookmarkRows('지우기 머리말', like, true)).toEqual([]);
    expect(bookmarkRows('', some, true).filter((r) => r.disabled).map((r) => r.name)).toEqual(['책갈피 나']);
    expect(names(bookmarkRows('', some.slice(0, 2), true))).not.toContain(ANCHOR_TEXT.bookmark.dropName);
  });
});

describe('책갈피 읽기', () => {
  async function setup() {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwpx', ['가나다', '라마']);
    fake.setAnchors(docId, { marks: [{ name: '둘째', at: body(1, 1), page: 0 }, { name: '먼 곳', at: null, page: null, fixed: true }] });
    const host = { settle: vi.fn(async () => {}), viewing: vi.fn(() => true), reveal: vi.fn(), caretAt: vi.fn() };
    return { fake, docId, host, b: new Bookmarks(fake, host) };
  }

  test('같은 문서의 같은 수정 번호는 한 번만 읽고, 닫으면 잊는다', async () => {
    const { fake, docId, b } = await setup();
    await Promise.all([b.look(docId, 0), b.look(docId, 0)]);
    await b.look(docId, 0);
    const asked = () => fake.calls.filter((c) => c.name === 'doc_bookmarks').length;
    expect([asked(), b.of(docId).map((x) => x.name)]).toEqual([1, ['둘째', '먼 곳']]);
    await b.look(docId, 1);
    expect(asked()).toBe(2);
    b.close();
    expect([b.of(docId), b.of('d9')]).toEqual([[], []]);
  });

  test('이름으로 찾고, 그 자리를 보이고 커서를 둔다. 그사이 다른 문서로 갔으면 옮기지 않는다', async () => {
    const { docId, host, b } = await setup();
    const to = await b.find(docId, '둘째');
    expect(to?.at).toEqual(body(1, 1));
    expect(await b.find(docId, '셋째')).toBeNull();
    expect(await b.find('d9', '둘째')).toBeUndefined();
    expect(await b.go(docId, to!)).toBe(true);
    expect([host.reveal.mock.calls.length, host.caretAt.mock.calls]).toEqual([1, [[body(1, 1)]]]);
    expect(await b.go(docId, { at: null })).toBe(false);
    host.viewing.mockReturnValue(false);
    expect(await b.go(docId, to!)).toBe(false);
    expect(host.caretAt).toHaveBeenCalledTimes(1);
  });
});

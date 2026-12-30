import { describe, expect, test, vi } from 'vitest';
import { aiItems, dropEndnoteItem, dropNoteItem, endnoteItem, FEATURE_NAMES, isFeatureCommand, marginItems, noteItem, pageBreakItem, pageNumberItem, pageSetupItem, parseCommand, zoneToolItems, type FeatureCommand } from '../chrome/commands';
import { PAGE_BREAK_TEXT } from '../edit/pageBreakText';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { PAGE_SETUP_TEXT } from '../edit/pageSetupText';
import { ENDNOTE_TEXT, NOTE_TEXT, ZONE_TEXT } from '../edit/zoneText';
import { filterItems } from '../chrome/commandList';
import { MD_FORMAT_NOTE, ODT_FORMAT_NOTE } from '../format/docCaps';
import { NOT_EDITABLE_TEXT, type DocStatus, type Editability, type ZoneInfo } from '../protocol';
import { FORMAT_COMMANDS } from '../format/formatCmds';
import { TABLE_COMMANDS } from '../table/tableCmds';
import { BackendError, type RecStatus } from '../backend';
import { AI_ERROR_TEXT, AI_TEXT } from '../ai/aiText';
import { ANCHOR_TEXT } from '../link/anchorText';
import { HISTORY_TEXT } from '../history/historyText';
import { keyFeature, runFeature, type FeatureCtx, type FeatureLayerApi } from './barCommands';

function ctx(over: Partial<FeatureCtx> = {}) {
  const said: string[] = [];
  const layer: FeatureLayerApi & { opened: number } = {
    opened: 0,
    openSettings() { this.opened++; },
    closeSettings() {},
    isSettingsOpen() { return this.opened > 0; },
    openPdf() {},
    openConvert() {},
    openRecordings() { return true; },
    hasRoom() { return true; },
    makeRoom() {},
    openPrint() {},
    openRecent() {},
  };
  const c: FeatureCtx = {
    tab: null,
    backend: {} as FeatureCtx['backend'],
    view: undefined,
    layer,
    inApp: false,
    isMac: false,
    say: (m) => void said.push(m),
    missed: vi.fn(),
    unmoved: () => true,
    focusDoc: vi.fn(),
    ...over,
  };
  return { c, said, layer };
}

describe('기능 명령 읽기', () => {
  test('bar_command_parses_new_names', () => {
    const want: [string, FeatureCommand['kind']][] = [
      ['/pdf', 'pdf'],
      ['/인쇄', 'print'],
      ['/쪽', 'pages'],
      ['/설정', 'settings'],
      ['/모두제거', 'wipe'],
      ['/녹음', 'record'],
      ['/요약', 'summary'],
      ['/음성모델', 'voiceModel'],
      ['/낱말', 'words'],
      ['/녹음목록', 'recordings'],
      ['/쪽나누기', 'pageBreak'],
      ['/쪽번호', 'pageNumber'],
      ['/용지', 'pageSetup'],
      ['/여백', 'pageSetup'],
      ['/머리말', 'header'],
      ['/꼬리말', 'footer'],
      ['/검사', 'check'],
      ['/맞춤법', 'review'],
      ['/문장검토', 'review'],
      ['/메모', 'memo'],
      ['/링크', 'link'],
      ['/책갈피', 'bookmark'],
      ['/채울곳', 'slot'],
      ['/누름틀', 'slot'],
      ['/ai', 'ai'],
      ['/AI', 'ai'],
    ];
    for (const [text, kind] of want) {
      const c = parseCommand(text);
      expect(c, text).toEqual({ kind, arg: '' });
      expect(isFeatureCommand(c)).toBe(true);
      // 앞의 `/` 없이도, 뒤 공백이 있어도 같다.
      expect(parseCommand(` ${text.slice(1)}  `)).toEqual({ kind, arg: '' });
    }
    // 인자는 그대로 넘긴다(풀기는 각 기능이 한다).
    expect(parseCommand('/pdf 1-3, 5')).toEqual({ kind: 'pdf', arg: '1-3, 5' });
    expect(parseCommand('/인쇄  2부 ')).toEqual({ kind: 'print', arg: '2부' });
    expect(parseCommand('/PDF')).toEqual({ kind: 'pdf', arg: '' });
    // 비슷한 이름은 기능이 아니다.
    expect(parseCommand('/pdfx').kind).toBe('unknown');
    expect(parseCommand('/설정하기').kind).toBe('unknown');
    expect(isFeatureCommand(parseCommand('/굵게'))).toBe(false);
    expect(isFeatureCommand({ kind: 'unknown', name: 'pdf' })).toBe(false);
  });

  test('기존 명령 이름과 겹치지 않고, 기존 명령은 그대로 읽힌다', () => {
    const old = new Set([
      ...FORMAT_COMMANDS.map((c) => c.name),
      ...TABLE_COMMANDS.map((c) => c.name),
      '그림', '새문서', '열기', HISTORY_TEXT.commandName,
    ]);
    for (const n of Object.keys(FEATURE_NAMES)) expect(old.has(n), n).toBe(false);
    expect(parseCommand('/굵게')).toEqual({ kind: 'format', name: '굵게', arg: '' });
    expect(parseCommand('/표 3x4')).toEqual({ kind: 'table', name: '표', arg: '3x4' });
    expect(parseCommand('/그림')).toEqual({ kind: 'picture' });
    expect(parseCommand('/새문서 hwp')).toEqual({ kind: 'newDoc', format: 'hwp' });
    expect(parseCommand('/열기')).toEqual({ kind: 'open' });
    expect(parseCommand(`/${HISTORY_TEXT.commandName}`)).toEqual({ kind: 'history' });
    expect(parseCommand('/없는명령')).toEqual({ kind: 'unknown', name: '없는명령' });
  });
});

describe('/쪽나누기(N1)', () => {
  const ready = (editable: Editability): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const EDITABLE: Editability = { editable: true, reason: null };
  const run = async (tab: FeatureCtx['tab'], broke = true) => {
    const pageBreak = vi.fn(async () => broke);
    const { c, said } = ctx({ tab, view: { pageBreak } as unknown as FeatureCtx['view'] });
    return { done: await runFeature({ kind: 'pageBreak', arg: '' }, c), pageBreak, said, focusDoc: c.focusDoc };
  };

  test('고칠 수 있는 한글 문서면 보기의 쪽 나누기를 부르고 종이로 돌아간다', async () => {
    for (const format of ['hwp', 'hwpx', undefined] as const) {
      const r = await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format });
      expect([r.done, r.said]).toEqual([true, []]);
      expect(r.pageBreak).toHaveBeenCalledTimes(1);
      expect(r.focusDoc).toHaveBeenCalledTimes(1);
    }
    // 나누지 못했으면(까닭은 보기가 알린다) 막대를 비우지 않는다.
    const r = await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwp' }, false);
    expect(r.done).toBe(false);
    expect(r.focusDoc).not.toHaveBeenCalled();
  });

  test('마크다운·ODT·보기 전용·문서 없음은 보내지 않고 까닭을 알린다', async () => {
    const viewOnly: Editability = { editable: false, reason: 'NOT_PRESERVABLE' };
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'odt' }, ODT_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(viewOnly), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, PAGE_BREAK_TEXT.noDoc],
    ] as const) {
      const r = await run(tab);
      expect([r.done, r.said]).toEqual([false, [text]]);
      expect(r.pageBreak).not.toHaveBeenCalled();
    }
  });

  test('명령 목록의 줄', () => {
    expect(pageBreakItem()).toMatchObject({ id: 'pageBreak', name: '쪽나누기', keys: 'Ctrl+Enter' });
    expect(pageBreakItem({ mac: true, disabled: true })).toMatchObject({ keys: 'Cmd+Enter', disabled: true });
    // 목록에서 고른 이름이 그대로 명령이다.
    expect(parseCommand(pageBreakItem().name)).toEqual({ kind: 'pageBreak', arg: '' });
  });
});

describe('/용지(N4)', () => {
  const EDITABLE: Editability = { editable: true, reason: null };
  const ready = (editable: Editability): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const run = async (tab: FeatureCtx['tab'], opened = true) => {
    const pageSetup = vi.fn(async () => opened);
    const { c, said } = ctx({ tab, view: { pageSetup } as unknown as FeatureCtx['view'] });
    return { done: await runFeature({ kind: 'pageSetup', arg: '' }, c), pageSetup, said, focusDoc: c.focusDoc };
  };

  test('판을 열고 막대를 비운다. 막는 문서에서는 열지 않고 까닭을 알린다', async () => {
    const r = await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwpx' });
    expect([r.done, r.said]).toEqual([true, []]);
    expect(r.pageSetup).toHaveBeenCalledTimes(1);
    expect(r.focusDoc).not.toHaveBeenCalled();
    expect((await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwp' }, false)).done).toBe(false);
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'odt' }, ODT_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready({ editable: false, reason: 'NOT_PRESERVABLE' }), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, PAGE_SETUP_TEXT.noDoc],
    ] as const) {
      const b = await run(tab);
      expect([b.done, b.said]).toEqual([false, [text]]);
      expect(b.pageSetup).not.toHaveBeenCalled();
    }
  });

  test('명령 목록에는 한 줄이고, 여백으로 쳐도 그 줄이 걸린다', () => {
    const items = [pageBreakItem(), pageNumberItem(), pageSetupItem()];
    expect(pageSetupItem()).toEqual({ id: 'pageSetup', name: '용지', alias: '여백', hint: PAGE_SETUP_TEXT.commandHint });
    expect(pageSetupItem({ disabled: true }).disabled).toBe(true);
    for (const q of ['/용', '/용지', '/여', '/여백', '백']) expect(filterItems(items, q).map((i) => i.name), q).toEqual(['용지']);
    expect(filterItems(items, '/쪽').map((i) => i.name)).toEqual(['쪽나누기', '쪽번호']);
  });
});

describe('/머리말·/꼬리말(N5)', () => {
  const EDITABLE: Editability = { editable: true, reason: null };
  const ready = (editable: Editability): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const run = async (kind: 'header' | 'footer', tab: FeatureCtx['tab'], entered = true) => {
    const enterMargin = vi.fn(async () => entered);
    const { c, said } = ctx({ tab, view: { enterMargin } as unknown as FeatureCtx['view'] });
    return { done: await runFeature({ kind, arg: '' }, c), enterMargin, said, focusDoc: c.focusDoc };
  };

  test('지금 보는 쪽의 것에 들어가고 종이로 돌아간다. 들어가지 못했으면(까닭은 보기가 알린다) 막대를 둔다', async () => {
    for (const kind of ['header', 'footer'] as const) {
      const r = await run(kind, { docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwpx' });
      expect([r.done, r.said, r.enterMargin.mock.calls]).toEqual([true, [], [[kind]]]);
      expect(r.focusDoc).toHaveBeenCalledTimes(1);
      const no = await run(kind, { docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwp' }, false);
      expect(no.done).toBe(false);
      expect(no.focusDoc).not.toHaveBeenCalled();
    }
  });

  test('마크다운·ODT·보기 전용·문서 없음은 들어가지 않고 까닭을 알린다', async () => {
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'odt' }, ODT_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready({ editable: false, reason: 'NOT_PRESERVABLE' }), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, ZONE_TEXT.noDoc],
    ] as const) {
      const r = await run('header', tab);
      expect([r.done, r.said]).toEqual([false, [text]]);
      expect(r.enterMargin).not.toHaveBeenCalled();
    }
  });

  test('명령 목록의 줄', () => {
    expect(marginItems()).toEqual([
      { id: 'header', name: '머리말', hint: ZONE_TEXT.commandHint },
      { id: 'footer', name: '꼬리말', hint: ZONE_TEXT.commandHint },
    ]);
    expect(marginItems({ disabled: true }).every((i) => i.disabled)).toBe(true);
    for (const i of marginItems()) expect(parseCommand(i.name)).toEqual({ kind: i.id, arg: '' });
  });
});

describe('머리말·꼬리말 띠의 단추와 같은 명령(N5)', () => {
  const ready: DocStatus = {
    state: 'ready', pageCount: 1, revision: 0, editable: { editable: true, reason: null }, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  };
  const zone: ZoneInfo = {
    docId: 'd1', revision: 0, page: 0, which: 'header', exists: true, caret: null, rect: { x: 0, y: 0, width: 1, height: 1 }, apply: 'odd', section: 0, inherited: false,
    hidden: false, locked: false, later: false, canMake: false, oddEven: true, firstHidden: 'off', canArrange: true,
  };

  test('보기의 단추와 같은 길로 가고, 했으면 종이로 돌아간다', async () => {
    for (const [name, args] of [
      ['홀짝', ['oddEven', undefined, undefined]], ['첫쪽감추기', ['firstHidden', undefined, undefined]],
      ['홀짝 켬', ['oddEven', undefined, true]], ['첫쪽감추기 끔', ['firstHidden', undefined, false]], ['전체쪽수', ['pages']], ['머리말지우기', ['drop', 'header']], ['꼬리말지우기', ['drop', 'footer']],
    ] as const) {
      for (const ok of [true, false]) {
        const zoneTool = vi.fn(async () => ok);
        const { c, said } = ctx({ tab: { docId: 'd1', name: 'a', status: ready, format: 'hwp' }, view: { zoneTool } as unknown as FeatureCtx['view'] });
        expect(await runFeature(parseCommand(`/${name}`) as FeatureCommand, c), name).toBe(ok);
        expect(zoneTool.mock.calls).toEqual([args]);
        expect([said, vi.mocked(c.focusDoc).mock.calls.length]).toEqual([[], ok ? 1 : 0]);
      }
    }
  });

  test('켜고 끄는 명령에 모르는 말을 붙이면 아무것도 하지 않고 까닭을 말한다', async () => {
    const zoneTool = vi.fn(async () => true);
    const { c, said } = ctx({ tab: { docId: 'd1', name: 'a', status: ready, format: 'hwp' }, view: { zoneTool } as unknown as FeatureCtx['view'] });
    expect(await runFeature(parseCommand('/홀짝 3') as FeatureCommand, c)).toBe(false);
    expect([zoneTool.mock.calls.length, said.length]).toEqual([0, 1]);
  });

  test('명령 목록의 줄: 띠의 단추와 같은 차례와 켜짐이고, 모두 명령으로 읽힌다', () => {
    const items = zoneToolItems(zone);
    expect(items.map((i) => [i.name, i.value, i.disabled])).toEqual([
      ['홀짝', '켬', undefined], ['첫쪽감추기', '끔', undefined], ['쪽번호', undefined, undefined], ['전체쪽수', undefined, undefined], ['머리말지우기', undefined, undefined],
    ]);
    const draft = zoneToolItems({ ...zone, which: 'footer', exists: false, canArrange: false });
    expect(draft.filter((i) => !i.disabled).map((i) => i.name)).toEqual(['쪽번호', '전체쪽수']);
    expect(draft.at(-1)?.name).toBe('꼬리말지우기');
    for (const i of [...items, ...draft]) expect(parseCommand(i.name)).toEqual({ kind: i.id, arg: '' });
  });
});

describe('/각주·/각주지우기(N6)', () => {
  const ready = (editable: Editability): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const EDITABLE: Editability = { editable: true, reason: null };
  const run = async (name: string, tab: FeatureCtx['tab'], ok = true) => {
    const footnote = vi.fn(async () => ok);
    const { c, said } = ctx({ tab, view: { footnote } as unknown as FeatureCtx['view'] });
    return { done: await runFeature(parseCommand(name) as FeatureCommand, c), calls: footnote.mock.calls, said, focus: vi.mocked(c.focusDoc).mock.calls.length };
  };

  test('보기의 각주 일을 부르고, 했으면 종이로 돌아간다', async () => {
    for (const [name, act] of [['/각주', 'make'], ['/각주지우기', 'drop']] as const) {
      for (const ok of [true, false]) {
        const r = await run(name, { docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwpx' }, ok);
        expect(r).toEqual({ done: ok, calls: [[act]], said: [], focus: ok ? 1 : 0 });
      }
    }
  });

  test('마크다운·ODT·보기 전용·문서 없음은 보내지 않고 까닭을 알린다', async () => {
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'odt' }, ODT_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready({ editable: false, reason: 'NOT_PRESERVABLE' }), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, NOTE_TEXT.noDoc],
    ] as const) {
      expect(await run('/각주', tab)).toEqual({ done: false, calls: [], said: [text], focus: 0 });
    }
  });

  test('명령 목록의 줄', () => {
    expect(noteItem()).toEqual({ id: 'footnote', name: '각주', hint: NOTE_TEXT.commandHint });
    expect(dropNoteItem()).toEqual({ id: 'dropNote', name: '각주지우기', hint: NOTE_TEXT.dropCommandHint });
    expect([noteItem({ disabled: true }).disabled, dropNoteItem({ disabled: true }).disabled]).toEqual([true, true]);
    for (const i of [noteItem(), dropNoteItem()]) expect(parseCommand(i.name)).toEqual({ kind: i.id, arg: '' });
    // `/각주`를 치고 Enter를 누르면 지우기가 아니라 넣기다.
    expect(filterItems([dropNoteItem(), noteItem()], '/각주').map((i) => i.name)).toEqual(['각주', '각주지우기']);
  });
});

describe('/미주·/미주지우기(M5 19절)', () => {
  const EDITABLE: Editability = { editable: true, reason: null };
  const status = (editable = EDITABLE): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const run = async (name: string, tab: FeatureCtx['tab'], ok = true) => {
    const endnote = vi.fn(async () => ok);
    const { c, said } = ctx({ tab, view: { endnote } as unknown as FeatureCtx['view'] });
    return { done: await runFeature(parseCommand(name) as FeatureCommand, c), calls: endnote.mock.calls, said, focus: vi.mocked(c.focusDoc).mock.calls.length };
  };

  test('보기의 미주 일을 부르고, 했으면 종이로 돌아간다. 못 하는 문서에는 까닭을 알린다', async () => {
    for (const [name, act] of [['/미주', 'make'], ['/미주지우기', 'drop']] as const) {
      for (const ok of [true, false]) {
        const r = await run(name, { docId: 'd1', name: 'a', status: status(), format: 'hwpx' }, ok);
        expect(r).toEqual({ done: ok, calls: [[act]], said: [], focus: ok ? 1 : 0 });
      }
    }
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: status(), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: status({ editable: false, reason: 'NOT_PRESERVABLE' }), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, ENDNOTE_TEXT.noDoc],
    ] as const) {
      expect(await run('/미주', tab)).toEqual({ done: false, calls: [], said: [text], focus: 0 });
    }
  });

  test('명령 목록의 줄', () => {
    expect(endnoteItem()).toEqual({ id: 'endnote', name: '미주', hint: ENDNOTE_TEXT.commandHint });
    expect(dropEndnoteItem()).toEqual({ id: 'dropEndnote', name: '미주지우기', hint: ENDNOTE_TEXT.dropCommandHint });
    expect([endnoteItem({ disabled: true }).disabled, dropEndnoteItem({ disabled: true }).disabled]).toEqual([true, true]);
    for (const i of [endnoteItem(), dropEndnoteItem()]) expect(parseCommand(i.name)).toEqual({ kind: i.id, arg: '' });
    expect(filterItems([dropEndnoteItem(), endnoteItem()], '/미주').map((i) => i.name)).toEqual(['미주', '미주지우기']);
  });
});

describe('/쪽번호(N2)', () => {
  const ready = (editable: Editability): DocStatus => ({
    state: 'ready', pageCount: 1, revision: 0, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
  });
  const run = async (tab: FeatureCtx['tab'], opened = true) => {
    const pageNumber = vi.fn(() => opened);
    const { c, said } = ctx({ tab, view: { pageNumber } as unknown as FeatureCtx['view'] });
    return { done: await runFeature({ kind: 'pageNumber', arg: '' }, c), pageNumber, said, focusDoc: c.focusDoc };
  };
  const EDITABLE: Editability = { editable: true, reason: null };

  test('판을 열고 막대를 비운다. 초점은 판이 가져가므로 종이로 돌리지 않는다', async () => {
    const r = await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwpx' });
    expect([r.done, r.said]).toEqual([true, []]);
    expect(r.pageNumber).toHaveBeenCalledTimes(1);
    expect(r.focusDoc).not.toHaveBeenCalled();
    // 열지 못했으면(모두 보기: 까닭은 보기가 알린다) 막대를 그대로 둔다.
    expect((await run({ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'hwp' }, false)).done).toBe(false);
  });

  test('마크다운·ODT·보기 전용·문서 없음은 열지 않고 까닭을 알린다', async () => {
    for (const [tab, text] of [
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'md' }, MD_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready(EDITABLE), format: 'odt' }, ODT_FORMAT_NOTE],
      [{ docId: 'd1', name: 'a', status: ready({ editable: false, reason: 'NOT_PRESERVABLE' }), format: 'hwp' }, NOT_EDITABLE_TEXT.NOT_PRESERVABLE],
      [null, PAGE_NUMBER_TEXT.noDoc],
    ] as const) {
      const r = await run(tab);
      expect([r.done, r.said]).toEqual([false, [text]]);
      expect(r.pageNumber).not.toHaveBeenCalled();
    }
  });

  test('명령 목록의 줄', () => {
    expect(pageNumberItem()).toEqual({ id: 'pageNumber', name: '쪽번호', hint: PAGE_NUMBER_TEXT.commandHint });
    expect(pageNumberItem({ disabled: true }).disabled).toBe(true);
    expect(parseCommand(pageNumberItem().name)).toEqual({ kind: 'pageNumber', arg: '' });
  });
});

describe('runFeature', () => {
  test('글쇠는 같은 기능 명령으로 간다', () => {
    expect(keyFeature('pdf')).toEqual({ kind: 'pdf', arg: '' });
    expect(keyFeature('print')).toEqual({ kind: 'print', arg: '' });
    expect(keyFeature('record')).toEqual({ kind: 'record', arg: '' });
    for (const a of ['save', 'find', 'open', 'close', 'next', 'prev', 'zoomIn', 'zoomOut', 'zoomReset'] as const) {
      expect(keyFeature(a)).toBeNull();
    }
    expect(keyFeature({ index: 0 })).toBeNull();
    expect(keyFeature({ kind: 'newDoc' })).toBeNull();
  });

  test('기능 명령마다 갈래가 있다: "아직 준비 중입니다."로 끝나는 명령이 없다', async () => {
    for (const kind of Object.values(FEATURE_NAMES)) {
      // 녹음·요약 세션까지 있는, 문서를 열지 않은 화면.
      const summary = { request: vi.fn() };
      const rec = { state: 'idle' as const, info: null, start: vi.fn(async () => true), stop: vi.fn(async () => true) };
      const { c, said } = ctx({ summary, rec });
      const done = await runFeature({ kind, arg: '' }, c);
      expect(typeof done, kind).toBe('boolean');
      expect(said.join(' '), kind).not.toContain('준비 중');
    }
  });

  test('/설정은 설정 섬을 연다', async () => {
    const { c, said, layer } = ctx();
    expect(await runFeature({ kind: 'settings', arg: '' }, c)).toBe(true);
    expect(layer.opened).toBe(1);
    expect(said).toEqual([]);
    // 층을 아직 그리지 않았으면 마치지 못한다.
    expect(await runFeature({ kind: 'settings', arg: '' }, ctx({ layer: undefined }).c)).toBe(false);
  });

  test('/맞춤법은 고칠 수 있는 문서에서만 시작하고 덧붙인 말을 넘긴다', async () => {
    const tab = (editable: boolean) =>
      ({ docId: 'd1', name: 'a.hwp', status: { state: 'ready', pageCount: 1, editable: { editable, reason: null }, save: { state: 'saved' }, originalKept: false, historyCount: 0 } }) as unknown as NonNullable<FeatureCtx['tab']>;
    const review = vi.fn((_: string) => true);
    const { c } = ctx({ tab: tab(true), review });
    expect(await runFeature(parseCommand('/맞춤법 이름은 두세요') as never, c)).toBe(true);
    expect(review).toHaveBeenCalledWith('이름은 두세요');
    for (const shut of [ctx({ tab: tab(false), review }), ctx({ review })]) {
      expect(await runFeature({ kind: 'review', arg: '' }, shut.c)).toBe(false);
      expect(shut.said).toHaveLength(1);
    }
    expect(review).toHaveBeenCalledTimes(1);
  });

  test('/검사는 지금 문서로 검사를 열고, 찾은 곳이 없으면 종이로 돌아간다(K1)', async () => {
    const ready = { state: 'ready', pageCount: 1, editable: { editable: true, reason: null }, save: { state: 'saved' }, originalKept: false, historyCount: 0 };
    const tab = { docId: 'd1', name: 'a.hwp', status: ready } as unknown as NonNullable<FeatureCtx['tab']>;
    const check = { shown: null as unknown, open: vi.fn(async () => true) };
    const { c, said } = ctx({ tab, check });
    expect(await runFeature({ kind: 'check', arg: '' }, c)).toBe(true);
    expect(check.open).toHaveBeenCalledWith('d1');
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    // 카드가 뜨면 초점은 카드가 받는다.
    check.shown = {};
    expect(await runFeature({ kind: 'check', arg: '' }, c)).toBe(true);
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    expect(said).toEqual([]);
    // 문서가 없으면 알리기만 한다.
    const none = ctx({ check });
    expect(await runFeature({ kind: 'check', arg: '' }, none.c)).toBe(false);
    expect(none.said).toHaveLength(1);
  });

  test('/메모는 보기만 되는 문서에서도 목록을 열고, 메모가 없으면 종이로 돌아간다', async () => {
    const ready = { state: 'ready', pageCount: 1, editable: { editable: false, reason: 'DISTRIBUTION' }, save: { state: 'saved' }, originalKept: false, historyCount: 0 };
    const tab = { docId: 'd1', name: 'a.hwp', status: ready } as unknown as NonNullable<FeatureCtx['tab']>;
    const memo = { shown: null as unknown, open: vi.fn(async () => true), compose: vi.fn(), counts: {}, added: vi.fn(), hasKept: () => false };
    const { c } = ctx({ tab, memo });
    expect(await runFeature({ kind: 'memo', arg: '' }, c)).toBe(true);
    expect(memo.open).toHaveBeenCalledWith('d1');
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    memo.shown = {};
    expect(await runFeature({ kind: 'memo', arg: '' }, c)).toBe(true);
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    const none = ctx({ memo });
    expect(await runFeature({ kind: 'memo', arg: '' }, none.c)).toBe(false);
    expect(none.said).toHaveLength(1);
  });

  test('/책갈피는 보기만 되는 문서에서도 있는 자리로 가고, 새로 달거나 링크를 거는 것은 까닭을 말한다', async () => {
    const ready = { state: 'ready', pageCount: 1, editable: { editable: false, reason: 'DISTRIBUTION' }, save: { state: 'saved' }, originalKept: false, historyCount: 0 };
    const tab = { docId: 'd1', name: 'a.hwp', status: ready } as unknown as NonNullable<FeatureCtx['tab']>;
    const at = { section: 0, para: 1, offset: 0, cell: [] };
    const find = vi.fn(async (_: string, name: string) => (name === '깨진 곳' ? undefined : name === '둘째' ? { name, at, page: 0 } : null));
    const go = vi.fn(async () => true);
    const { c, said } = ctx({ tab, bookmarks: { find, go } });
    expect(await runFeature({ kind: 'bookmark', arg: '둘째' }, c)).toBe(true);
    expect([go.mock.calls.length, vi.mocked(c.focusDoc).mock.calls.length, said]).toEqual([1, 1, []]);
    for (const [kind, arg, why] of [
      ['bookmark', '셋째', NOT_EDITABLE_TEXT.DISTRIBUTION],
      ['bookmark', '지우기 둘째', NOT_EDITABLE_TEXT.DISTRIBUTION],
      ['bookmark', '깨진 곳', ANCHOR_TEXT.bookmark.failed],
      ['bookmark', '', ANCHOR_TEXT.bookmark.ask],
      ['bookmark', '지우기', ANCHOR_TEXT.bookmark.askDrop],
      ['bookmark', '가'.repeat(101), ANCHOR_TEXT.bookmark.long],
      ['link', 'example.com', NOT_EDITABLE_TEXT.DISTRIBUTION],
      ['link', '', ANCHOR_TEXT.link.ask],
      ['link', '결론', ANCHOR_TEXT.done.address],
      ['link', '붙임1.hwp', ANCHOR_TEXT.link.file],
    ] as const) {
      said.length = 0;
      expect(await runFeature({ kind, arg }, c)).toBe(false);
      expect(said).toEqual([why]);
    }
    const none = ctx();
    expect(await runFeature({ kind: 'link', arg: 'example.com' }, none.c)).toBe(false);
    expect(none.said).toEqual([ANCHOR_TEXT.link.noDoc]);
  });

  test('마크다운에는 링크만 걸고, 없는 제목과 걸 수 없는 주소를 제목으로 말한다. 책갈피와 odt는 까닭을 말한다', async () => {
    const tabOf = (format: string) => ({ docId: 'd1', name: 'a', format, status: { state: 'ready', pageCount: 1, editable: { editable: true }, save: { state: 'saved' }, originalKept: false, historyCount: 0 } }) as unknown as NonNullable<FeatureCtx['tab']>;
    const anchor = vi.fn(async () => 'noMark' as const);
    const { c, said } = ctx({ tab: tabOf('md'), view: { anchor } as unknown as FeatureCtx['view'] });
    for (const [kind, arg, why, sent] of [
      ['link', '#없는 제목', ANCHOR_TEXT.link.titleDone.noMark, 1],
      ['link', '결론', ANCHOR_TEXT.link.titleDone.address, 1],
      ['link', '붙임1.hwp', ANCHOR_TEXT.link.titleFile, 1],
      ['bookmark', '둘째', ANCHOR_TEXT.bookmark.noFormat, 1],
    ] as const) {
      said.length = 0;
      expect(await runFeature({ kind, arg }, c)).toBe(false);
      expect([said, anchor.mock.calls.length]).toEqual([[why], sent]);
    }
    const odt = ctx({ tab: tabOf('odt') });
    expect(await runFeature({ kind: 'link', arg: 'example.com' }, odt.c)).toBe(false);
    expect(odt.said).toEqual([ODT_FORMAT_NOTE]);
  });

  test('/채울곳은 고칠 수 있는 문서에서만 가고, 갔으면 종이로 돌아간다', async () => {
    const tabOf = (editable: object) => ({ docId: 'd1', name: 'a.hwp', status: { state: 'ready', pageCount: 1, editable, save: { state: 'saved' }, originalKept: false, historyCount: 0 } }) as unknown as NonNullable<FeatureCtx['tab']>;
    const slot = vi.fn(async () => true);
    const { c, said } = ctx({ tab: tabOf({ editable: true, reason: null }), slot });
    expect(await runFeature({ kind: 'slot', arg: '' }, c)).toBe(true);
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    expect(said).toEqual([]);
    slot.mockResolvedValueOnce(false);
    expect(await runFeature({ kind: 'slot', arg: '' }, c)).toBe(false);
    expect(c.focusDoc).toHaveBeenCalledTimes(1);
    const view = ctx({ tab: tabOf({ editable: false, reason: 'DISTRIBUTION' }), slot });
    expect(await runFeature({ kind: 'slot', arg: '' }, view.c)).toBe(false);
    const none = ctx({ slot });
    expect(await runFeature({ kind: 'slot', arg: '' }, none.c)).toBe(false);
    expect([view.said, none.said].map((x) => x.length)).toEqual([1, 1]);
    expect(slot).toHaveBeenCalledTimes(2);
  });

  test('/음성모델은 설정 섬을 열기만 하고 받지 않는다(E2)', async () => {
    const modelDownload = vi.fn();
    const { c, said, layer } = ctx({ backend: { modelDownload } as unknown as FeatureCtx['backend'] });
    expect(await runFeature({ kind: 'voiceModel', arg: '' }, c)).toBe(true);
    expect(layer.opened).toBe(1);
    expect(said).toEqual([]);
    expect(modelDownload).not.toHaveBeenCalled();
    expect(await runFeature({ kind: 'voiceModel', arg: '' }, ctx({ layer: undefined }).c)).toBe(false);
  });

  test('/낱말은 설정 섬의 "녹음 낱말" 칸에 초점을 둔다(R3b)', async () => {
    const { c, layer } = ctx();
    document.body.innerHTML = '<div data-testid="words-section"><textarea disabled></textarea></div>';
    const field = document.querySelector('textarea')!;
    setTimeout(() => (field.disabled = false), 30); // 목록을 읽은 뒤에 풀린다
    expect(await runFeature({ kind: 'words', arg: '' }, c)).toBe(true);
    expect(layer.opened).toBe(1);
    expect(document.activeElement).toBe(field);
    document.body.innerHTML = '';
    expect(await runFeature({ kind: 'words', arg: '' }, ctx({ layer: undefined }).c)).toBe(false);
  });

  test('/모두제거는 설정 섬을 열기만 하고 지우지 않는다(A3)', async () => {
    const wipeRun = vi.fn();
    const { c, said, layer } = ctx({ backend: { wipeRun } as unknown as FeatureCtx['backend'] });
    expect(await runFeature({ kind: 'wipe', arg: '' }, c)).toBe(true);
    expect(layer.opened).toBe(1);
    expect(said).toEqual([]);
    expect(wipeRun).not.toHaveBeenCalled();
    expect(await runFeature({ kind: 'wipe', arg: '' }, ctx({ layer: undefined }).c)).toBe(false);
  });
});

describe('/녹음 (E3a)', () => {
  const ready = { docId: 'd1', name: '가.hwp', status: { state: 'ready' } } as unknown as NonNullable<FeatureCtx['tab']>;
  function rec(state: 'idle' | 'recording' | 'starting' = 'idle') {
    return { state, start: vi.fn(async () => true), stop: vi.fn(async () => true) };
  }

  test('녹음 중이 아니면 지금 탭 문서로 시작한다', async () => {
    const r = rec();
    const { c, said } = ctx({ tab: ready, rec: r });
    expect(await runFeature({ kind: 'record', arg: '' }, c)).toBe(true);
    expect(r.start).toHaveBeenCalledWith('d1');
    expect(said).toEqual([]);
  });

  test('녹음 중이면 멈춘다', async () => {
    const r = rec('recording');
    const { c } = ctx({ tab: ready, rec: r });
    expect(await runFeature({ kind: 'record', arg: '' }, c)).toBe(true);
    expect(r.stop).toHaveBeenCalled();
    expect(r.start).not.toHaveBeenCalled();
  });

  test('문서가 없으면 "먼저 문서를 여세요."', async () => {
    const r = rec();
    const { c, said } = ctx({ rec: r });
    expect(await runFeature({ kind: 'record', arg: '' }, c)).toBe(false);
    expect(said).toEqual(['먼저 문서를 여세요.']);
    expect(r.start).not.toHaveBeenCalled();
  });

  test('문서가 없으면 새 문서를 만들고, 열린 그 문서로 바로 녹음한다', async () => {
    const r = rec();
    const { c, said } = ctx({ rec: r, newReadyDoc: async () => 'd9' });
    expect(await runFeature({ kind: 'record', arg: '' }, c)).toBe(true);
    expect(r.start).toHaveBeenCalledWith('d9');
    expect(said).toEqual([]);
    // 만들지 못했으면(또는 이미 만드는 중이면) 시작하지 않는다.
    const no = rec();
    expect(await runFeature({ kind: 'record', arg: '' }, ctx({ rec: no, newReadyDoc: async () => null }).c)).toBe(false);
    expect(no.start).not.toHaveBeenCalled();
  });

  test('여는 중인 탭이면 새 문서를 만들지 않고 기다리라고 한다', async () => {
    const r = rec();
    const newReadyDoc = vi.fn(async () => 'd9');
    const { c, said } = ctx({ tab: { docId: 'd1', name: '가.hwp', status: { state: 'opening', elapsedMs: 0, stage: 'reading' } } as unknown as FeatureCtx['tab'], rec: r, newReadyDoc });
    expect(await runFeature({ kind: 'record', arg: '' }, c)).toBe(false);
    expect(said).toEqual(['문서가 열린 뒤에 다시 눌러 주세요.']);
    expect(newReadyDoc).not.toHaveBeenCalled();
    expect(r.start).not.toHaveBeenCalled();
  });
});

describe('/녹음목록', () => {
  test('문서가 없어도 목록을 열고, 자리가 없으면 막대를 둔다(까닭은 층이 말한다)', async () => {
    const a = ctx();
    expect(await runFeature({ kind: 'recordings', arg: '' }, a.c)).toBe(true);
    expect(a.said).toEqual([]);
    a.layer.openRecordings = () => false;
    expect(await runFeature({ kind: 'recordings', arg: '' }, a.c)).toBe(false);
    expect(a.said).toEqual([]);
  });
});

describe('/요약 (E3)', () => {
  const ready = { docId: 'd1', name: '가.hwp', status: { state: 'ready' } } as unknown as NonNullable<FeatureCtx['tab']>;
  const info = (recId: string, hasTranscript = true) => ({ recId, docId: 'd1', ms: 1000, hasTranscript });
  type State = 'idle' | 'starting' | 'recording' | 'stopping' | 'done';
  function setup(state: State, panel: ReturnType<typeof info> | null, list: ReturnType<typeof info>[], tab: FeatureCtx['tab'] = ready) {
    const recList = vi.fn(async () => list);
    const recStatus = vi.fn(async (): Promise<RecStatus> => ({ recording: false, recId: list.at(-1)?.recId ?? null, ms: 0, transcribing: false, lines: [] }));
    const summary = { request: vi.fn() };
    const rec = { state, info: panel, finishing: false, start: vi.fn(async () => true), stop: vi.fn(async () => true) };
    return { ...ctx({ tab, rec, summary, backend: { recList, recStatus } as unknown as FeatureCtx['backend'] }), rec, recList, recStatus, summary };
  }
  const run = (c: FeatureCtx) => runFeature({ kind: 'summary', arg: '' }, c);

  test('패널에 멈춘 녹음이 있으면 그것을 요약한다(목록은 묻지 않는다)', async () => {
    const s = setup('done', info('패널'), [info('옛')]);
    expect(await run(s.c)).toBe(true);
    expect(s.summary.request).toHaveBeenCalledWith('패널');
    expect(s.recList).not.toHaveBeenCalled();
  });

  test('패널이 없으면 이 문서에서 글이 있는 가장 나중 녹음', async () => {
    const s = setup('idle', null, [info('1'), info('2'), info('3', false)]);
    expect(await run(s.c)).toBe(true);
    expect(s.recList).toHaveBeenCalledWith('d1');
    expect(s.summary.request).toHaveBeenCalledWith('2');
    expect(s.said).toEqual([]);
  });

  test('새것부터 오는 목록(녹음한 때가 있다)에서도 가장 나중 녹음', async () => {
    const at = (recId: string, startedAtMs: number, has = true) => ({ ...info(recId, has), startedAtMs });
    const s = setup('idle', null, [at('3', 300, false), at('2', 200), at('1', 100)]);
    expect(await run(s.c)).toBe(true);
    expect(s.summary.request).toHaveBeenCalledWith('2');
  });

  test('녹음이 없으면 공문 카드를 띄우고 보낼 글을 보인다. 그사이 다른 일을 시작했으면 카드만 둔다', async () => {
    const calls: string[] = [];
    const brief = {
      open: async (id: string) => (calls.push(`열기 ${id}`), true),
      ask: async (id: string) => (calls.push(`보이기 ${id}`), true),
      giveUp: () => false,
    };
    const s = setup('idle', null, []);
    expect(await run({ ...s.c, brief })).toBe(true);
    expect([calls, s.said]).toEqual([['열기 d1', '보이기 d1'], []]);
    expect(await run({ ...s.c, brief, unmoved: () => false })).toBe(true);
    expect(calls).toEqual(['열기 d1', '보이기 d1', '열기 d1']);
    // 자리가 없거나 읽지 못했으면 짜지도 않는다.
    expect(await run({ ...s.c, brief, layer: { ...s.layer, hasRoom: () => false } })).toBe(false);
    expect(await run({ ...s.c, brief: { ...brief, open: async () => false } })).toBe(false);
    expect(calls).toHaveLength(3);
    expect(s.summary.request).not.toHaveBeenCalled();
  });

  test('녹음이 있으면 지금 그대로 녹음을 요약한다', async () => {
    const brief = { open: vi.fn(async () => true), ask: vi.fn(async () => true), giveUp: () => false };
    for (const list of [[info('1')], [info('1', false)]]) {
      const s = setup('idle', null, list);
      await run({ ...s.c, brief });
      expect(s.summary.request).toHaveBeenCalledTimes(list[0].hasTranscript ? 1 : 0);
    }
    expect([brief.open, brief.ask].map((f) => f.mock.calls.length)).toEqual([0, 0]);
  });

  test('녹음은 있는데 받아 적은 글이 없으면 그 까닭을 말한다', async () => {
    for (const s of [setup('idle', null, [info('1', false)]), setup('done', info('패널', false), [info('옛')])]) {
      expect(await run(s.c)).toBe(false);
      expect(s.said).toEqual(['받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요.']);
      expect(s.summary.request).not.toHaveBeenCalled();
    }
  });

  test('받아 적기를 마무리하는 중이면 기다리라고 하고, 조용히 앞 녹음을 요약하지 않는다', async () => {
    const wait = '받아 적기를 마무리하고 있습니다. 잠시 뒤에 다시 눌러 주세요.';
    // 패널에 떠 있는 녹음.
    const p = setup('done', info('패널', false), [info('옛')]);
    p.rec.finishing = true;
    expect(await run(p.c)).toBe(false);
    expect(p.said).toEqual([wait]);
    expect(p.summary.request).not.toHaveBeenCalled();
    // 마무리 중에 패널을 닫았다: 목록의 마지막 녹음에 아직 글이 없다.
    const s = setup('idle', null, [info('옛'), info('방금', false)]);
    s.recStatus.mockResolvedValue({ recording: false, recId: '방금', ms: 0, transcribing: true, lines: [] });
    expect(await run(s.c)).toBe(false);
    expect(s.said).toEqual([wait]);
    expect(s.summary.request).not.toHaveBeenCalled();
  });

  test('녹음 중이면 멈춘 뒤에 하라고 한다', async () => {
    for (const state of ['starting', 'recording', 'stopping'] as const) {
      const s = setup(state, null, [info('1')]);
      expect(await run(s.c)).toBe(false);
      expect(s.said).toEqual(['녹음을 멈춘 뒤에 요약할 수 있습니다.']);
      expect(s.summary.request).not.toHaveBeenCalled();
    }
  });

  test('문서가 없으면 "먼저 문서를 여세요.", 패널의 녹음은 문서가 없어도 요약한다', async () => {
    const s = setup('idle', null, [], null);
    expect(await run(s.c)).toBe(false);
    expect(s.said).toEqual(['먼저 문서를 여세요.']);
    const p = setup('done', info('패널'), [], null);
    expect(await run(p.c)).toBe(true);
    expect(p.summary.request).toHaveBeenCalledWith('패널');
  });
});

describe('/ai 끄기·/ai 켜기', () => {
  const ready = { docId: 'd1', name: 'a.hwp', status: { state: 'ready', editable: { editable: false, reason: 'PROTECTED' } } as unknown as DocStatus };
  async function run(arg: string, over: Partial<FeatureCtx> = {}, was = false, why = 'AI_OFF') {
    let off = was;
    const aiDoc = vi.fn(async (_: string, to?: boolean) => ({ off: (off = to ?? off), why: off ? why : null }));
    const ai = { cancel: vi.fn(() => true) };
    const brief = { open: async () => true, ask: async () => true, giveUp: vi.fn(() => true) };
    const { c, said } = ctx({ tab: ready, backend: { aiDoc } as unknown as FeatureCtx['backend'], ai, brief, ...over });
    const done = await runFeature({ kind: 'ai', arg }, c);
    return { done, said, aiDoc, ai, brief };
  }

  test('보기만 되는 문서도 끌 수 있고, 끄면 기다리던 부탁을 그만둔다', async () => {
    let r = await run('끄기');
    expect([r.done, r.said]).toEqual([true, [AI_TEXT.offDone]]);
    expect(r.aiDoc).toHaveBeenCalledWith('d1', true);
    expect(r.ai.cancel).toHaveBeenCalledWith('d1');
    expect(r.brief.giveUp).toHaveBeenCalledWith('d1');
    r = await run('켜기', {}, true);
    expect([r.done, r.said]).toEqual([true, [AI_TEXT.onDone]]);
    expect(r.aiDoc).toHaveBeenCalledWith('d1', false);
    expect(r.ai.cancel).not.toHaveBeenCalled();
  });

  test('인자가 없으면 지금 어떤지 알린다. 모르는 말이면 쓰는 법을 알리고 아무것도 바꾸지 않는다', async () => {
    let r = await run('');
    expect([r.done, r.said, r.aiDoc.mock.calls]).toEqual([true, [AI_TEXT.isOn], [['d1']]]);
    r = await run('', {}, true);
    expect(r.said).toEqual([AI_ERROR_TEXT.AI_OFF]);
    r = await run('', {}, true, 'AI_OFF_FULL');
    expect(r.said).toEqual([AI_ERROR_TEXT.AI_OFF_FULL]);
    expect(AI_ERROR_TEXT.AI_OFF_FULL).toContain('/ai 끈 기록 비우기');
    r = await run('살살');
    expect([r.done, r.said, r.aiDoc.mock.calls]).toEqual([false, [AI_TEXT.offUsage], []]);
  });

  test('적지 못하면 껐다고 하지 않는다. 문서가 없으면 먼저 열라고 한다', async () => {
    const aiDoc = vi.fn(async () => { throw new BackendError({ code: 'WRITE_FAILED', message: '파일을 쓰지 못했습니다.' }); });
    let r = await run('끄기', { backend: { aiDoc } as unknown as FeatureCtx['backend'] });
    expect([r.done, r.said]).toEqual([false, [AI_TEXT.offFailed(true)]]);
    r = await run('켜기', { backend: { aiDoc } as unknown as FeatureCtx['backend'] });
    expect([r.done, r.said]).toEqual([false, [AI_TEXT.offFailed(false)]]);
    for (const tab of [null, { ...ready, status: { state: 'opening', elapsedMs: 0, stage: 'reading' } as unknown as DocStatus }]) {
      r = await run('끄기', { tab });
      expect([r.done, r.said, r.aiDoc.mock.calls]).toEqual([false, [AI_TEXT.offNoDoc], []]);
    }
  });

  test('끈 기록 비우기는 문서가 없어도 되고, 묻고 읽을 틈이 지난 뒤 한 번 더 눌러야 비운다', async () => {
    let now = 100_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const aiOffClear = vi.fn(async () => {});
    const over = { tab: null, backend: { aiOffClear } as unknown as FeatureCtx['backend'] };
    const again = () => run('끈 기록 비우기', over);
    let r = await again();
    expect([r.done, r.said]).toEqual([false, [AI_TEXT.offClearAsk]]);
    now += 100;
    r = await again();
    expect([r.done, r.said, aiOffClear.mock.calls.length]).toEqual([false, [AI_TEXT.offClearAsk], 0]);
    now += 400;
    r = await again();
    expect([r.done, r.said, aiOffClear.mock.calls.length]).toEqual([true, [AI_TEXT.offCleared], 1]);
    // 오래 지난 물음으로는 비우지 않는다.
    await again();
    now += 60_000;
    r = await again();
    expect([r.done, aiOffClear.mock.calls.length]).toEqual([false, 1]);
    aiOffClear.mockRejectedValueOnce(new BackendError({ code: 'WRITE_FAILED', message: '' }));
    now += 500;
    r = await again();
    expect([r.done, r.said]).toEqual([false, [AI_TEXT.offClearFailed]]);
    vi.restoreAllMocks();
  });

  test('명령 목록의 세 줄은 명령으로 읽히고, /ai까지만 치면 끄기가 아니라 보기가 먼저다', () => {
    expect(aiItems().map((i) => parseCommand(i.name))).toEqual(['', '끄기', '켜기'].map((arg) => ({ kind: 'ai', arg })));
    expect(filterItems(aiItems(), '/ai').map((i) => i.id)).toEqual(['ai', 'aiOff', 'aiOn']);
  });
});

describe('/쪽 12', () => {
  const run = async (arg: string, total: number | null = null) => {
    const goToPage = vi.fn(async () => total);
    const showAll = vi.fn(async () => {});
    const { c, said } = ctx({ view: { goToPage, showAll } as unknown as FeatureCtx['view'] });
    return { done: await runFeature({ kind: 'pages', arg }, c), goToPage, showAll, said, focusDoc: c.focusDoc };
  };

  test('번호를 주면 그 쪽으로 가고 종이로 돌아간다', async () => {
    for (const arg of ['12', '12쪽']) {
      const r = await run(arg);
      expect([r.done, r.goToPage.mock.calls, r.said]).toEqual([true, [[12]], []]);
      expect(r.focusDoc).toHaveBeenCalledTimes(1);
      expect(r.showAll).not.toHaveBeenCalled();
    }
  });

  test('없는 쪽이면 몇 쪽까지인지, 숫자가 아니면 쓰는 법을 알리고 막대를 둔다', async () => {
    const r = await run('9', 4);
    expect([r.done, r.said]).toEqual([false, ['4쪽까지 있습니다.']]);
    const bad = await run('끝');
    expect([bad.done, bad.goToPage.mock.calls.length]).toEqual([false, 0]);
    expect(bad.said).toEqual(['/쪽 12처럼 쪽 번호를 적어 주세요.']);
  });

  test('인자가 없으면 모두 보기', async () => {
    const r = await run('');
    expect([r.done, r.showAll.mock.calls.length]).toEqual([true, 1]);
  });
});

// 녹음 요약(첫 바퀴 E3): 세션, 카드, 문서에 넣을 글, 커서 자리에 넣기.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { BackendError, type RecSummary } from '../backend';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import FeatureLayer from '../features/FeatureLayer.svelte';
import { insertLines } from './insertLines';
import { RecSession, type ConsentStore } from './recSession.svelte';
import SummaryCard from './SummaryCard.svelte';
import { SummarySession } from './summarySession.svelte';
import { summaryInsertText, summaryParaLines, ungroundedCount } from './summaryText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function consentStore(seen: boolean): ConsentStore & { marks: number } {
  return { marks: 0, seen: () => seen, markSeen() { this.marks++; } };
}

const RESP: RecSummary = {
  recId: 'rec-1',
  summary: '발표 준비를 이야기했습니다.',
  decisions: [
    { text: '자료를 모은다', sources: [{ line: 0, startMs: 0 }, { line: 2, startMs: 192_000 }], grounded: true },
    { text: '지어낸 결정', sources: [], grounded: false },
  ],
  todos: [
    { text: '초안 만들기', owner: '총무', due: '금요일', sources: [{ line: 1, startMs: 5000 }], grounded: true },
    { text: '방 알아보기', due: '내일', sources: [{ line: 1, startMs: 5000 }], grounded: true },
    { text: '인쇄하기', sources: [{ line: 1, startMs: 5000 }], grounded: true },
    { text: '지어낸 할 일', owner: '누군가', sources: [], grounded: false },
  ],
};

function setup(over: { noticed?: boolean } = {}) {
  const backend = new FakeBackend();
  const said: string[] = [];
  const copied: string[] = [];
  const consent = consentStore(over.noticed ?? true);
  const session = new SummarySession(backend, (m) => void said.push(m), { consent, writeClipboard: async (t) => void copied.push(t) });
  return { backend, said, copied, consent, session };
}

/** 손으로 푸는 답. */
function held() {
  let resolve: (r: RecSummary) => void = () => {};
  let reject: (e: unknown) => void = () => {};
  const p = new Promise<RecSummary>((a, b) => ((resolve = a), (reject = b)));
  return { p, resolve, reject };
}

describe('문서에 넣을 글', () => {
  test('갈래 차례와 줄 꼴, 근거 없는 항목은 뺀다', () => {
    expect(summaryInsertText(RESP)).toBe(
      ['요약', '발표 준비를 이야기했습니다.', '결정 사항', '- 자료를 모은다', '할 일', '- 초안 만들기 (담당: 총무, 기한: 금요일)', '- 방 알아보기 (기한: 내일)', '- 인쇄하기'].join('\n'),
    );
    expect(ungroundedCount(RESP)).toBe(2);
  });

  test('빈 갈래(근거 있는 항목이 없는 것 포함)는 제목째 뺀다', () => {
    const only = { ...RESP, decisions: [RESP.decisions[1]], todos: [] };
    expect(summaryInsertText(only)).toBe('요약\n발표 준비를 이야기했습니다.');
    expect(summaryInsertText({ ...RESP, decisions: [] })).not.toContain('결정 사항');
  });

  test('마크다운에는 갈래 이름이 제목 2, 항목이 글머리표, 요약 글은 문단이 된다', () => {
    const h = (text: string) => ({ text, block: { kind: 'heading', value: 2 } });
    const p = (text: string) => ({ text, block: { kind: 'body' } });
    const li = (text: string) => ({ text, block: { kind: 'bullet' } });
    expect(summaryParaLines({ ...RESP, summary: '첫 문단\n\n둘째 문단', decisions: [{ ...RESP.decisions[0], text: '자료를\n모은다' }] })).toEqual([
      h('요약'), p('첫 문단'), p('둘째 문단'), h('결정 사항'), li('자료를 모은다'),
      h('할 일'), li('초안 만들기 (담당: 총무, 기한: 금요일)'), li('방 알아보기 (기한: 내일)'), li('인쇄하기'),
    ]);
  });
});

describe('SummarySession', () => {
  test('누를 때만 보내고, 만들어 둔 것과 다시 요약을 가려 부른다', async () => {
    const s = setup();
    const call = vi.spyOn(s.backend, 'aiSummarize').mockResolvedValue(RESP);
    expect(s.session.open).toBe(false);
    expect(await s.session.run('rec-1')).toBe(true);
    expect(s.session.phase).toBe('shown');
    await s.session.run('rec-1', true);
    expect(call.mock.calls).toEqual([['rec-1', false], ['rec-1', true]]);
    expect(await s.session.copy()).toBe(true);
    expect(s.copied).toEqual([summaryInsertText(RESP)]);
  });

  test('처음 `/요약`은 보내기 전에 무엇을 보내는지 먼저 보인다', async () => {
    const s = setup({ noticed: false });
    const call = vi.spyOn(s.backend, 'aiSummarize').mockResolvedValue(RESP);
    s.session.request('rec-1');
    expect(s.session.phase).toBe('ask');
    expect(call).not.toHaveBeenCalled();
    await s.session.run('rec-1');
    expect(s.consent.marks).toBe(1);
    s.session.close();
    s.session.request('rec-1');
    expect(s.session.phase).toBe('busy');
    await settle();
    expect(s.session.phase).toBe('shown');
    expect(s.consent.marks).toBe(1);
  });

  test('그만두면 요약만 그만두고 늦게 온 답은 버린다', async () => {
    const s = setup();
    const h = held();
    vi.spyOn(s.backend, 'aiSummarize').mockReturnValue(h.p);
    const run = s.session.run('rec-1');
    expect(s.session.busy).toBe(true);
    s.session.cancel();
    expect(s.session.open).toBe(false);
    expect(s.backend.calls.filter((c) => c.name === 'ai_cancel').map((c) => c.args)).toEqual([{ target: 'summary' }]);
    h.resolve(RESP);
    expect(await run).toBe(false);
    expect(s.session.open).toBe(false);
    expect(s.said).toEqual(['요약을 그만두었습니다.']);
  });

  test('다시 요약하다 그만두거나 실패하면 보이던 요약으로 돌아간다', async () => {
    const s = setup();
    const call = vi.spyOn(s.backend, 'aiSummarize').mockResolvedValue(RESP);
    await s.session.run('rec-1');
    call.mockRejectedValue(new BackendError({ code: 'AI_OFFLINE', message: '원문' }));
    expect(await s.session.run('rec-1', true)).toBe(false);
    expect(s.session.phase).toBe('shown');
    expect(s.session.resp).toEqual(RESP);
    expect(s.said.at(-1)).toContain('다시 요약해 주세요');
    // 다른 녹음이면 옛 요약을 보이지 않는다.
    await s.session.run('rec-2');
    expect(s.session.open).toBe(false);
  });

  test('오류는 사용자 말 한 줄로: 키가 없으면 말로 고치기와 같은 안내', async () => {
    const s = setup();
    const want: [string, string][] = [
      ['AI_NO_KEY', '/설정에서 API 키를 넣으면 AI가 도와줍니다.'],
      ['NO_TRANSCRIPT', '받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요.'],
      ['REC_BUSY', '녹음을 멈춘 뒤에 요약할 수 있습니다.'],
      ['AI_TOO_LONG', '받아 적은 글이 너무 길어 한 번에 요약할 수 없습니다.'],
      [
        'AI_OFF',
        'AI를 끈 문서의 녹음이거나 어느 문서의 것인지 알 수 없어 요약하지 않습니다. 그 문서가 있으면 /ai 켜기를 치고 다시 요약해 주세요. 녹음은 그대로입니다.',
      ],
      ['AI_OFF_UNREAD', 'AI를 끈 기록을 읽을 수 없어 모든 요약을 막았습니다. 녹음한 문서에서 /ai 켜기를 치거나 /ai 끈 기록 비우기로 모두 풀 수 있습니다. 녹음은 그대로입니다.'],
    ];
    for (const [code, text] of want) {
      s.backend.summaryRejects.push(code as never);
      expect(await s.session.run('rec-1')).toBe(false);
      expect(s.said.at(-1)).toBe(text);
      expect(s.session.open).toBe(false);
    }
  });

  test('멈춘 녹음을 아직 받아 적고 있으면 "녹음 중"이라 하지 않고 기다리라고 한다', async () => {
    const s = setup();
    const doc = s.backend.addEditable('회의.hwp', ['가나다']);
    const first = await s.backend.recStart(doc.docId);
    expect(await s.session.run(first.recId)).toBe(false);
    expect(s.said.at(-1)).toBe('녹음을 멈춘 뒤에 요약할 수 있습니다.');
    s.backend.pushRecLine({ startMs: 0, endMs: 5000, text: '첫 줄' });
    s.backend.recLate = true;
    await s.backend.recStop();
    const wait = '받아 적기를 마무리하고 있습니다. 잠시 뒤에 다시 눌러 주세요.';
    expect(await s.session.run(first.recId)).toBe(false);
    expect(s.said.at(-1)).toBe(wait);
    expect(s.session.open).toBe(false);
    // 그사이 다른 녹음을 시작했어도 앞 녹음은 마무리 중이다.
    await s.backend.recStart(doc.docId);
    await s.session.run(first.recId);
    expect(s.said.at(-1)).toBe(wait);
  });
});

describe('SummaryCard', () => {
  async function card(props: { lineCount?: number; oninsert?: (t: string) => Promise<boolean>; onjump?: (n: number) => void } = {}, resp = RESP) {
    const s = setup();
    vi.spyOn(s.backend, 'aiSummarize').mockResolvedValue(resp);
    const target = document.createElement('div');
    document.body.append(target);
    const run = s.session.run('rec-1');
    const comp = mount(SummaryCard, { target, props: { session: s.session, ...props } });
    cleanup.push(() => void unmount(comp));
    flushSync();
    const busy = target.textContent;
    await run;
    await settle();
    const button = (name: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.startsWith(name)) as HTMLButtonElement;
    return { ...s, target, busy, button };
  }

  test('요약·결정·할 일과 근거 시각, 근거 없는 항목 표시', async () => {
    const jumped: number[] = [];
    const c = await card({ lineCount: 2, onjump: (n) => void jumped.push(n) });
    expect(c.busy).toContain('요약하는 중…');
    expect(c.busy).toContain('그만두기');
    const items = [...c.target.querySelectorAll('li')].map((x) => x.textContent?.replace(/\s+/g, ' ').trim());
    expect(items[0]).toContain('자료를 모은다');
    expect(items[1]).toContain('근거를 찾지 못함');
    expect(items[2]).toContain('담당: 총무, 기한: 금요일');
    expect(c.target.querySelector('[data-testid="summary-skip"]')?.textContent).toBe('근거를 찾지 못한 항목 2개는 넣지 않습니다.');
    // 패널에 있는 줄(0·1)은 단추, 없는 줄(2)은 시각만 글로.
    const first = c.target.querySelector('li')!;
    expect([...first.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['00:00']);
    expect(first.querySelector('span.src')?.textContent).toBe('03:12');
    first.querySelector('button')!.click();
    expect(jumped).toEqual([0]);
    // 답이 왔을 때 초점이 카드 안이면 첫 단추로.
    expect(document.activeElement?.textContent).toBe('문서에 넣기');
  });

  test('근거 없는 항목이 없으면 안내도 없다', async () => {
    const c = await card({}, { ...RESP, decisions: [], todos: [RESP.todos[0]] });
    expect(c.target.querySelector('[data-testid="summary-skip"]')).toBeNull();
  });

  test('넣으면 닫히고, 넣지 못하면 남는다', async () => {
    const sent: string[] = [];
    let ok = false;
    const c = await card({ oninsert: async (t) => (sent.push(t), ok) });
    c.button('문서에 넣기').click();
    await settle();
    expect(sent).toEqual([summaryInsertText(RESP)]);
    expect(c.session.open).toBe(true);
    ok = true;
    c.button('문서에 넣기').click();
    await settle();
    expect(c.session.open).toBe(false);
  });

  test('Esc: 조합 중이면 두고, 보이는 중이면 닫는다', async () => {
    const c = await card();
    const box = c.target.querySelector('section')!;
    box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
    expect(c.session.open).toBe(true);
    box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(c.session.open).toBe(false);
  });
});

describe('패널과 카드', () => {
  async function layer(noticed: boolean) {
    const backend = new FakeBackend();
    const doc = backend.addEditable('회의.hwp', ['가나다']);
    const said: string[] = [];
    const rec = new RecSession(backend, (m) => void said.push(m), { pollMs: 1_000_000, consent: consentStore(true) });
    const summary = new SummarySession(backend, (m) => void said.push(m), { consent: consentStore(noticed) });
    cleanup.push(() => rec.dispose());
    const target = document.createElement('div');
    document.body.append(target);
    const props = $state<{ rec: RecSession; summary: SummarySession; activeDocId: string | null }>({ rec, summary, activeDocId: doc.docId });
    const comp = mount(FeatureLayer, { target, props });
    cleanup.push(() => void unmount(comp));
    await rec.start(doc.docId);
    await settle();
    const button = (name: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.startsWith(name));
    return { backend, rec, summary, target, props, button, said };
  }

  test('멈춘 뒤 글이 있으면 "요약하기"가 첫 단추이고 초점을 받는다. 안내는 처음 보내기 전에만', async () => {
    const l = await layer(false);
    l.backend.pushRecLine({ startMs: 0, endMs: 5000, text: '첫 줄' });
    l.backend.pushRecLine({ startMs: 5000, endMs: 9000, text: '둘째 줄' });
    expect(l.button('요약하기')).toBeUndefined();
    l.button('멈추기')!.focus();
    l.button('멈추기')!.click();
    await settle();
    await settle();
    expect(document.activeElement?.textContent).toBe('요약하기');
    expect(l.target.querySelector('.btns button')?.textContent).toBe('요약하기');
    expect(l.target.querySelector('[data-testid="summary-notice"]')?.textContent).toBe(
      '받아 적은 글만 AI로 보냅니다. 소리는 보내지 않고, 전화번호·주민등록번호 같은 것은 가립니다. 놓치는 것이 있을 수 있습니다.',
    );
    expect(l.backend.calls.some((c) => c.name === 'ai_summarize'), '저절로 보내지 않는다').toBe(false);
    l.button('요약하기')!.click();
    await settle();
    expect(l.target.querySelector('[data-testid="summary-card"]')?.getAttribute('data-phase')).toBe('shown');
    expect(l.target.querySelector('[data-testid="rec-panel"]')?.classList.contains('compact')).toBe(true);
    // 근거 시각을 누르면 패널의 그 줄이 밝아진다.
    (l.target.querySelectorAll('button.src')[1] as HTMLButtonElement).click();
    await settle();
    expect(l.target.querySelector('.line.lit')?.textContent).toContain('둘째 줄');
    l.button('닫기')!.click();
    l.summary.close();
    await settle();
    expect(l.target.querySelector('[data-testid="summary-notice"]')).toBeNull();
  });

  test('받아 적기를 마무리하는 동안은 한 줄로 알리고, "요약하기"는 끝난 뒤에 뜬다', async () => {
    const l = await layer(true);
    l.backend.recLate = true;
    await l.rec.stop();
    await settle();
    const line = () => l.target.querySelector('[data-testid="rec-finishing"]');
    expect(line()?.textContent).toBe('받아 적기를 마무리하는 중…');
    expect(l.button('요약하기')).toBeUndefined();
    l.backend.pushRecLine({ startMs: 0, endMs: 5000, text: '늦은 줄' });
    await l.rec.poll();
    await settle();
    expect(l.target.querySelector('.line')?.textContent).toContain('늦은 줄');
    expect(l.button('요약하기')).toBeUndefined();
    l.backend.finishRecTranscript();
    await l.rec.poll();
    await settle();
    expect(line()).toBeNull();
    l.button('요약하기')!.click();
    await settle();
    expect(l.target.querySelector('[data-testid="summary-card"]')?.getAttribute('data-phase')).toBe('shown');
  });

  test('마무리하는 동안은 "받아 적은 글이 아직 없습니다"를 보이지 않는다', async () => {
    const l = await layer(true);
    l.backend.voiceModel = { ...l.backend.voiceModel, present: true };
    let now = 1000;
    l.backend.recClock = () => now;
    await l.rec.stop();
    await l.rec.start(l.props.activeDocId!);
    now += 9000;
    l.backend.recLate = true;
    await l.rec.stop();
    await settle();
    const none = () => l.target.querySelector('[data-testid="rec-nolines"]');
    expect(none()).toBeNull();
    l.backend.finishRecTranscript();
    await l.rec.poll();
    await settle();
    expect(none()).not.toBeNull();
  });

  test('받아 적은 글이 없으면 "요약하기"가 없다', async () => {
    const l = await layer(true);
    await l.rec.stop();
    await settle();
    expect(l.button('요약하기')).toBeUndefined();
  });

  test('녹음한 문서의 탭을 닫거나 옮겨도 패널이 남아 멈출 수 있다', async () => {
    const l = await layer(true);
    for (const id of ['다른 문서', null]) {
      l.props.activeDocId = id;
      await settle();
      expect(l.rec.recording).toBe(true);
      expect(l.button('멈추기')).toBeDefined();
    }
    l.button('멈추기')!.click();
    await settle();
    expect(l.rec.state).toBe('done');
  });
});

describe('insertLines', () => {
  async function editor(name: string, paras: string[]) {
    const backend = new FakeBackend();
    const doc = backend.addEditable(name, paras);
    const rejected: string[] = [];
    const ed = new EditorSession(backend, doc.docId, () => {}, () => 0, (e) => void rejected.push(e.code));
    cleanup.push(() => ed.dispose());
    const all = async () => {
      const start = at(0, 0);
      const end = (await backend.docMove(doc.docId, start, 'docEnd', null)).pos;
      return (await backend.docText(doc.docId, start, end)).split('\n');
    };
    return { backend, id: doc.docId, ed, rejected, all };
  }
  const at = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });
  const put = (ed: EditorSession, pos: ReturnType<typeof at>) => {
    ed.caret = { pos, rect: { page: 0, x: 0, y: 0, height: 10 } } as unknown as NonNullable<EditorSession['caret']>;
  };

  test('커서가 없으면 넣지 않는다', async () => {
    const e = await editor('가.hwp', ['가나다라']);
    expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('noCaret');
    expect(e.backend.calls.some((c) => c.name === 'doc_edit')).toBe(false);
  });

  test('문단을 가르지 않는다: 가운데·끝이면 그 문단 뒤, 맨 앞이면 그 앞, 빈 문단이면 그 문단에. 되돌리기 한 번', async () => {
    const paras = ['가나다라', '', '끝문단'];
    for (const [pos, want] of [
      [at(0, 0), ['요약', '둘째', '가나다라', '', '끝문단']],
      [at(0, 2), ['가나다라', '요약', '둘째', '', '끝문단']],
      [at(0, 4), ['가나다라', '요약', '둘째', '', '끝문단']],
      [at(1, 0), ['가나다라', '요약', '둘째', '끝문단']],
      // 문서의 마지막 문단(뒤 문단이 없다).
      [at(2, 1), ['가나다라', '', '끝문단', '요약', '둘째']],
      [at(2, 3), ['가나다라', '', '끝문단', '요약', '둘째']],
    ] as const) {
      const why = JSON.stringify(pos);
      const e = await editor('가.hwp', paras);
      put(e.ed, pos as ReturnType<typeof at>);
      expect(await insertLines(e.ed, e.backend, e.id, '요약\n둘째'), why).toBe('done');
      expect(await e.all(), why).toEqual(want);
      expect(e.backend.calls.filter((c) => c.name === 'doc_edit'), why).toHaveLength(1);
      expect(e.rejected).toEqual([]);
      e.ed.dispatch({ kind: 'undo' });
      await e.ed.idle();
      expect(await e.all(), why).toEqual(paras);
    }
  });

  test('누름틀로 시작하는 문단이면 틀에 들지 않게 나눈 뒤에 넣는다', async () => {
    const split = (p: ReturnType<typeof at>) => ({ kind: 'SplitParagraph', at: p });
    const type = (p: ReturnType<typeof at>, text: string) => ({ kind: 'InsertText', at: p, text });
    for (const [para, cmds, want] of [
      // 틀뿐인 문단은 글이 없어 빈 문단처럼 보인다. 그 뒤에 넣는다.
      [1, [split(at(1, 0)), type(at(2, 0), '요약'), split(at(2, 2)), type(at(3, 0), '둘째')], ['가나다라', '', '요약', '둘째', '끝']],
      // 글이 더 있으면 먼저 나누고 앞 문단에 넣는다.
      [0, [split(at(0, 0)), type(at(0, 0), '요약'), split(at(0, 2)), type(at(1, 0), '둘째')], ['요약', '둘째', '가나다라', '', '끝']],
    ] as const) {
      const e = await editor('가.hwp', ['가나다라', '', '끝']);
      put(e.ed, at(para, 0));
      const real = e.backend.docCaret.bind(e.backend);
      vi.spyOn(e.backend, 'docCaret').mockImplementation(async (...a) => ({ ...(await real(...a))!, slot: true }));
      const edit = vi.spyOn(e.backend, 'docEdit');
      expect(await insertLines(e.ed, e.backend, e.id, '요약\n둘째')).toBe('done');
      expect(edit.mock.calls[0][1]).toEqual(cmds);
      expect(await e.all()).toEqual(want);
    }
  });

  test('선택이 있어도 고른 글을 지우지 않고 커서가 있는 문단 뒤에 넣는다', async () => {
    const e = await editor('가.hwp', ['가나다라', '끝']);
    put(e.ed, at(0, 3));
    e.ed.selection = { anchor: at(0, 1), focus: at(0, 3), rects: [] };
    expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('done');
    expect(await e.all()).toEqual(['가나다라', '요약', '끝']);
  });

  test('줄에 남은 글이 먼저 들어가고, 그 뒤의 커서로 자리를 정한다', async () => {
    const e = await editor('가.hwp', ['가나다라', '끝']);
    put(e.ed, at(0, 4));
    e.ed.dispatch({ kind: 'type', text: '마' });
    const r = insertLines(e.ed, e.backend, e.id, '요약');
    // 누른 뒤에 친 글은 넣은 글 뒤에 간다(그사이 자리가 어긋나지 않는다).
    e.ed.dispatch({ kind: 'type', text: '바' });
    expect(await r).toBe('done');
    await e.ed.idle();
    expect(await e.all()).toEqual(['가나다라마', '요약바', '끝']);
  });

  const LINES = [
    { text: '요약', block: { kind: 'heading', value: 2 } },
    { text: '하나', block: { kind: 'bullet' } },
  ] as const;

  test('줄마다 종류를 정한다: 앞뒤 문단은 그대로고 커서는 넣은 글 뒤. 한 묶음, 되돌리기 한 번', async () => {
    const paras = ['앞글', '', '뒷글'];
    for (const [pos, want, kinds, caret] of [
      [at(0, 0), ['요약', '하나', '앞글', '', '뒷글'], ['heading', 'bullet', 'body'], at(2, 0)],
      [at(0, 1), ['앞글', '요약', '하나', '', '뒷글'], ['body', 'heading', 'bullet', 'body'], at(2, 2)],
      [at(1, 0), ['앞글', '요약', '하나', '뒷글'], ['body', 'heading', 'bullet', 'body'], at(2, 2)],
    ] as const) {
      const why = JSON.stringify(pos);
      const e = await editor('가.md', [...paras]);
      put(e.ed, pos as ReturnType<typeof at>);
      expect(await insertLines(e.ed, e.backend, e.id, '요약\n- 하나', LINES), why).toBe('done');
      expect(await e.all(), why).toEqual(want);
      for (const [i, kind] of kinds.entries()) expect((await e.backend.docFormat(e.id, at(i, 0), at(i, 0))).block?.kind, `${why} ${i}`).toBe(kind);
      expect(e.ed.caret?.pos, why).toEqual(caret);
      expect(e.backend.calls.filter((c) => c.name === 'doc_edit'), why).toHaveLength(1);
      e.ed.dispatch({ kind: 'undo' });
      await e.ed.idle();
      expect(await e.all(), why).toEqual(paras);
    }
  });

  test('종류를 정할 수 없는 자리면 글자 그대로 넣는다(알림 없이)', async () => {
    const e = await editor('가.md', ['가나다라']);
    put(e.ed, at(0, 4));
    e.backend.rejectNextEdit('MD_BLOCK_KIND');
    expect(await insertLines(e.ed, e.backend, e.id, '요약\n- 하나', LINES)).toBe('done');
    expect(await e.all()).toEqual(['가나다라', '요약', '- 하나']);
    expect(e.rejected).toEqual([]);
  });

  test('거절되면 failed(까닭은 편집 세션이 알린다)', async () => {
    const e = await editor('가.hwp', ['가나다라']);
    put(e.ed, at(0, 4));
    e.backend.rejectNextEdit('PART_LOCKED');
    expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('failed');
    expect(e.rejected).toEqual(['PART_LOCKED']);
  });
});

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
import { summaryInsertText, ungroundedCount } from './summaryText';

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
      ['BAD_ARGS', '받아 적은 글이 너무 길어 한 번에 요약할 수 없습니다.'],
    ];
    for (const [code, text] of want) {
      s.backend.summaryRejects.push(code as never);
      expect(await s.session.run('rec-1')).toBe(false);
      expect(s.said.at(-1)).toBe(text);
      expect(s.session.open).toBe(false);
    }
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
      '받아 적은 글만 AI로 보냅니다. 소리는 보내지 않고, 전화번호·주민등록번호 같은 것은 가립니다.',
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
    const all = () => backend.docText(doc.docId, { section: 0, para: 0, offset: 0, cell: [] }, { section: 0, para: 99, offset: 0, cell: [] });
    return { backend, id: doc.docId, ed, rejected, all };
  }
  const at = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });

  test('커서가 없으면 넣지 않는다', async () => {
    const e = await editor('가.hwp', ['가나다라']);
    expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('noCaret');
    expect(e.backend.calls.some((c) => c.name === 'doc_edit')).toBe(false);
  });

  test('한 요청으로 넣고, 줄 가운데면 앞뒤 글과 엉키지 않게 나눈다', async () => {
    for (const [offset, want] of [[0, '\n'], [2, '\n\n'], [4, '\n']] as const) {
      const e = await editor('가.hwp', ['가나다라', '끝']);
      e.ed.caret = { pos: at(0, offset), rect: { page: 0, x: 0, y: 0, height: 10 } } as unknown as NonNullable<EditorSession['caret']>;
      expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('done');
      const edits = e.backend.calls.filter((c) => c.name === 'doc_edit');
      expect(edits).toHaveLength(1);
      const cmds = (edits[0].args as { cmds: { kind: string }[] }).cmds;
      expect(cmds.filter((c) => c.kind === 'SplitParagraph')).toHaveLength(want.length);
      expect(cmds.filter((c) => c.kind === 'InsertText')).toHaveLength(1);
      expect(e.rejected).toEqual([]);
    }
  });

  test('거절되면 failed(까닭은 편집 세션이 알린다)', async () => {
    const e = await editor('가.hwp', ['가나다라']);
    e.ed.caret = { pos: at(0, 4), rect: { page: 0, x: 0, y: 0, height: 10 } } as unknown as NonNullable<EditorSession['caret']>;
    e.backend.rejectNextEdit('PART_LOCKED');
    expect(await insertLines(e.ed, e.backend, e.id, '요약')).toBe('failed');
    expect(e.rejected).toEqual(['PART_LOCKED']);
  });
});

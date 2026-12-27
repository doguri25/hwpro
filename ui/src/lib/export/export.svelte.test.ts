import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import FeatureLayer from '../features/FeatureLayer.svelte';
import { runFeature, type FeatureCtx, type FeatureLayerApi } from '../features/barCommands';
import PdfCard from './PdfCard.svelte';
import PrintCard from './PrintCard.svelte';
import { EXPORT_TEXT, clampCopies, exportedText, pathsWarning, pdfNameOf, printedText } from './exportText';
import type { ExportDeps, Printer } from './types';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  localStorage.clear();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function setup(opts: { inApp?: boolean } = {}) {
  const backend = new FakeBackend();
  const doc = backend.addEditable('보고서.hwp', ['가나다']);
  const said: string[] = [];
  const deps: ExportDeps = { backend, docId: doc.docId, name: '보고서.hwp', inApp: opts.inApp ?? false, say: (m) => void said.push(m), missed: (m) => void said.push(m) };
  const closed = vi.fn();
  return { backend, doc, said, deps, closed };
}

function mountPdf(s: ReturnType<typeof setup>) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(PdfCard, { target, props: { deps: s.deps, onclose: s.closed } });
  cleanup.push(() => void unmount(comp));
  flushSync();
  const card = () => target.querySelector<HTMLElement>('[data-testid="pdf-card"]')!;
  const range = () => target.querySelector<HTMLInputElement>('#pdf-range')!;
  return { target, card, range };
}

function mountPrint(s: ReturnType<typeof setup>, printers = [{ name: 'Office_Laser', isDefault: false }, { name: 'Color_Inkjet', isDefault: true }]) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(PrintCard, { target, props: { deps: s.deps, printers, onclose: s.closed } });
  cleanup.push(() => void unmount(comp));
  flushSync();
  const q = <T extends Element>(sel: string) => target.querySelector<T>(sel)!;
  return {
    target,
    card: () => q<HTMLElement>('[data-testid="print-card"]'),
    printer: () => q<HTMLSelectElement>('#print-printer'),
    range: () => q<HTMLInputElement>('#print-range'),
    copies: () => q<HTMLInputElement>('#print-copies'),
    duplex: () => q<HTMLInputElement>('input[type="checkbox"]'),
  };
}

function type(input: HTMLInputElement, text: string): void {
  input.value = text;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

function key(el: Element, k: string, init: KeyboardEventInit = {}): KeyboardEvent {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(e);
  return e;
}

describe('PDF 카드', () => {
  test('pdf_card_enter_exports_with_range: 이름·같은 폴더가 미리 차 있고 Enter 한 번으로 쪽 범위를 넣어 내보낸다', async () => {
    const s = setup();
    const { target, card, range } = mountPdf(s);
    expect(target.querySelector('[data-testid="pdf-name"]')!.textContent).toBe('보고서.pdf');
    expect(target.querySelector('[data-testid="pdf-place"]')!.textContent).toBe('원본과 같은 폴더');
    // 카드가 열리면 초점이 Enter만 누르면 되는 자리(카드)에 있다.
    expect(document.activeElement).toBe(card());
    expect(target.textContent).not.toContain('/');
    // 앱이 아니면 "다른 곳에…"는 없다.
    expect([...target.querySelectorAll('button')].some((b) => b.textContent?.includes('다른 곳에'))).toBe(false);

    type(range(), '1-3, 5');
    expect(key(range(), 'Enter').defaultPrevented).toBe(true);
    await settle();
    expect(s.backend.calls.filter((c) => c.name === 'pdf_export')).toEqual([{ name: 'pdf_export', args: { docId: s.doc.docId, range: '1-3, 5' } }]);
    expect(s.said).toEqual(['보고서.pdf로 내보냈습니다']);
    expect(s.closed).toHaveBeenCalledTimes(1);
  });

  test('범위를 비우면 range 없이 모든 쪽', async () => {
    const s = setup();
    const { card } = mountPdf(s);
    key(card(), 'Enter');
    await settle();
    expect(s.backend.calls.find((c) => c.name === 'pdf_export')!.args).toEqual({ docId: s.doc.docId });
  });

  test('pdf_card_shows_paths_warning: 그림으로 들어간 쪽을 알린다(여러 쪽이면 "3, 5쪽")', async () => {
    const s = setup();
    s.backend.setPdfAnswer({ name: '보고서.pdf', pages: 5, textAsPaths: [3], needsPlace: false });
    const a = mountPdf(s);
    key(a.card(), 'Enter');
    await settle();
    expect(s.said).toEqual(['보고서.pdf로 내보냈습니다. 3쪽의 글자는 그림으로 들어가 선택과 검색이 되지 않습니다']);

    const s2 = setup();
    s2.backend.setPdfAnswer({ name: '보고서.pdf', pages: 5, textAsPaths: [3, 5], needsPlace: false });
    const b = mountPdf(s2);
    key(b.card(), 'Enter');
    await settle();
    expect(s2.said[0]).toContain('3, 5쪽의 글자는 그림으로 들어가 선택과 검색이 되지 않습니다');
    expect(pathsWarning([])).toBeNull();
  });

  test('pdf_card_bad_range_keeps_card_open: 쪽 범위가 틀리면 닫지 않고 칸 아래에 한 줄', async () => {
    const s = setup();
    s.backend.failNextPdf('PAGE_RANGE');
    const { target, card, range } = mountPdf(s);
    type(range(), '9-1');
    key(card(), 'Enter');
    await settle();
    expect(s.closed).not.toHaveBeenCalled();
    expect(s.said).toEqual([]);
    expect(target.querySelector('[data-testid="pdf-range-note"]')!.textContent).toBe('쪽 범위를 확인해 주세요. 예: 1-3, 5');
    // 고쳐 다시 Enter하면 내보내고 한 줄은 사라진다.
    type(range(), '1-2');
    key(card(), 'Enter');
    await settle();
    expect(s.closed).toHaveBeenCalledTimes(1);
    expect(s.said).toEqual(['보고서.pdf로 내보냈습니다']);
  });

  test('pdf_card_needs_place_in_browser_says_save_first: 브라우저에서 둘 곳이 없으면 한 줄, 대화 상자는 부르지 않는다', async () => {
    const s = setup({ inApp: false });
    s.backend.setPdfAnswer({ name: null, pages: 0, textAsPaths: [], needsPlace: true });
    const { target, card } = mountPdf(s);
    key(card(), 'Enter');
    await settle();
    expect(s.closed).not.toHaveBeenCalled();
    expect(target.querySelector('[data-testid="pdf-note"]')!.textContent).toBe('이 문서는 먼저 저장해야 PDF로 내보낼 수 있습니다.');
    expect(s.backend.calls.some((c) => c.name === 'pdf_save_dialog')).toBe(false);
  });

  test('앱에서는 둘 곳이 없으면 곧바로 저장 대화 상자로, 취소하면 카드는 그대로', async () => {
    const s = setup({ inApp: true });
    s.backend.setPdfAnswer({ name: null, pages: 0, textAsPaths: [], needsPlace: true });
    const { target, card, range } = mountPdf(s);
    type(range(), '2');
    key(card(), 'Enter');
    await settle();
    expect(s.backend.calls.filter((c) => c.name === 'pdf_save_dialog')).toEqual([{ name: 'pdf_save_dialog', args: { docId: s.doc.docId, range: '2' } }]);
    expect(s.closed).not.toHaveBeenCalled();
    expect(s.said).toEqual([]);
    // 이번에는 고른 자리에 썼다.
    s.backend.setPdfDialogAnswer({ name: '새 이름.pdf', pages: 1, textAsPaths: [], needsPlace: false });
    key(card(), 'Enter');
    await settle();
    expect(s.said).toEqual(['새 이름.pdf로 내보냈습니다']);
    expect(s.closed).toHaveBeenCalledTimes(1);
    // "다른 곳에…" 단추는 앱에서만 있다.
    expect([...target.querySelectorAll('button')].some((b) => b.textContent?.includes('다른 곳에'))).toBe(true);
  });

  test('composing_enter_does_not_export: 조합 중 Enter는 내보내지 않고, 조합이 끝난 Enter는 내보낸다. Esc는 닫는다', async () => {
    const s = setup();
    const { card, range } = mountPdf(s);
    const e = key(range(), 'Enter', { isComposing: true });
    expect(e.defaultPrevented).toBe(false);
    await settle();
    expect(s.backend.calls.some((c) => c.name === 'pdf_export')).toBe(false);
    // 조합 중 Esc도 가로채지 않는다(입력기가 조합을 취소한다).
    key(range(), 'Escape', { isComposing: true });
    expect(s.closed).not.toHaveBeenCalled();
    key(range(), 'Enter');
    await settle();
    expect(s.backend.calls.filter((c) => c.name === 'pdf_export')).toHaveLength(1);

    const s2 = setup();
    const b = mountPdf(s2);
    key(b.range(), 'Escape');
    expect(s2.closed).toHaveBeenCalledTimes(1);
    expect(card).toBeTypeOf('function');
  });
});

describe('인쇄 카드', () => {
  test('print_card_defaults_to_default_printer: 기본 프린터가 미리 골라지고 Enter로 보낸다', async () => {
    const s = setup();
    const p = mountPrint(s);
    expect(p.printer().value).toBe('Color_Inkjet');
    expect(p.copies().value).toBe('1');
    expect(p.duplex().checked).toBe(false);
    expect(document.activeElement).toBe(p.card());
    expect([...p.printer().options].map((o) => o.textContent)).toEqual(['Office_Laser', 'Color_Inkjet (기본)']);

    p.printer().value = 'Office_Laser';
    p.printer().dispatchEvent(new Event('change', { bubbles: true }));
    type(p.range(), '1-2');
    type(p.copies(), '3');
    p.duplex().click();
    flushSync();
    key(p.card(), 'Enter');
    await settle();
    expect(s.backend.calls.filter((c) => c.name === 'doc_print')).toEqual([
      { name: 'doc_print', args: { docId: s.doc.docId, printer: 'Office_Laser', range: '1-2', copies: 3, duplex: true } },
    ]);
    expect(s.said).toEqual(['Office_Laser로 보냈습니다']);
    expect(s.closed).toHaveBeenCalledTimes(1);
  });

  test('보낸 뒤에는 프린터와 양면을 기억하고 부수는 1로 시작한다. 없어진 프린터면 기본 프린터', async () => {
    const s = setup();
    const p = mountPrint(s);
    p.printer().value = 'Office_Laser';
    p.printer().dispatchEvent(new Event('change', { bubbles: true }));
    type(p.copies(), '3');
    p.duplex().click();
    flushSync();
    key(p.card(), 'Enter');
    await settle();

    const again = mountPrint(setup());
    expect([again.printer().value, again.duplex().checked, again.copies().value]).toEqual(['Office_Laser', true, '1']);

    const gone = mountPrint(setup(), [{ name: 'A', isDefault: false }, { name: 'B', isDefault: true }]);
    expect([gone.printer().value, gone.duplex().checked]).toEqual(['B', true]);

    localStorage.setItem('bitgeul.print.last', '{깨짐');
    const broken = mountPrint(setup());
    expect([broken.printer().value, broken.duplex().checked]).toEqual(['Color_Inkjet', false]);
  });

  test('기본 프린터가 정해지지 않았으면 첫 프린터, 범위는 비우면 생략', async () => {
    const s = setup();
    const p = mountPrint(s, [{ name: 'A', isDefault: false }, { name: 'B', isDefault: false }]);
    expect(p.printer().value).toBe('A');
    key(p.card(), 'Enter');
    await settle();
    expect(s.backend.calls.find((c) => c.name === 'doc_print')!.args).toEqual({ docId: s.doc.docId, printer: 'A', copies: 1, duplex: false });
  });

  test('print_card_copies_clamped: 부수는 1~99로 막는다', async () => {
    const s = setup();
    const p = mountPrint(s);
    type(p.copies(), '150');
    expect(p.copies().value).toBe('99');
    type(p.copies(), 'a7b');
    expect(p.copies().value).toBe('7');
    type(p.copies(), '');
    p.copies().dispatchEvent(new Event('blur'));
    flushSync();
    expect(p.copies().value).toBe('1');
    type(p.copies(), '0');
    key(p.card(), 'Enter');
    await settle();
    expect((s.backend.calls.find((c) => c.name === 'doc_print')!.args as { copies: number }).copies).toBe(1);
    // ↑·↓
    const s2 = setup();
    const q = mountPrint(s2);
    key(q.copies(), 'ArrowUp');
    flushSync();
    expect(q.copies().value).toBe('2');
    key(q.copies(), 'ArrowDown');
    key(q.copies(), 'ArrowDown');
    flushSync();
    expect(q.copies().value).toBe('1');
    expect([clampCopies('abc'), clampCopies('0'), clampCopies('120'), clampCopies('12')]).toEqual([1, 1, 99, 12]);
  });

  test('인쇄 실패는 카드를 닫지 않고 한 줄, 쪽 범위 오류는 칸 아래', async () => {
    const s = setup();
    s.backend.failNextPrint('PRINT_FAILED');
    const p = mountPrint(s);
    key(p.card(), 'Enter');
    await settle();
    expect(s.closed).not.toHaveBeenCalled();
    expect(p.card().querySelector('[data-testid="print-note"]')!.textContent).toBe('인쇄하지 못했습니다. 프린터 상태를 확인해 주세요.');
    s.backend.failNextPrint('PAGE_RANGE');
    key(p.card(), 'Enter');
    await settle();
    expect(s.closed).not.toHaveBeenCalled();
    expect(p.card().querySelector('[data-testid="print-range-note"]')!.textContent).toBe(EXPORT_TEXT.rangeError);
    key(p.card(), 'Enter');
    await settle();
    expect(s.closed).toHaveBeenCalledTimes(1);
  });

  test('양면을 지원하지 않는 프린터만 흐리게 하고 까닭을 말한다. 기억한 고름은 지우지 않는다', async () => {
    const s = setup();
    localStorage.setItem('bitgeul.print.last', JSON.stringify({ printer: 'Yes', duplex: true }));
    s.backend.setDuplex('Yes', { duplex: true, duplexNone: false });
    s.backend.setDuplex('No', { duplex: false, duplexNone: true });
    const p = mountPrint(s, [
      { name: 'Yes', isDefault: false },
      { name: 'No', isDefault: false },
      { name: 'Unknown', isDefault: false },
    ]);
    const choose = (name: string) => {
      p.printer().value = name;
      p.printer().dispatchEvent(new Event('change', { bubbles: true }));
      flushSync();
    };
    await settle();
    const why = () => p.card().querySelector('[data-testid="print-duplex-why"]')?.textContent;
    expect([p.duplex().disabled, p.duplex().checked, why()]).toEqual([false, true, undefined]);
    choose('No');
    await settle();
    expect([p.duplex().disabled, p.duplex().checked, why()]).toEqual([true, false, '이 프린터는 양면을 지원하지 않습니다.']);
    expect(p.duplex().getAttribute('aria-describedby')).toBe('print-duplex-why');
    choose('Unknown');
    await settle();
    expect([p.duplex().disabled, p.duplex().checked, why()]).toEqual([false, true, undefined]);
    choose('No');
    await settle();
    key(p.card(), 'Enter');
    await settle();
    expect(s.backend.calls.find((c) => c.name === 'doc_print')!.args).toEqual({ docId: s.doc.docId, printer: 'No', copies: 1, duplex: false, duplexNone: true });
    expect(JSON.parse(localStorage.getItem('bitgeul.print.last')!)).toEqual({ printer: 'No', duplex: true });
  });

  test('양면 지원은 고른 프린터만 묻고, 늦게 온 답은 그 프린터를 아직 고르고 있을 때만 쓴다', async () => {
    const s = setup();
    const asked: string[] = [];
    const wait: (() => void)[] = [];
    s.backend.printDuplex = async (name) => {
      asked.push(name);
      await new Promise<void>((r) => wait.push(r));
      return { duplex: false, duplexNone: true };
    };
    const p = mountPrint(s, [{ name: 'A', isDefault: true }, { name: 'B', isDefault: false }, { name: 'C', isDefault: false }]);
    const choose = (name: string) => {
      p.printer().value = name;
      p.printer().dispatchEvent(new Event('change', { bubbles: true }));
      flushSync();
    };
    await settle();
    expect(asked).toEqual(['A']);
    choose('B');
    wait[0]();
    await settle();
    expect([asked, p.duplex().disabled]).toEqual([['A', 'B'], false]);
    // 떠난 뒤에 온 A의 답은 쓰지 않았으니 다시 고르면 다시 묻는다.
    choose('A');
    expect(asked).toEqual(['A', 'B', 'A']);
    wait[2]();
    await settle();
    expect(p.duplex().disabled).toBe(true);
    // 답이 끝내 오지 않는 프린터에 찍으면 한도 뒤에 Duplex=None 없이 보낸다.
    vi.useFakeTimers();
    choose('C');
    key(p.card(), 'Enter');
    await vi.advanceTimersByTimeAsync(1600);
    vi.useRealTimers();
    await settle();
    expect(s.backend.calls.find((c) => c.name === 'doc_print')!.args).toEqual({ docId: s.doc.docId, printer: 'C', copies: 1, duplex: false });
  });

  test('보내는 사이에 프린터와 양면을 바꿔도 알림과 기억은 보낸 값이다', async () => {
    const s = setup();
    let answer = () => {};
    const gate = new Promise<void>((r) => (answer = r));
    const { docPrint } = s.backend;
    s.backend.docPrint = async (...a) => (await gate, docPrint.apply(s.backend, a));
    s.backend.setDuplex('A', { duplex: true, duplexNone: false });
    const p = mountPrint(s, [{ name: 'A', isDefault: true }, { name: 'B', isDefault: false }]);
    await settle();
    p.duplex().click();
    key(p.card(), 'Enter');
    await settle();
    p.printer().value = 'B';
    p.printer().dispatchEvent(new Event('change', { bubbles: true }));
    p.duplex().click();
    flushSync();
    answer();
    await settle();
    expect(s.said).toEqual([printedText('A')]);
    expect(JSON.parse(localStorage.getItem('bitgeul.print.last')!)).toEqual({ printer: 'A', duplex: true });
  });

  test('양면을 끈 채 답보다 먼저 Enter를 치면 답을 잠깐 기다려 Duplex=None을 말한다', async () => {
    vi.useFakeTimers();
    try {
      for (const answers of [true, false]) {
        const s = setup();
        let answer = () => {};
        s.backend.printDuplex = () => new Promise((r) => (answer = () => r({ duplex: true, duplexNone: true })));
        const p = mountPrint(s, [{ name: 'A', isDefault: true }]);
        key(p.card(), 'Enter');
        key(p.card(), 'Enter');
        await vi.advanceTimersByTimeAsync(1400);
        const sent = () => s.backend.calls.filter((c) => c.name === 'doc_print').map((c) => c.args);
        expect(sent()).toEqual([]);
        if (answers) answer();
        await vi.advanceTimersByTimeAsync(answers ? 0 : 200);
        expect(sent()).toEqual([{ docId: s.doc.docId, printer: 'A', copies: 1, duplex: false, ...(answers ? { duplexNone: true } : {}) }]);
      }
    } finally {
      vi.useRealTimers();
    }
  });

  test('카드 제목 곁에 문서 이름이 보인다', () => {
    const s = setup();
    const p = mountPrint(s);
    expect(p.target.querySelector('[data-testid="print-doc"]')?.textContent).toBe('보고서.hwp');
  });

  test('lp가 답하지 않았다는 알림은 문서의 못 한 일(missed) 길로 간다', async () => {
    const s = setup();
    const missed: string[] = [];
    s.deps.missed = (m) => void missed.push(m);
    s.backend.failNextPrint('PRINT_UNSURE');
    const p = mountPrint(s);
    key(p.card(), 'Enter');
    await settle();
    expect([s.said, missed.length]).toEqual([[], 1]);
  });

  test('lp가 답하지 않으면 카드를 닫고 보냈는지 모른다고 말한다(다시 눌러 두 번 찍지 않게)', async () => {
    const s = setup();
    s.backend.failNextPrint('PRINT_UNSURE');
    const p = mountPrint(s);
    key(p.card(), 'Enter');
    await settle();
    expect(s.closed).toHaveBeenCalledTimes(1);
    expect(s.said).toEqual(['프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.']);
  });

  test('조합 중 Enter는 인쇄하지 않는다', async () => {
    const s = setup();
    const p = mountPrint(s);
    key(p.range(), 'Enter', { isComposing: true });
    await settle();
    expect(s.backend.calls.some((c) => c.name === 'doc_print')).toBe(false);
  });
});

describe('열기(runFeature)', () => {
  function mountLayer(s: ReturnType<typeof setup>, inApp = false) {
    const target = document.createElement('div');
    document.body.append(target);
    const paper = document.createElement('button');
    document.body.append(paper);
    const log: string[] = [];
    const comp = mount(FeatureLayer, { target, props: { onfocusreturn: () => { log.push('return'); paper.focus(); } } });
    flushSync();
    cleanup.push(() => void unmount(comp));
    const said: string[] = [];
    const ctx: FeatureCtx = {
      tab: { docId: s.doc.docId, name: '보고서.hwp', status: { state: 'ready' } as FeatureCtx['tab'] extends infer T ? (T extends { status: infer S } ? S : never) : never },
      backend: s.backend,
      view: undefined,
      layer: comp as unknown as FeatureLayerApi,
      inApp,
      isMac: false,
      say: (m) => void said.push(m),
      missed: (_, m) => void said.push(m),
      unmoved: () => true,
      focusDoc: () => {},
    };
    return { target, ctx, said, log, paper };
  }

  test('print_card_no_printer_falls_back_to_pdf: 프린터가 없으면 알림 뒤 PDF 카드', async () => {
    const s = setup();
    s.backend.setPrinters(null);
    const l = mountLayer(s);
    expect(await runFeature({ kind: 'print', arg: '' }, l.ctx)).toBe(true);
    await settle();
    expect(l.said).toEqual(['프린터가 없습니다. PDF로 저장해 보세요.']);
    expect(l.target.querySelector('[data-testid="print-card"]')).toBeNull();
    expect(l.target.querySelector('[data-testid="pdf-card"]')).not.toBeNull();
  });

  test('/인쇄는 프린터를 읽어 인쇄 카드를 열고, Esc로 닫으면 초점은 종이로', async () => {
    const s = setup();
    const l = mountLayer(s);
    expect(await runFeature({ kind: 'print', arg: '' }, l.ctx)).toBe(true);
    await settle();
    const card = l.target.querySelector<HTMLElement>('[data-testid="print-card"]')!;
    expect(card).not.toBeNull();
    expect(l.target.querySelector('[data-testid="pdf-card"]')).toBeNull();
    key(card, 'Escape');
    await settle();
    expect(l.target.querySelector('[data-testid="print-card"]')).toBeNull();
    expect(l.log).toEqual(['return']);
    expect(document.activeElement).toBe(l.paper);
  });

  test.each([['프린터 있음', false], ['프린터 없음', true]] as const)('목록을 기다리는 사이에 다른 일을 했으면 카드를 열지 않는다(%s)', async (_, none) => {
    const s = setup();
    if (none) s.backend.setPrinters(null);
    const l = mountLayer(s);
    const missed: [string, string][] = [];
    expect(await runFeature({ kind: 'print', arg: '' }, { ...l.ctx, unmoved: () => false, missed: (d, m) => void missed.push([d, m]) })).toBe(false);
    await settle();
    // 카드는 열지 않고 한 줄만. 프린터가 없다는 말은 검사보다 앞이다.
    if (none) expect([l.said, missed]).toEqual([['프린터가 없습니다. PDF로 저장해 보세요.'], []]);
    else expect([l.said, missed]).toEqual([[], [[s.doc.docId, '그사이 다른 것을 눌러 인쇄 카드를 열지 않았습니다. 다시 인쇄를 눌러 주세요.']]]);
    expect(l.target.querySelector('[data-testid="print-card"], [data-testid="pdf-card"]')).toBeNull();
  });

  test.each([['성공', 'print', null], ['보냈는지 모름', 'print', 'PRINT_UNSURE'], ['PDF', 'pdf', null]] as const)(
    '일하는 사이 다른 칸으로 간 초점은 카드가 닫혀도 빼앗지 않는다(%s)',
    async (_, kind, reject) => {
      const s = setup();
      if (reject) s.backend.failNextPrint(reject);
      let answer = () => {};
      const gate = new Promise<void>((r) => (answer = r));
      const { pdfExport, docPrint } = s.backend;
      s.backend.pdfExport = async (...a) => (await gate, pdfExport.apply(s.backend, a));
      s.backend.docPrint = async (...a) => (await gate, docPrint.apply(s.backend, a));
      const l = mountLayer(s);
      const other = document.createElement('input');
      document.body.append(other);
      await runFeature({ kind, arg: '' }, l.ctx);
      await settle();
      key(l.target.querySelector<HTMLElement>(`[data-testid="${kind}-card"]`)!, 'Enter');
      await settle();
      other.focus();
      answer();
      await settle();
      expect(l.target.querySelector(`[data-testid="${kind}-card"]`)).toBeNull();
      expect([l.log, document.activeElement === other]).toEqual([[], true]);
    },
  );

  test('/pdf는 PDF 카드를 열고 Enter로 내보내면 닫히며 초점이 종이로 돌아온다', async () => {
    const s = setup();
    const l = mountLayer(s);
    expect(await runFeature({ kind: 'pdf', arg: '' }, l.ctx)).toBe(true);
    await settle();
    const card = l.target.querySelector<HTMLElement>('[data-testid="pdf-card"]')!;
    key(card, 'Enter');
    await settle();
    expect(l.target.querySelector('[data-testid="pdf-card"]')).toBeNull();
    expect(l.said).toEqual(['보고서.pdf로 내보냈습니다']);
    expect(l.log).toEqual(['return']);
  });

  describe('일하는 중에 카드가 사라지면 실패를 알림으로 알린다', () => {
    /** 카드를 열고 Enter까지 친다. 답은 `answer`를 부를 때 온다. */
    async function working(kind: 'pdf' | 'print', arrange: (b: FakeBackend) => void = () => {}) {
      const s = setup();
      arrange(s.backend);
      let answer = () => {};
      const gate = new Promise<void>((r) => (answer = r));
      const { pdfExport, docPrint } = s.backend;
      s.backend.pdfExport = async (...a) => (await gate, pdfExport.apply(s.backend, a));
      s.backend.docPrint = async (...a) => (await gate, docPrint.apply(s.backend, a));
      const l = mountLayer(s);
      await runFeature({ kind, arg: '' }, l.ctx);
      await settle();
      const card = () => l.target.querySelector<HTMLElement>(`[data-testid="${kind}-card"]`);
      key(card()!, 'Enter');
      await settle();
      const makeRoom = async () => {
        l.ctx.layer!.makeRoom('memo');
        await settle();
        expect(card()).toBeNull();
      };
      return { ...l, card, makeRoom, answer: async () => (answer(), await settle()) };
    }
    const NEEDS_PLACE = { name: null, pages: 0, textAsPaths: [], needsPlace: true };

    test.each([
      ['print', '인쇄 실패', (b: FakeBackend) => b.failNextPrint('PRINT_FAILED'), EXPORT_TEXT.printFailed],
      ['print', '쪽 범위', (b: FakeBackend) => b.failNextPrint('PAGE_RANGE'), `인쇄: ${EXPORT_TEXT.rangeError}`],
      ['pdf', '쪽 범위', (b: FakeBackend) => b.failNextPdf('PAGE_RANGE'), `PDF로 내보내기: ${EXPORT_TEXT.rangeError}`],
      ['pdf', '둘 곳 없음', (b: FakeBackend) => b.setPdfAnswer(NEEDS_PLACE), EXPORT_TEXT.saveFirst],
      ['pdf', '성공', () => {}, '보고서.pdf로 내보냈습니다'],
    ] as const)('%s(%s): 다른 카드가 자리를 쓴 뒤에 온 답은 한 번 알린다', async (kind, _, arrange, want) => {
      const c = await working(kind, arrange);
      await c.makeRoom();
      expect(c.said).toEqual([]);
      await c.answer();
      expect(c.said).toEqual([want]);
    });

    test('Esc로 닫은 뒤에 온 실패도 알린다', async () => {
      const c = await working('print', (b) => b.failNextPrint('PRINT_FAILED'));
      key(c.card()!, 'Escape');
      await settle();
      await c.answer();
      expect(c.said).toEqual([EXPORT_TEXT.printFailed]);
    });

    test('실패가 막 적힌 카드를 다른 카드가 치우면 그 글을 알림으로 넘긴다. 읽고 닫았거나 오래 떠 있었으면 넘기지 않는다', async () => {
      const failed = async () => {
        const c = await working('print', (b) => b.failNextPrint('PRINT_FAILED'));
        await c.answer();
        expect([c.said, c.card()!.textContent!.includes(EXPORT_TEXT.printFailed)]).toEqual([[], true]);
        return c;
      };
      const soon = await failed();
      await soon.makeRoom();
      expect(soon.said).toEqual([EXPORT_TEXT.printFailed]);

      const read = await failed();
      key(read.card()!, 'Escape');
      await settle();
      expect(read.said).toEqual([]);

      const old = await failed();
      const later = performance.now() + 60_000;
      const clock = vi.spyOn(performance, 'now').mockImplementation(() => later);
      await old.makeRoom();
      clock.mockRestore();
      expect(old.said).toEqual([]);
    });
  });

  test('문서가 없거나 아직 열리는 중이면 카드를 열지 않고 알림만', async () => {
    const s = setup();
    const l = mountLayer(s);
    expect(await runFeature({ kind: 'pdf', arg: '' }, { ...l.ctx, tab: null })).toBe(false);
    expect(await runFeature({ kind: 'print', arg: '' }, { ...l.ctx, tab: null })).toBe(false);
    expect(l.said).toEqual([EXPORT_TEXT.noDoc, EXPORT_TEXT.noDoc]);
    expect(l.target.querySelector('[data-testid="pdf-card"]')).toBeNull();
  });
});

describe('글', () => {
  test('이름·알림 글', () => {
    expect(pdfNameOf('보고서.hwp')).toBe('보고서.pdf');
    expect(pdfNameOf('새 문서 1.hwpx')).toBe('새 문서 1.pdf');
    expect(pdfNameOf('a.b.hwp')).toBe('a.b.pdf');
    expect(pdfNameOf('이름')).toBe('이름.pdf');
    expect(exportedText('보고서.pdf')).toBe('보고서.pdf로 내보냈습니다');
    expect(printedText('Office_Laser')).toBe('Office_Laser로 보냈습니다');
    expect(printedText('사무실')).toBe('사무실로 보냈습니다');
    expect(printedText('복사기')).toBe('복사기로 보냈습니다');
    expect(printedText('프린트룸')).toBe('프린트룸으로 보냈습니다');
    expect(printedText('서울')).toBe('서울로 보냈습니다');
  });
});

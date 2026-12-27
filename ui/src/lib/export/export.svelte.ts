// PDF 카드·인쇄 카드의 상태와 일(첫 바퀴 B4). 카드 컴포넌트는 이 둘을 그리기만 한다.
// 흐름은 "Enter 한 번": 카드가 열리면 모든 칸이 미리 차 있고, Enter → 핵심부 명령 → 닫고 알림.
// 쪽 범위가 틀리면 카드를 닫지 않고 칸 아래에 한 줄. 일하는 동안 카드가 사라졌으면 실패도 알림으로 알린다.
// 경로는 어디에도 없다(이름과 쪽 번호만).
import { BackendError } from '../backend';
import { readStored, writeStored } from '../storage';
import { COPIES_MAX, COPIES_MIN, EXPORT_TEXT, clampCopies, exportedText, pathsWarning, pdfNameOf, printedText } from './exportText';
import type { ExportDeps, PdfExported, Printer, PrinterDuplex } from './types';

/** 실패를 알림으로 알릴 때 두는 시간(ms). 카드에 이만큼 떠 있었으면 읽은 글이다. */
const FAILED_MS = 6000;

/** 쪽 범위 칸의 값: 앞뒤 공백을 지우고 비면 undefined(모든 쪽). */
function rangeOf(text: string): string | undefined {
  const t = text.trim();
  return t === '' ? undefined : t;
}

/** 두 카드가 함께 쓰는 것: 쪽 범위 칸과, 실패를 적는 줄. */
class ExportCard {
  range = $state('');
  /** 칸 아래 한 줄(쪽 범위 오류). */
  rangeNote = $state('');
  /** 카드 아래 한 줄(그 밖의 오류·"먼저 저장해야…"). */
  note = $state('');
  busy = $state(false);
  /** 카드가 사라졌다: 적을 곳이 없으니 알림으로 알린다. */
  private gone = false;
  private wroteAt = 0;

  constructor(
    protected readonly d: ExportDeps,
    private readonly title: string,
    private readonly onclose: () => void,
  ) {}

  /** 카드가 사라진다. 다른 카드가 이 자리를 쓰느라 치운 것이면(`closed`가 아니면) 막 적힌 실패를 알림으로 넘긴다. */
  leave(closed: boolean): void {
    this.gone = true;
    if (!closed && performance.now() - this.wroteAt < FAILED_MS) this.write(this.note, this.rangeNote);
  }

  /** 다 했다. 카드가 이미 사라졌으면 그 자리에 새로 열린 것을 닫지 않는다. */
  protected close(): void {
    if (!this.gone) this.onclose();
  }

  protected write(note: string, rangeNote = ''): void {
    if (this.gone) {
      if (note || rangeNote) this.d.missed(note || `${this.title}: ${rangeNote}`, FAILED_MS);
      return;
    }
    this.note = note;
    this.rangeNote = rangeNote;
    this.wroteAt = performance.now();
  }

  /** 핵심부 오류를 적는다. 알 수 없는 오류는 `fallback`. */
  protected fail(e: unknown, fallback: string): void {
    if (e instanceof BackendError && e.code === 'PAGE_RANGE') this.write('', EXPORT_TEXT.rangeError);
    else this.write(e instanceof BackendError && e.message ? e.message : fallback);
  }
}

export class PdfCard extends ExportCard {
  readonly fileName: string;

  constructor(d: ExportDeps, onclose: () => void) {
    super(d, EXPORT_TEXT.pdfTitle, onclose);
    this.fileName = pdfNameOf(d.name);
  }

  get canElsewhere(): boolean {
    return this.d.inApp;
  }

  /** Enter: 원본 옆에 내보낸다. 둘 곳이 없으면 앱은 저장 대화 상자로, 브라우저는 "먼저 저장" 한 줄. */
  async submit(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.rangeNote = '';
    this.note = '';
    try {
      const r = await this.d.backend.pdfExport(this.d.docId, rangeOf(this.range));
      if (r.needsPlace) {
        if (this.d.inApp) await this.pick();
        else this.write(EXPORT_TEXT.saveFirst);
        return;
      }
      this.done(r);
    } catch (e) {
      this.fail(e, EXPORT_TEXT.exportFailed);
    } finally {
      this.busy = false;
    }
  }

  /** "다른 곳에…"(앱만): 저장 대화 상자로 고른 자리에 쓴다. 취소하면 아무 일도 없고 카드는 그대로. */
  async elsewhere(): Promise<void> {
    if (this.busy || !this.d.inApp) return;
    this.busy = true;
    this.rangeNote = '';
    this.note = '';
    try {
      await this.pick();
    } catch (e) {
      this.fail(e, EXPORT_TEXT.exportFailed);
    } finally {
      this.busy = false;
    }
  }

  private async pick(): Promise<void> {
    const r = await this.d.backend.pdfSaveDialog(this.d.docId, rangeOf(this.range));
    if (r) this.done(r);
  }

  private done(r: PdfExported): void {
    const warn = pathsWarning(r.textAsPaths);
    const head = exportedText(r.name ?? this.fileName);
    this.close();
    this.d.say(warn ? `${head}. ${warn}` : head, warn ? 7000 : 3000);
  }
}

/** 지난번에 찍을 때 고른 것(프린터·양면). 부수와 쪽 범위는 기억하지 않는다. */
const PRINT_KEY = 'bitgeul.print.last';

function lastPrint(): { printer?: string; duplex?: boolean } {
  try {
    const v: unknown = JSON.parse(readStored(PRINT_KEY) ?? '{}');
    return v && typeof v === 'object' ? v : {};
  } catch {
    return {};
  }
}

/** 인쇄를 누른 뒤 양면 지원 답을 기다리는 한도. */
const DUPLEX_WAIT_MS = 1500;

/** `p`를 `ms`까지만 기다린다. 넘으면 모름. */
function within<T>(p: Promise<T>, ms: number): Promise<T | undefined> {
  return new Promise((done) => {
    const timer = setTimeout(() => done(undefined), ms);
    void p.then((v) => {
      clearTimeout(timer);
      done(v);
    });
  });
}

export class PrintCard extends ExportCard {
  printer = $state('');
  /** 부수 칸의 글(숫자만). 보낼 때는 1~99로 맞춘다. */
  copiesText = $state('1');
  duplex = $state(false);
  /** 물어본 프린터의 양면 지원. 답이 왔을 때 아직 그 프린터를 고르고 있던 것만 담는다. */
  private answers = $state<Record<string, PrinterDuplex>>({});
  /** 아직 답을 기다리는 물음. */
  private readonly asking = new Map<string, Promise<PrinterDuplex | undefined>>();

  constructor(
    d: ExportDeps,
    readonly printers: readonly Printer[],
    onclose: () => void,
  ) {
    super(d, EXPORT_TEXT.printTitle, onclose);
    // 지난번 프린터를 미리 고른다. 없어졌으면 기본 프린터, 기본이 없으면 첫 프린터.
    const last = lastPrint();
    this.printer = (printers.find((p) => p.name === last.printer) ?? printers.find((p) => p.isDefault) ?? printers[0])?.name ?? '';
    this.duplex = last.duplex === true;
  }

  /** 고른 프린터 하나의 양면 지원을 묻는다(목록을 읽을 때는 묻지 않는다). 묻지 못하면 모름 그대로. */
  ask(): void {
    const printer = this.printer;
    if (printer === '' || Object.hasOwn(this.answers, printer) || this.asking.has(printer)) return;
    this.asking.set(
      printer,
      this.d.backend.printDuplex(printer).then(
        (a) => {
          this.asking.delete(printer);
          // 떠난 프린터의 답은 담지 않는다(다시 고르면 다시 묻는다).
          if (this.printer === printer) this.answers = { ...this.answers, [printer]: a };
          return a;
        },
        () => {
          this.asking.delete(printer);
          return undefined;
        },
      ),
    );
  }

  /** 고른 프린터가 양면을 지원하지 않는다고 답했다. 모르면 거짓. */
  get noDuplex(): boolean {
    return this.answers[this.printer]?.duplex === false;
  }

  get copies(): number {
    return clampCopies(this.copiesText);
  }

  /** 부수 칸 입력: 숫자만, 99를 넘으면 99로 막는다. 비워 둘 수는 있다(보낼 때 1). */
  setCopies(text: string): void {
    const digits = text.replace(/[^0-9]/g, '').slice(0, 6);
    this.copiesText = digits === '' ? '' : String(Math.min(COPIES_MAX, Number(digits)));
  }

  /** ↑·↓ 단추: 한 부씩, 1~99 안에서. */
  stepCopies(by: 1 | -1): void {
    this.copiesText = String(Math.min(COPIES_MAX, Math.max(COPIES_MIN, this.copies + by)));
  }

  /** 칸을 떠날 때: 빈 칸·0은 1로 맞춰 보이게 한다. */
  normalizeCopies(): void {
    this.copiesText = String(this.copies);
  }

  async submit(): Promise<void> {
    if (this.busy || this.printer === '') return;
    this.busy = true;
    this.rangeNote = '';
    this.note = '';
    // 기다리는 사이에 칸을 바꿔도 누른 때의 값으로 보내고, 알리고, 기억한다.
    const printer = this.printer;
    const wanted = this.duplex;
    try {
      const copies = this.copies;
      this.copiesText = String(copies);
      const range = rangeOf(this.range);
      let known: PrinterDuplex | undefined = this.answers[printer];
      // 양면을 끈 채 답보다 먼저 눌렀다: 잠깐만 기다린다(Duplex=None을 말할지 정해야 한다).
      const asked = this.asking.get(printer);
      if (!wanted && !known && asked) known = await within(asked, DUPLEX_WAIT_MS);
      const duplex = wanted && known?.duplex !== false;
      const duplexNone = !duplex && known?.duplexNone === true;
      await this.d.backend.docPrint(this.d.docId, printer, { range, copies, duplex, duplexNone });
      writeStored(PRINT_KEY, JSON.stringify({ printer, duplex: wanted }));
      this.close();
      this.d.say(printedText(printer));
    } catch (e) {
      // 보냈는지 모른다: 카드를 남기면 Enter로 두 번 찍을 수 있어 닫고 알린다.
      if (e instanceof BackendError && e.code === 'PRINT_UNSURE') {
        this.close();
        // 못 한 일의 길: 다른 문서를 보고 있으면 이름이 붙고, 다음 알림 뒤에도 남는다.
        this.d.missed(e.message, FAILED_MS);
        return;
      }
      this.fail(e, EXPORT_TEXT.printFailed);
    } finally {
      this.busy = false;
    }
  }
}

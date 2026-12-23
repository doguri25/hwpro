// PDF 카드·인쇄 카드의 상태와 일(첫 바퀴 B4). 카드 컴포넌트는 이 둘을 그리기만 한다.
// 흐름은 "Enter 한 번": 카드가 열리면 모든 칸이 미리 차 있고, Enter → 핵심부 명령 → 닫고 알림.
// 쪽 범위가 틀리면 카드를 닫지 않고 칸 아래에 한 줄. 경로는 어디에도 없다(이름과 쪽 번호만).
import { BackendError } from '../backend';
import { readStored, writeStored } from '../storage';
import { COPIES_MAX, COPIES_MIN, EXPORT_TEXT, clampCopies, exportedText, pathsWarning, pdfNameOf, printedText } from './exportText';
import type { ExportDeps, PdfExported, Printer } from './types';

/** 핵심부 오류 → 카드에 보일 한 줄. 알 수 없는 오류는 `fallback`. */
function lineOf(e: unknown, fallback: string): string {
  return e instanceof BackendError && e.message ? e.message : fallback;
}

/** 쪽 범위 칸의 값: 앞뒤 공백을 지우고 비면 undefined(모든 쪽). */
function rangeOf(text: string): string | undefined {
  const t = text.trim();
  return t === '' ? undefined : t;
}

export class PdfCard {
  range = $state('');
  /** 칸 아래 한 줄(쪽 범위 오류). */
  rangeNote = $state('');
  /** 카드 아래 한 줄(그 밖의 오류·"먼저 저장해야…"). */
  note = $state('');
  busy = $state(false);

  readonly fileName: string;

  constructor(
    private readonly d: ExportDeps,
    private readonly onclose: () => void,
  ) {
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
        else this.note = EXPORT_TEXT.saveFirst;
        return;
      }
      this.done(r);
    } catch (e) {
      this.fail(e);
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
      this.fail(e);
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
    this.onclose();
    this.d.say(warn ? `${head}. ${warn}` : head, warn ? 7000 : 3000);
  }

  private fail(e: unknown): void {
    if (e instanceof BackendError && e.code === 'PAGE_RANGE') this.rangeNote = EXPORT_TEXT.rangeError;
    else this.note = lineOf(e, EXPORT_TEXT.exportFailed);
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

export class PrintCard {
  printer = $state('');
  range = $state('');
  /** 부수 칸의 글(숫자만). 보낼 때는 1~99로 맞춘다. */
  copiesText = $state('1');
  duplex = $state(false);
  rangeNote = $state('');
  note = $state('');
  busy = $state(false);

  constructor(
    private readonly d: ExportDeps,
    readonly printers: readonly Printer[],
    private readonly onclose: () => void,
  ) {
    // 지난번 프린터를 미리 고른다. 없어졌으면 기본 프린터, 기본이 없으면 첫 프린터.
    const last = lastPrint();
    this.printer = (printers.find((p) => p.name === last.printer) ?? printers.find((p) => p.isDefault) ?? printers[0])?.name ?? '';
    this.duplex = last.duplex === true;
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
    try {
      const copies = this.copies;
      this.copiesText = String(copies);
      await this.d.backend.docPrint(this.d.docId, this.printer, { range: rangeOf(this.range), copies, duplex: this.duplex });
      const printer = this.printer;
      writeStored(PRINT_KEY, JSON.stringify({ printer, duplex: this.duplex }));
      this.onclose();
      this.d.say(printedText(printer));
    } catch (e) {
      if (e instanceof BackendError && e.code === 'PAGE_RANGE') this.rangeNote = EXPORT_TEXT.rangeError;
      else this.note = lineOf(e, EXPORT_TEXT.printFailed);
    } finally {
      this.busy = false;
    }
  }
}

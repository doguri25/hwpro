// 다른 형식으로 저장 카드의 상태와 일. 카드 컴포넌트는 이것을 그리기만 한다.
// 열리면 곧바로 바꿔 보고(파일은 쓰지 않는다) 달라지는 것을 적는다. 사람이 그것을 보고 누르면 저장할 곳을 묻는다.
// 살펴본 뒤 문서를 고쳤으면 핵심부가 쓰지 않는다: 다시 살펴보고, 한 번 더 누르게 한다(달라지는 것이 바뀌었을 수 있다).
import { BackendError } from '../backend';
import { COPY_TEXT } from '../chrome/copyText';
import type { ConvertReport, DocFormat, SavedCopy } from '../protocol';
import { CONVERT_TEXT, type ConvertTarget } from './convertText';

export interface ConvertDeps {
  docId: string;
  /** 지금 형식과 바꿀 수 있는 형식들. */
  from: DocFormat;
  targets: readonly ConvertTarget[];
  /** 처음 고른 형식. */
  to: ConvertTarget;
  /** Tauri 앱 안인가. 저장 대화 상자는 앱에만 있다. */
  inApp: boolean;
  /** 바꿔 보고 달라지는 것을 준다(치던 글과 보내지 못한 고침을 먼저 넣는다). */
  look: (to: ConvertTarget) => Promise<ConvertReport>;
  /** 저장할 곳을 묻고 쓴다. 취소하면 null. */
  pick: (ticket: number) => Promise<SavedCopy | null>;
  /** 저장했다. */
  saved: (made: SavedCopy) => void;
  /** 카드가 사라진 뒤에 온 실패를 알린다. */
  missed: (msg: string, ms?: number) => void;
}

export class ConvertCard {
  report = $state.raw<ConvertReport | null>(null);
  /** 카드 아래 한 줄(다시 살펴봤다는 말, 오류). */
  note = $state('');
  busy = $state<'look' | 'save' | null>(null);
  /** 고른 형식. */
  to = $state<ConvertTarget>('hwpx');
  private gone = false;

  constructor(
    private readonly d: ConvertDeps,
    private readonly onclose: () => void,
  ) {
    this.to = d.to;
  }

  /** 카드가 사라진다. 도는 살펴보기의 답은 버린다. */
  leave(): void {
    this.gone = true;
  }

  get canSave(): boolean {
    return this.d.inApp && this.report !== null && this.busy === null;
  }

  /** 다른 형식을 고른다. 살펴보는 중이면 그 답은 버리고 새로 살펴본다. */
  async choose(to: ConvertTarget): Promise<void> {
    if (to === this.to || this.busy === 'save') return;
    this.to = to;
    if (this.busy === null) await this.look();
  }

  async look(note = ''): Promise<void> {
    if (this.busy) return;
    this.busy = 'look';
    const to = this.to;
    this.report = null;
    this.note = '';
    try {
      const report = await this.d.look(to);
      if (this.gone) return;
      if (to === this.to) {
        this.report = report;
        this.note = note;
      }
    } catch (e) {
      if (to === this.to) this.fail(e);
    } finally {
      this.busy = null;
    }
    // 살펴보는 사이 다른 형식을 골랐다.
    if (to !== this.to && !this.gone) await this.look();
  }

  /** Enter나 단추: 살펴본 것이 있으면 저장하고, 살펴보지 못했으면 다시 살펴본다. */
  async submit(): Promise<void> {
    if (this.busy) return;
    if (!this.report) return this.look();
    if (!this.canSave) return;
    this.busy = 'save';
    this.note = '';
    let stale = false;
    try {
      const made = await this.d.pick(this.report.ticket);
      if (!made) return;
      if (!this.gone) this.onclose();
      this.d.saved(made);
    } catch (e) {
      stale = e instanceof BackendError && e.code === 'CONVERT_STALE' && !this.gone;
      if (!stale) this.fail(e);
    } finally {
      this.busy = null;
    }
    if (stale) await this.look(CONVERT_TEXT.again);
  }

  private fail(e: unknown): void {
    const said = e instanceof BackendError && e.message ? (e.code === 'NAME_TAKEN' ? COPY_TEXT.nameTaken : e.message) : CONVERT_TEXT.failed;
    if (this.gone) this.d.missed(said, 6000);
    else this.note = said;
  }
}

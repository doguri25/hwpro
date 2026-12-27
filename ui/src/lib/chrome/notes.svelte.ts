// 알림 자리 하나. 가운데 아래에 한 번에 하나만 뜨고(글뿐이거나 단추가 하나 달렸다), 누가 그 자리를 쓰는지는 여기서만 정한다.
// 화면(App.svelte)은 `text`와 `action`을 그리고, 탭이 바뀌면 `look()`을, 창이 앞뒤로 오가면 `front()`를 부른다.
//
// - 답(`say`·`answer`): 사용자가 방금 한 일의 답. 늘 곧바로 뜨고 앞의 것을 밀어낸다. 그 일로 딸려 일어난 일의 알림(`tail`: 문서를 고쳐
//   AI 부탁을 거뒀다)은 그 일의 답에 밀려나므로, 다 읽을 새가 없었으면 새 글 뒤에 이어 보인다.
// - 안내(`hint`): 묻지 않은 것(바깥 변경·메모 수·채울 곳·쪽 수·ODT). 그 문서를 보고 있고 자리가 비었을 때만 뜬다. 아니면 문서마다
//   종류마다 하나만 기다린다. 다 읽을 새 없이 밀려난 것은 다시 기다린다. 바깥 변경은 다른 글 안내보다 먼저다: 늦게 알면 그
//   사이 고쳐 불러올 수 없게 된다.
// - 시간은 창이 앞에 있을 때만 센다. 뒤로 가면 멈추고, 앞으로 오면 처음부터 다시 센다.
// - 말한 것(`told`)은 제 끝까지 보인 것만 적는다: 단추·Esc·제 시간, 또는 글을 `SEEN_MS` 넘게 보였다. 마지막으로 말한 것과
//   열쇠가 같은 안내는 다시 띄우지 않는다.
// - 문서의 것은 그 문서를 볼 때만 보이고, 닫거나 다시 열면 거둔다. `stays`(끝난 일: 되돌리기·사본 열기)는 탭을 옮겨도 남는다.
export type NoteKind = 'outside' | 'memo' | 'slot' | 'pages' | 'odt' | 'undo' | 'copy';

export interface Note {
  /** 어느 문서의 것인가. 없으면 앱의 것이다. */
  docId?: string;
  kind?: NoteKind;
  text: string;
  button?: { text: string; run: () => void };
  /** 스스로 사라지기까지(ms). 단추 달린 것은 그리는 쪽(ActionNote)이 잰다. */
  ms?: number;
  /** 끝난 일의 알림: 탭을 옮기거나 문서를 다시 열어도 남는다. 밀려나면 돌아오지 않는다. */
  stays?: boolean;
  /** 읽기 전에 다른 답에 밀려나면 그 글 뒤에 이어 보일 글. */
  tail?: string;
  /** 같은 말인지 가르는 열쇠. 없으면 글. */
  key?: string;
  /**
   * 기다리는 사이 사실이 달라질 수 있는 안내: 차례가 오면 먼저 이것으로 다시 묻는다. 알아냈으면 묻는 쪽이 `hint`나 `forget`을
   * 부른다. 부르지 않고 끝났으면 보지 못한 것이라, 하려던 말을 그대로 한다.
   */
  again?: () => Promise<unknown>;
}

export type Hint = Note & { docId: string; kind: NoteKind };
/** `at`: 시간을 세기 시작한 때(창이 뒤에 있으면 null). `seen`: 그 앞에 창 앞에서 보인 시간. */
type Shown = Note & { id: number; at: number | null; seen: number };

export interface NotesHost {
  /** 지금 보는 문서. */
  active(): string | null;
  /** 그 문서가 아직 열려 있는가. */
  open(docId: string): boolean;
  /** 같은 자리에 다른 글('확인하는 중…', '불러오는 중…')이 뜨는가. 그동안 안내는 기다린다. */
  busy(): boolean;
}

/** 글 안내를 이만큼 보였으면 밀려나도 말한 것이다. */
export const SEEN_MS = 2000;
/** 두 알림을 이어 보이는 시간(ms). */
const JOINED_MS = 8000;
/** 다시 열어도 '말한 것'이 남는 안내: 열 때 한 번 하는 말이라, 달라진 것이 없으면 되풀이하지 않는다. */
const ON_OPEN: readonly NoteKind[] = ['memo', 'slot', 'odt'];

const keyOf = (n: Note) => n.key ?? n.text;
/** 밀려나면 다시 기다리고, 끝나면 말한 것으로 적는가. */
const isHint = (n: Note | null): n is Hint => !!n && n.docId !== undefined && n.kind !== undefined && !n.stays;

export class Notes {
  private now = $state.raw<Shown | null>(null);
  /** 글뿐인 알림의 글. 없으면 빈 글. */
  readonly text = $derived(this.now && !this.now.button ? this.now.text : '');
  /** 단추 달린 알림. `id`가 바뀌면 새로 그리고, `since`가 바뀌면 시간만 다시 센다(null이면 세지 않는다). */
  readonly action = $derived(this.now?.button ? { id: this.now.id, docId: this.now.docId, text: this.now.text, action: this.now.button.text, ms: this.now.ms, since: this.now.at } : null);

  private waits: Hint[] = [];
  private told = new Map<string, Map<NoteKind, string>>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seq = 0;
  /** 창이 뒤에 있다. */
  private away = false;
  /** 차례가 와 다시 묻고 있는 안내(아직 `waits`에 있다). */
  private asking: Hint | null = null;

  constructor(private host: NotesHost) {}

  /** 마지막에 띄운 알림의 번호(`hint`의 `over`). */
  get last(): number {
    return this.seq;
  }

  /** 방금 한 일의 답(글뿐). `tail`이면 읽기 전에 다른 답에 밀려나도 그 뒤에 이어 보인다. false면 앞의 그런 글까지 갈음한다. */
  say(text: string, ms = 3000, tail?: boolean): void {
    const last = tail === undefined && text !== '' ? this.unread() : undefined;
    if (last) this.show({ text: `${text}${/[.!?…]$/.test(text) ? '' : '.'} ${last}`, ms: Math.max(ms, JOINED_MS), tail: last });
    else this.show({ text, ms, tail: tail ? text : undefined });
  }

  /** 앱의 답(`say`)이 더는 사실이 아니게 됐다: 아직 그 글이 떠 있으면 거둔다. */
  unsay(text: string): void {
    if (!this.now || this.now.docId !== undefined || this.now.text !== text) return;
    this.clear();
    this.next();
  }

  /** 방금 한 일의 답(단추 달림). 그 문서만의 답인데 다른 탭으로 옮겨 갔으면 돌아올 때까지 기다린다. */
  answer(n: Note): void {
    if (n.docId !== undefined && !this.host.open(n.docId)) return;
    if (!isHint(n)) return this.show(n);
    this.untell(n.docId, n.kind);
    this.take(n.docId, n.kind);
    if (this.host.active() === n.docId) this.show(n);
    else this.wait(n);
  }

  /** 묻지 않은 안내. `over`는 이 번호까지의 글 알림은 밀어내도 된다는 뜻이다(창을 떠났다 돌아온 사람에게는 지난 답이다). */
  hint(n: Hint, over = 0): void {
    if (!this.host.open(n.docId)) return;
    const cur = this.now;
    const told = this.told.get(n.docId)?.get(n.kind) === keyOf(n);
    if (cur?.docId === n.docId && cur.kind === n.kind) {
      if (keyOf(cur) === keyOf(n)) return;
      // 보이는 글과 단추가 같으면 그 자리에서 새것으로 바꾼다(단추에 둔 초점이 남는다).
      if (!told && cur.button && cur.text === n.text && cur.button.text === n.button?.text) return void (this.now = { ...n, id: cur.id, at: this.clock(), seen: 0 });
    }
    this.take(n.docId, n.kind); // 앞에 한 말은 이제 사실이 아니다.
    if (told) return this.next();
    const mine = this.host.active() === n.docId && !this.host.busy();
    if (mine && this.now && !this.now.button && (this.now.id <= over || (n.kind === 'outside' && isHint(this.now)))) this.pushed();
    if (mine && !this.now) this.show(n);
    else this.wait(n);
  }

  /** 단추를 눌렀다: 먼저 끝낸 것으로 적고 일을 시킨다. */
  press(id: number): void {
    const n = this.now;
    if (n?.id !== id) return;
    this.clear();
    this.tell(n);
    n.button?.run();
    this.next();
  }

  /** Esc로 닫았거나 제 시간이 다 됐다. */
  done(id: number): void {
    const n = this.now;
    if (n?.id !== id) return;
    this.clear();
    this.tell(n);
    this.next();
  }

  /** 그 종류의 알림을 거둔다(떠 있든 기다리든). 말한 것으로 적지 않는다. */
  drop(docId: string, kind: NoteKind): void {
    this.take(docId, kind);
    this.next();
  }

  /** 거두고, 다음에 같은 말을 또 할 수 있게 한다. */
  forget(docId: string, kind: NoteKind): void {
    this.untell(docId, kind);
    this.drop(docId, kind);
  }

  /** 창이 앞으로 왔거나 뒤로 갔다. */
  front(on: boolean): void {
    if (on !== this.away) return;
    this.away = !on;
    const n = this.now;
    if (!n) return;
    this.now = { ...n, at: this.clock(), seen: this.seenFor(n) };
    this.count();
  }

  /**
   * 그 문서의 '확인하는 중…'에 자리를 내준다: 묻기 전에 뜬 것(`over` 번호까지)은 밀려난다. 그 뒤에 온 것과, 이어 보일 글을 아직 다
   * 읽지 못한 것은 남는다(사라지면 '확인하는 중…'이 보인다).
   */
  makeRoom(docId: string, over: number): void {
    if (this.now && this.now.id <= over && !this.unread() && this.host.active() === docId) this.pushed();
  }

  /** 그 문서를 다시 읽기 시작한다: 바깥 변경 알림은 거두고, 글 알림은 '불러오는 중…'에 자리를 내준다(이어 보일 글을 다 읽었으면). */
  loading(docId: string): void {
    this.take(docId, 'outside');
    if (this.now && !this.now.button && !this.unread() && this.host.active() === docId) this.pushed();
  }

  /** 같은 번호의 문서를 다시 열었다: 그 문서를 두고 한 말은 모두 옛말이다(끝난 일의 알림은 남긴다). */
  reopened(docId: string): void {
    this.waits = this.waits.filter((w) => w.docId !== docId);
    if (isHint(this.now) && this.now.docId === docId) this.clear();
    const told = this.told.get(docId);
    for (const k of told ? [...told.keys()] : []) if (!ON_OPEN.includes(k)) told!.delete(k);
    this.next();
  }

  /** 지금 탭, 열린 문서, `busy`가 바뀌었다. */
  look(): void {
    const gone = (docId: string | undefined) => docId !== undefined && !this.host.open(docId);
    this.waits = this.waits.filter((w) => !gone(w.docId));
    for (const id of [...this.told.keys()]) if (gone(id)) this.told.delete(id);
    if (gone(this.now?.docId)) this.clear();
    else if (isHint(this.now) && this.now.docId !== this.host.active()) this.pushed();
    this.next();
  }

  dispose(): void {
    clearTimeout(this.timer);
  }

  private show(n: Note): void {
    this.pushed();
    this.now = { ...n, id: ++this.seq, at: this.clock(), seen: 0 };
    this.count();
  }

  private clock(): number | null {
    return this.away ? null : Date.now();
  }

  /** 글 알림의 시간을 처음부터 센다. 단추 달린 것은 `since`를 보고 그리는 쪽이 센다. */
  private count(): void {
    clearTimeout(this.timer);
    const n = this.now;
    if (n && !n.button && n.at !== null) this.timer = setTimeout(() => this.done(n.id), n.ms ?? 3000);
  }

  private clear(): void {
    clearTimeout(this.timer);
    this.now = null;
  }

  /** 창이 앞에 있는 채로 보인 시간. */
  private seenFor(n: Shown): number {
    return n.seen + (n.at === null ? 0 : Date.now() - n.at);
  }

  /** 떠 있는 글에서 아직 다 읽지 못한, 이어 보일 글. */
  private unread(): string | undefined {
    return this.now && this.seenFor(this.now) < SEEN_MS ? this.now.tail : undefined;
  }

  /** 떠 있던 것이 밀려났다. */
  private pushed(): void {
    const n = this.now;
    this.clear();
    if (!isHint(n)) return;
    if (!n.button && this.seenFor(n as Shown) >= SEEN_MS) this.tell(n);
    else this.wait(n);
  }

  /** 자리가 비었으면 지금 문서의 기다리던 안내를 띄운다(바깥 변경 먼저). 다시 물을 것이면 그 답이 올 때까지 줄에 둔다. */
  private next(): void {
    if (this.now || this.host.busy()) return;
    const mine = this.waits.filter((w) => w.docId === this.host.active());
    const n = mine.find((w) => w.kind === 'outside') ?? mine[0];
    if (!n) return;
    if (!n.again) return this.turn(n);
    if (this.asking === n) return;
    this.asking = n;
    const answered = () => {
      if (this.asking !== n) return;
      this.asking = null;
      // 아직 줄에 있으면 보지 못한 것이다.
      if (this.waits.includes(n) && !this.now && !this.host.busy() && this.host.active() === n.docId) this.turn(n);
      else this.next();
    };
    n.again().then(answered, answered);
  }

  private turn(n: Hint): void {
    this.take(n.docId, n.kind);
    this.show(n);
  }

  private wait(n: Hint): void {
    this.take(n.docId, n.kind);
    this.waits.push(n);
  }

  /** 그 문서의 그 종류를 기다리는 줄과 자리에서 뺀다. */
  private take(docId: string, kind: NoteKind): void {
    this.waits = this.waits.filter((w) => w.docId !== docId || w.kind !== kind);
    if (this.now?.docId === docId && this.now.kind === kind) this.clear();
  }

  private tell(n: Note): void {
    if (!isHint(n)) return;
    const of = this.told.get(n.docId) ?? new Map<NoteKind, string>();
    this.told.set(n.docId, of.set(n.kind, keyOf(n)));
  }

  private untell(docId: string, kind: NoteKind): void {
    this.told.get(docId)?.delete(kind);
  }
}

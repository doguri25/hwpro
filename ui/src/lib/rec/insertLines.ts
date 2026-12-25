// 여러 줄 글을 커서 자리에 "제 문단으로" 넣기(첫 바퀴 E3). 한 묶음이라 되돌리기 한 번에 모두 사라지고, 있던 문단은 가르지 않는다.
import type { BlockKind, CaretAt, DocId, EditCmd, EditResult, TextPos } from '../protocol';
import type { EditorSession } from '../edit/editor.svelte';
import { nextPara, textToCmds } from '../edit/textCmds';

export interface ParaBackend {
  docText(docId: DocId, from: TextPos, to: TextPos): Promise<string>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretAt | null>;
}

/** 마크다운에 넣을 문단 하나(줄바꿈 없는 글)와 그 종류. */
export interface ParaLine {
  text: string;
  block: BlockKind;
}

type Where = 'before' | 'after' | 'empty';

/**
 * `lines`를 `at`부터 제 문단으로 넣고 문단마다 종류를 정하는 명령. `before`는 `at` 문단 뒤에, `after`는 그 앞에 넣는다(둘 다 아니면 빈
 * 문단이다). 나눈 문단은 있던 문단의 종류를 이어받으므로 넣는 문단은 모두 종류를 정하고, 있던 문단은 건드리지 않는다.
 */
function blockCmds(at: TextPos, lines: readonly ParaLine[], where: Where): EditCmd[] {
  const joined = lines.map((l) => l.text).join('\n');
  const cmds = textToCmds(at, where === 'before' ? `\n${joined}` : where === 'after' ? `${joined}\n` : joined);
  let p = where === 'before' ? nextPara(at) : { ...at, offset: 0 };
  let end = p;
  for (const l of lines) {
    cmds.push({ kind: 'SetBlockKind', start: p, end: p, block: l.block });
    end = { ...p, offset: Array.from(l.text).length };
    p = nextPara(p);
  }
  // 종류 명령 뒤의 커서는 그 문단 맨 앞이다. 빈 넣기로 글자 그대로 넣었을 때의 자리에 둔다.
  cmds.push({ kind: 'InsertText', at: where === 'after' ? p : end, text: '' });
  return cmds;
}

/** `pos`에 치면 누름틀 안에 드는가. */
async function inSlot(backend: ParaBackend, docId: DocId, pos: TextPos): Promise<boolean> {
  return (await backend.docCaret(docId, pos).catch(() => null))?.slot === true;
}

/** `pos`부터 그 문단 끝까지의 글자 수. */
async function restOfPara(backend: ParaBackend, docId: DocId, pos: TextPos): Promise<number> {
  const count = (t: string) => Array.from(t).length;
  try {
    // 다음 문단 처음까지의 글은 문단 사이 줄바꿈 하나로 끝난다(문단 안에도 줄바꿈이 있을 수 있어 찾지 않고 끝에서 뺀다).
    return count(await backend.docText(docId, pos, nextPara(pos))) - 1;
  } catch {
    // 구역이나 칸의 마지막 문단이라 다음이 없다. 다음 구역의 자리를 주면(없는 구역이어도) 핵심부가 이 구역·칸의 끝으로 자른다.
    return count(await backend.docText(docId, pos, { section: pos.section + 1, para: 0, offset: 0, cell: [] }));
  }
}

/**
 * 커서가 있는 문단을 기준으로 `text`를 넣는다: 문단 가운데나 끝이면 그 문단 뒤에, 맨 앞이면 그 앞에 새 문단들로,
 * 빈 문단이면 그 문단에. 선택이 있어도 고른 글을 지우지 않는다. 줄에 남은 입력이 모두 끝난 차례에 자리를 정하고,
 * 누름틀로 시작하는 문단이면 틀에 들지 않게, 틀뿐이면 그 문단 뒤에, 글이 더 있으면 먼저 나누고 앞 문단에 넣는다.
 * 그동안 뒤에 온 입력은 기다린다. 넣지 못했으면(고칠 수 없는 자리 따위) 까닭은 편집 세션이 알리고 문서는 그대로다.
 * `lines`(마크다운)가 있으면 그 문단들을 종류대로 넣고, 그것이 거절되면(겹 목록 안처럼 종류를 정할 수 없는 자리) `text`를 그대로 넣는다.
 */
export async function insertLines(ed: EditorSession, backend: ParaBackend, docId: DocId, text: string, lines?: readonly ParaLine[]): Promise<'done' | 'noCaret' | 'failed'> {
  let noCaret = false;
  let cmds: EditCmd[] = [];
  let sent: Promise<{ result: EditResult | null; error?: unknown }> | undefined;
  await ed.inTurn(
    async (here) => {
      if (!here) return void (noCaret = true);
      const rest = await restOfPara(backend, docId, here);
      const slot = here.offset === 0 && (await inSlot(backend, docId, here));
      const where: Where = here.offset > 0 || (slot && rest === 0) ? 'before' : rest > 0 ? 'after' : 'empty';
      const at = where === 'before' ? { ...here, offset: here.offset + rest } : here;
      if (lines) cmds = blockCmds(at, lines, where);
      else if (slot && where === 'after') cmds = [{ kind: 'SplitParagraph', at }, ...textToCmds(at, text)];
      else cmds = textToCmds(at, where === 'before' ? `\n${text}` : where === 'after' ? `${text}\n` : text);
    },
    () => void (sent = lines ? ed.tryBatch(cmds) : ed.applyBatch(cmds).then((result) => ({ result }))),
  );
  if (noCaret) return 'noCaret';
  const out = await sent;
  // 거절된 묶음은 아무것도 바꾸지 않았다. 글자 그대로 넣어 보고, 그것도 안 되면 편집 세션이 까닭을 알린다.
  if (lines && out?.error) return insertLines(ed, backend, docId, text);
  return out?.result ? 'done' : 'failed';
}

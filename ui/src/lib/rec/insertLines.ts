// 여러 줄 글을 커서 자리에 "제 문단으로" 넣기(첫 바퀴 E3). 한 묶음이라 되돌리기 한 번에 모두 사라지고, 있던 문단은 가르지 않는다.
import type { DocId, EditCmd, EditResult, TextPos } from '../protocol';
import type { EditorSession } from '../edit/editor.svelte';
import { nextPara, textToCmds } from '../edit/textCmds';

export interface ParaBackend {
  docText(docId: DocId, from: TextPos, to: TextPos): Promise<string>;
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
 * 그동안 뒤에 온 입력은 기다린다. 넣지 못했으면(고칠 수 없는 자리 따위) 까닭은 편집 세션이 알리고 문서는 그대로다.
 */
export async function insertLines(ed: EditorSession, backend: ParaBackend, docId: DocId, text: string): Promise<'done' | 'noCaret' | 'failed'> {
  let noCaret = false;
  let cmds: EditCmd[] = [];
  let sent: Promise<EditResult | null> | undefined;
  await ed.inTurn(
    async (here) => {
      if (!here) return void (noCaret = true);
      const rest = await restOfPara(backend, docId, here);
      if (here.offset > 0) cmds = textToCmds({ ...here, offset: here.offset + rest }, `\n${text}`);
      else cmds = textToCmds(here, rest > 0 ? `${text}\n` : text);
    },
    () => void (sent = ed.applyBatch(cmds)),
  );
  if (noCaret) return 'noCaret';
  return (await sent) ? 'done' : 'failed';
}

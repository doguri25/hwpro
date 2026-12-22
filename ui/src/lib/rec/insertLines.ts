// 여러 줄 글을 커서 자리에 "제 줄로" 넣기(첫 바퀴 E3). 길은 편집기 붙여넣기 그대로다(한 묶음 = 되돌리기 한 번, 그 자리의 글자 모양).
import type { DocId, Motion, Moved, TextPos } from '../protocol';
import type { EditorSession } from '../edit/editor.svelte';

export interface MoveBackend {
  docMove(docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null): Promise<Moved>;
}

const sameParagraph = (a: TextPos, b: TextPos) =>
  a.section === b.section && a.para === b.para && JSON.stringify(a.cell) === JSON.stringify(b.cell);

/**
 * 커서(선택이 있으면 붙여넣기처럼 선택을 바꿔 넣는다)에 `text`를 넣는다. 커서가 줄 가운데면 앞뒤 글과 한 줄로 엉키지 않게
 * 문단을 나눠 넣는다. 넣지 못했으면(고칠 수 없는 자리 따위) 까닭은 편집 세션이 알리고 문서는 그대로다.
 */
export async function insertLines(ed: EditorSession, backend: MoveBackend, docId: DocId, text: string): Promise<'done' | 'noCaret' | 'failed'> {
  // 줄에 남은 입력이 모두 끝난 때의 자리로 셈한다.
  await ed.copyText();
  const r = ed.formatRange();
  if (!r) return 'noCaret';
  const head = r.start.offset > 0 ? '\n' : '';
  // 오른쪽 한 글자가 같은 문단이면 뒤에 글이 남아 있다.
  const next = (await backend.docMove(docId, r.end, 'right', null)).pos;
  const tail = sameParagraph(next, r.end) && next.offset > r.end.offset ? '\n' : '';
  const before = ed.revision;
  ed.dispatch({ kind: 'paste', text: head + text + tail });
  await ed.copyText();
  return ed.revision === before ? 'failed' : 'done';
}

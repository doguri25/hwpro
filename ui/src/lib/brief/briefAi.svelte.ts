// 받은 공문의 할 일을 AI로 정리하기: 문서 글 전체를 짜서 보내는 내용 카드로 보이고, 카드의 Enter로만 보낸다. 규칙은 `ai/cardSend.svelte.ts`에 있다.
import type { AiCancelTarget } from '../backend';
import { CardSend, type CardHost } from '../ai/cardSend.svelte';
import type { AiPreview } from '../ai/aiPreview.svelte';
import type { AiPrepared, DocBrief, DocId } from '../protocol';
import { BRIEF_TEXT, briefErrorText } from './briefText';

export interface BriefAiBackend {
  aiPrepareBrief(docId: DocId): Promise<AiPrepared>;
  aiBrief(docId: DocId, prepId: string): Promise<DocBrief>;
  aiCancel(target?: AiCancelTarget): Promise<void>;
}

export type BriefAiHost = CardHost<DocBrief>;

export class BriefAi extends CardSend<DocBrief> {
  constructor(backend: BriefAiBackend, view: Pick<AiPreview, 'card' | 'open' | 'close' | 'sent'>, host: BriefAiHost) {
    super(
      {
        kind: 'brief',
        make: (docId) => backend.aiPrepareBrief(docId),
        send: (docId, prepId) => backend.aiBrief(docId, prepId),
        cancel: (target) => backend.aiCancel(target),
        text: BRIEF_TEXT,
        error: briefErrorText,
      },
      view,
      host,
    );
  }
}

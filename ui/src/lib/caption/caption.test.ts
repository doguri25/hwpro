import { describe, expect, test } from 'vitest';
import type { CaptionInfo } from '../protocol';
import { CAPTION_TEXT, captionBar, captionSay, noCaption, parseCaption } from './caption';

const now = (o: Partial<CaptionInfo> = {}): CaptionInfo => ({ text: '학교 전경', side: 'bottom', fixed: false, ...o });

describe('캡션', () => {
  test('/캡션 뒤의 글', () => {
    expect(['', ' 학교   전경 ', '위로', '아래에', '없음', '없애기'].map(parseCaption)).toEqual([{ text: '' }, { text: '학교 전경' }, { side: 'top' }, { side: 'bottom' }, null, null]);
    expect(parseCaption('가'.repeat(500))).toEqual({ text: '가'.repeat(500) });
    expect(parseCaption('가'.repeat(501))).toEqual({ error: CAPTION_TEXT.long });
    expect(parseCaption('toString')).toEqual({ text: 'toString' });
  });
  test('할 수 없는 까닭과 알림', () => {
    expect([noCaption(null, undefined), noCaption(null, now({ fixed: true })), noCaption({ text: '' }, undefined)]).toEqual([CAPTION_TEXT.absent, null, null]);
    expect([noCaption({ text: '학교 전경' }, now()), noCaption({ side: 'top' }, now()), noCaption({ side: 'top' }, now({ fixed: true }))]).toEqual([CAPTION_TEXT.unchanged, null, CAPTION_TEXT.fixed]);
    expect([captionSay({ text: '' }, undefined), captionSay({ text: '' }, now()), captionSay(null, now())]).toEqual([CAPTION_TEXT.put, CAPTION_TEXT.changed, CAPTION_TEXT.gone]);
  });
  test('막대에는 지금 글을 채운다', () => {
    expect([captionBar(undefined), captionBar(now()), captionBar(now({ fixed: true }))]).toEqual(['/캡션 ', '/캡션 학교 전경', '/캡션 ']);
  });
});

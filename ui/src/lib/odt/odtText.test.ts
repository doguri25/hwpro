import { describe, expect, it } from 'vitest';
import { ODT_TEXT, editRejectText, isOdtName, openErrorText } from './odtText';

describe('odtText', () => {
  it('글귀는 글자 그대로', () => {
    expect(ODT_TEXT.openNotice).toBe('화면 배치가 원래 프로그램과 다를 수 있습니다. 저장하는 내용은 원본 그대로입니다.');
    expect(ODT_TEXT.editUnsupported).toBe('ODT에서는 아직 이렇게 고칠 수 없습니다. 문단 안의 글만 고칠 수 있습니다.');
    expect(ODT_TEXT.encrypted).toBe('암호가 걸린 ODT는 열 수 없습니다.');
  });

  it('ODT 이름만 알아본다', () => {
    expect(isOdtName('보고서.odt')).toBe(true);
    expect(isOdtName('보고서.ODT')).toBe(true);
    expect(isOdtName('보고서.odt.hwpx')).toBe(false);
    expect(isOdtName('odt')).toBe(false);
  });

  it('ODT 코드만 바꾸고 다른 코드는 핵심부 문구 그대로', () => {
    expect(editRejectText('ODT_EDIT_UNSUPPORTED', '핵심부')).toBe(ODT_TEXT.editUnsupported);
    expect(editRejectText('PART_LOCKED', '잠김')).toBe('잠김');
    expect(openErrorText('ODT_ENCRYPTED', '핵심부')).toBe(ODT_TEXT.encrypted);
    expect(openErrorText('ENCRYPTED', '암호')).toBe('암호');
  });
});

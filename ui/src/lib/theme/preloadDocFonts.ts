// 문서 글꼴 미리 읽기. docfonts.css의 글꼴은 쪽 SVG가 처음 쓸 때에야 읽히기 시작하고(font-display: block),
// 그동안 그 글꼴의 글자는 보이지 않다가 읽힌 뒤 배치·그리기를 한 번 더 해서 나타난다(표본 A에서 0.3초 늦음).
// 문서 보기가 처음 뜰 때(종이가 뜨고 쪽 SVG를 기다리는 동안) 미리 읽어 첫 쪽이 한 번에 그려지게 한다.
// 앱 시작 때 읽으면 종이가 0.1초쯤 늦게 떠서 그때로 미뤘고, 문서 없이 띄운 앱은 읽지 않는다.
// 근거와 수치: docs/dev/M1-측정.md 측정 2.
//
// 명조 목록(문서 글자 묶음의 55%)에 들어가는 Batang만 읽는다. Gulim·Dotum은 그 글꼴을 쓴 문서에서만,
// Pretendard는 시스템에 한글 고딕(Noto Sans CJK KR, Apple SD Gothic Neo)이 없을 때만 쓰여 미리 읽으면 대개 낭비다.
// 파일은 앱 안의 것(font-src 'self')이고, load()는 기다리지 않으므로 첫 화면 그리기를 막지 않는다.

/** FontFaceSet.load에 넘기는 글꼴 지정. family는 docfonts.css에 선언된 이름이어야 한다. */
export const PRELOAD_DOC_FONTS: readonly string[] = ["16px 'Batang'"];

export function preloadDocFonts(fonts: Pick<FontFaceSet, 'load'> | undefined = globalThis.document?.fonts): void {
  if (!fonts) return;
  for (const f of PRELOAD_DOC_FONTS) {
    // 실패해도(파일이 없거나 글꼴 집합이 막힘) 쪽은 그때 다시 읽기를 시도한다. 여기서는 삼킨다.
    fonts.load(f).catch(() => {});
  }
}

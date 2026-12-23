// 첫 쪽 그림 하나: 모두 보기가 쪽을 작게 그리는 길(쪽 SVG → 정화 → id 접두)을 그대로 쓴다.
import type { PageSvg } from '../protocol';
import { sanitizeSvg } from '../view/sanitize';
import { prefixSvgIds } from '../view/svgIds';

export async function firstPage(backend: { pageSvg(docId: string, page: number): Promise<PageSvg> }, docId: string): Promise<SVGSVGElement | null> {
  const out = sanitizeSvg((await backend.pageSvg(docId, 0)).svg);
  if (!out) return null;
  // 종이에 붙은 같은 쪽과 id가 겹치지 않게 다른 접두를 단다.
  prefixSvgIds(out.node, `thumb-${docId.replace(/[^A-Za-z0-9_-]/g, '_')}-`);
  return out.node;
}

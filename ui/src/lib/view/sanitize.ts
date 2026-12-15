// rhwp가 만든 쪽 SVG를 허용 목록으로 정화한다. 보안 경계: 모르는 요소·속성은 버린다.
// 원본 트리를 고치지 않고, 허용된 것만 새 트리에 복사한다(innerHTML은 쓰지 않는다).

export interface SanitizeReport {
  removedElements: number;
  removedAttributes: number;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
const XLINK_NS = 'http://www.w3.org/1999/xlink';
const XML_NS = 'http://www.w3.org/XML/1998/namespace';
const XMLNS_NS = 'http://www.w3.org/2000/xmlns/';

// 부록 A의 요소 목록 + tspan title desc. script, foreignObject, iframe, style, use, pattern, animate… 는 없다.
const ALLOWED_ELEMENTS = new Set([
  'svg', 'g', 'defs', 'clipPath', 'mask', 'filter', 'feColorMatrix', 'marker',
  'rect', 'line', 'path', 'polygon', 'polyline', 'circle', 'ellipse',
  'text', 'tspan', 'image', 'linearGradient', 'radialGradient', 'stop', 'title', 'desc',
]);

const ALLOWED_ATTRS = new Set([
  'x', 'y', 'x1', 'y1', 'x2', 'y2', 'cx', 'cy', 'r', 'rx', 'ry', 'fx', 'fy', 'width', 'height',
  'd', 'points', 'transform', 'viewBox', 'preserveAspectRatio', 'overflow', 'id', 'class',
  'clip-path', 'mask', 'filter', 'marker-start', 'marker-end', 'markerWidth', 'markerHeight',
  'markerUnits', 'refX', 'refY', 'orient', 'maskUnits', 'gradientUnits', 'offset', 'stop-color',
  'fill', 'fill-opacity', 'stroke', 'stroke-width', 'stroke-dasharray', 'stroke-linecap',
  'stroke-linejoin', 'stroke-miterlimit', 'stroke-opacity', 'opacity', 'paint-order',
  'font-family', 'font-size', 'font-style', 'font-weight', 'dominant-baseline', 'text-anchor',
  'textLength', 'lengthAdjust', 'href', 'style', 'type', 'values',
  'data-ole-chart-presentation',
]);
// 맨 바깥 svg는 인라인 CSS 상자라 style(position:fixed 등)·class·transform 으로 쪽 칸을 빠져나갈 수 있다.
// 그래서 크기·보기 영역만 받는다. 안쪽에 중첩된 svg는 SVG 좌표계 안에서만 그려지므로 일반 규칙을 따른다.
const ROOT_ATTRS = new Set(['viewBox', 'width', 'height', 'preserveAspectRatio']);
const DATA_RHWP = /^data-rhwp-[A-Za-z0-9_-]+$/;

// 문서 안 참조: 공백·따옴표·괄호 없는 #id
const LOCAL_REF = /^#[^\s'"()<>\\]*$/;
const DATA_RASTER = /^data:image\/(?:png|jpeg|gif|webp|bmp);base64,[A-Za-z0-9+/=\s]*$/i;
const DATA_SVG = /^data:image\/svg\+xml[;,][^\s]*$/i;

// url(#id)만 허용되는 값(색·클립·마스크·필터·표식·style 모두)
const LOCAL_URL = /url\(\s*(['"]?)\s*#[^)'"\s\\]*\s*\1\s*\)/gi;
const DANGEROUS_CSS = /url\s*\(|image-set\s*\(|image\s*\(|src\s*\(|element\s*\(|cross-fade\s*\(|@|expression\s*\(|javascript:|vbscript:|behaviou?r|binding|\\/i;

function safeCssLike(value: string): boolean {
  const rest = value.replace(LOCAL_URL, '');
  return !DANGEROUS_CSS.test(rest);
}

function safeHref(value: string, tag: string): boolean {
  if (LOCAL_REF.test(value)) return true;
  if (tag !== 'image') return false; // 그림 요소 말고는 data:도 쓰지 않는다
  if (DATA_RASTER.test(value)) return true;
  // SVG 그림은 그림 문맥에서만 그려져 스크립트·바깥 자원이 막힌다.
  return DATA_SVG.test(value);
}

/** 허용되는 속성이면 [저장할 이름, 이름공간]을, 아니면 null. */
function attrKey(a: Attr): { name: string; ns: string | null } | null {
  const ns = a.namespaceURI;
  if (ns === null || ns === '') {
    const n = a.name;
    if (n.length >= 2 && n[0].toLowerCase() === 'o' && n[1].toLowerCase() === 'n') return null;
    if (ALLOWED_ATTRS.has(n) || DATA_RHWP.test(n)) return { name: n, ns: null };
    return null;
  }
  if (ns === XLINK_NS && a.localName === 'href') return { name: 'xlink:href', ns: XLINK_NS };
  if (ns === XML_NS && a.localName === 'space') return { name: 'xml:space', ns: XML_NS };
  return null;
}

function isNsDecl(a: Attr): boolean {
  return a.namespaceURI === XMLNS_NS && (a.name === 'xmlns' || a.name === 'xmlns:xlink');
}

function copyAttributes(src: Element, dst: Element, tag: string, report: SanitizeReport, isRoot = false): void {
  for (const a of Array.from(src.attributes)) {
    if (isNsDecl(a)) continue; // 이름공간 선언은 요소 생성이 대신한다
    const key = attrKey(a);
    if (!key || (isRoot && !ROOT_ATTRS.has(key.name))) {
      report.removedAttributes++;
      continue;
    }
    const v = a.value;
    let ok: boolean;
    if (key.name === 'href' || key.name === 'xlink:href') ok = safeHref(v, tag);
    else ok = safeCssLike(v);
    if (!ok) {
      report.removedAttributes++;
      continue;
    }
    if (key.ns) dst.setAttributeNS(key.ns, key.name, v);
    else dst.setAttribute(key.name, v);
  }
}

function countElements(n: Element): number {
  return 1 + n.getElementsByTagName('*').length;
}

export function sanitizeSvg(
  svgText: string,
  doc: Document = document,
): { node: SVGSVGElement; report: SanitizeReport } | null {
  if (typeof svgText !== 'string' || svgText.length === 0) return null;
  // DOCTYPE(내부 엔티티·외부 DTD)는 아예 받지 않는다. rhwp는 만들지 않는다.
  if (/<!\s*(?:DOCTYPE|ENTITY)/i.test(svgText)) return null;

  let parsed: Document;
  try {
    parsed = new DOMParser().parseFromString(svgText, 'image/svg+xml');
  } catch {
    return null;
  }
  if (parsed.getElementsByTagName('parsererror').length > 0) return null;
  if (parsed.doctype) return null;
  const root = parsed.documentElement;
  if (!root || root.namespaceURI !== SVG_NS || root.localName !== 'svg') return null;

  const report: SanitizeReport = { removedElements: 0, removedAttributes: 0 };
  try {
    const out = doc.createElementNS(SVG_NS, 'svg');
    copyAttributes(root, out, 'svg', report, true);

    // 재귀 대신 명시적 스택(깊게 중첩한 입력으로 호출 스택을 터뜨리지 못하게).
    // 자식은 거꾸로 쌓아 순서를 지킨다. 부모(dst)는 쌓을 때 정해진다.
    const stack: Array<{ src: Node; dst: Element }> = [];
    const pushChildren = (src: Node, dst: Element) => {
      for (let c = src.lastChild; c; c = c.previousSibling) stack.push({ src: c, dst });
    };
    pushChildren(root, out);

    while (stack.length > 0) {
      const { src, dst } = stack.pop()!;
      if (src.nodeType === 3 || src.nodeType === 4) {
        dst.appendChild(doc.createTextNode(src.nodeValue ?? ''));
        continue;
      }
      if (src.nodeType !== 1) continue; // 주석·처리 지시문은 버린다(세지 않는다)
      const el = src as Element;
      if (el.namespaceURI !== SVG_NS) {
        report.removedElements += countElements(el);
        continue;
      }
      const tag = el.localName;
      if (tag === 'a') {
        // 링크는 풀어내고 자식만 남긴다
        report.removedElements++;
        pushChildren(el, dst);
        continue;
      }
      if (!ALLOWED_ELEMENTS.has(tag)) {
        report.removedElements += countElements(el);
        continue;
      }
      const copy = doc.createElementNS(SVG_NS, tag);
      copyAttributes(el, copy, tag, report);
      dst.appendChild(copy);
      pushChildren(el, copy);
    }
    return { node: out as SVGSVGElement, report };
  } catch {
    return null;
  }
}

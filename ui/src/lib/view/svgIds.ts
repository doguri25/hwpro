// 여러 쪽의 SVG를 한 문서에 인라인으로 붙이면 id(예: body-clip-8)가 쪽 사이에 겹쳐 url(#…)가 엉뚱한 쪽의 것을 가리킨다.
// 붙이기 전에 쪽마다 다른 접두를 달아 id와 그 참조를 함께 고친다. 정화기는 이 일을 하지 않는다.

// url(#id), url('#id'), url( "#id" ) 모두. 정화기를 거쳤다면 #로 시작하는 것만 남아 있다.
const URL_REF = /url\(\s*(['"]?)\s*#([^)'"\s]*)\s*\1\s*\)/gi;

/** `root` 안의 모든 id와, 그것을 가리키는 href·xlink:href="#…"·url(#…)(속성과 style 안)에 `prefix`를 붙인다(제자리 수정). */
export function prefixSvgIds(root: Element, prefix: string): void {
  if (prefix === '') return;
  const fix = (el: Element) => {
    for (const a of Array.from(el.attributes)) {
      const v = a.value;
      if (a.name === 'id') {
        a.value = prefix + v;
      } else if (a.name === 'href' || a.name === 'xlink:href') {
        // data:나 바깥 주소는 그대로. 문서 안 참조(#…)만 고친다.
        if (v.startsWith('#')) a.value = '#' + prefix + v.slice(1);
      } else if (v.includes('url(')) {
        a.value = v.replace(URL_REF, (_m, _q, id: string) => `url(#${prefix}${id})`);
      }
    }
  };
  fix(root);
  for (const el of Array.from(root.getElementsByTagName('*'))) fix(el);
}

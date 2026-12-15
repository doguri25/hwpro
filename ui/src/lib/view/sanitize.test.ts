import { describe, expect, it } from 'vitest';
import fixture from './__fixtures__/rhwp-page.svg?raw';
import { sanitizeSvg } from './sanitize';

const NS = 'xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"';
const wrap = (inner: string, rootAttrs = '') => `<svg ${NS} width="10" height="10" viewBox="0 0 10 10" ${rootAttrs}>${inner}</svg>`;
const run = (s: string) => sanitizeSvg(s);
const ser = (s: string) => {
  const r = run(s);
  return r ? new XMLSerializer().serializeToString(r.node) : null;
};
const count = (n: Element, sel: string) => n.getElementsByTagName(sel).length;

describe('sanitizeSvg: 정상 rhwp 쪽', () => {
  it('keeps_rhwp_page_intact', () => {
    const original = new DOMParser().parseFromString(fixture, 'image/svg+xml');
    const r = run(fixture)!;
    expect(r).not.toBeNull();
    expect(r.report).toEqual({ removedElements: 0, removedAttributes: 0 });
    expect(count(r.node, 'text')).toBe(original.getElementsByTagName('text').length);
    expect(count(r.node, 'text')).toBe(3);
    // 글·글꼴·길이 맞춤 속성이 그대로
    const t = r.node.getElementsByTagName('text')[0];
    expect(t.textContent).toBe('안녕하세요');
    expect(t.getAttribute('textLength')).toBe('120.5');
    expect(t.getAttribute('font-family')).toContain('함초롬바탕');
    expect(r.node.getAttribute('viewBox')).toBe('0 0 793.7066666666667 1122.5066666666667');
    expect(r.node.namespaceURI).toBe('http://www.w3.org/2000/svg');
    // 모든 요소 수가 같다
    expect(r.node.getElementsByTagName('*').length).toBe(original.getElementsByTagName('*').length - 1);
  });
});

describe('sanitizeSvg: 요소', () => {
  it('removes_script_and_foreignObject', () => {
    const r = run(
      wrap(
        '<script>alert(1)</script><foreignObject width="5" height="5"><div xmlns="http://www.w3.org/1999/xhtml">x<script>1</script></div></foreignObject><text x="1" y="1">남음</text>',
      ),
    )!;
    expect(count(r.node, 'script')).toBe(0);
    expect(count(r.node, 'foreignObject')).toBe(0);
    expect(r.node.textContent).toBe('남음');
    expect(r.report.removedElements).toBeGreaterThanOrEqual(2);
  });

  it('removes scripts in other namespaces and with odd case', () => {
    const s = ser(
      wrap(
        '<html:script xmlns:html="http://www.w3.org/1999/xhtml">alert(1)</html:script><SCRIPT>alert(2)</SCRIPT><Script>alert(3)</Script><svg:script xmlns:svg="http://www.w3.org/2000/svg">alert(4)</svg:script>',
      ),
    )!;
    expect(s.toLowerCase()).not.toContain('script');
    expect(s).not.toContain('alert');
  });

  it('removes unknown elements with their children', () => {
    const r = run(wrap('<pattern id="p"><rect width="1" height="1"/></pattern><animate attributeName="x"/><set attributeName="href" to="javascript:1"/><iframe/><object/><embed/><switch><text>x</text></switch><symbol><text>y</text></symbol>'))!;
    expect(r.node.getElementsByTagName('*').length).toBe(0);
    expect(r.node.textContent).toBe('');
  });

  it('removes_use_and_style_element', () => {
    const s = ser(wrap('<use href="#a"/><use xlink:href="http://evil/x.svg#a"/><style>@import url(http://evil/x.css); text{fill:red}</style><text>t</text>'))!;
    expect(s).not.toContain('<use');
    expect(s).not.toContain('<style');
    expect(s).not.toContain('evil');
    expect(s).toContain('t</text>');
  });
  it('removes_style_element (cdata, odd case)', () => {
    const s = ser(wrap('<STYLE><![CDATA[@import "http://evil/a.css";]]></STYLE><svg:style xmlns:svg="http://www.w3.org/2000/svg">a{}</svg:style>'))!;
    expect(s.toLowerCase()).not.toContain('style');
    expect(s).not.toContain('evil');
  });

  it('unwraps_anchor_keeps_text', () => {
    const r = run(wrap('<a href="http://evil/"><text x="1" y="1">링크 글</text></a><a xlink:href="javascript:alert(1)"><rect width="3" height="3"/></a>'))!;
    expect(count(r.node, 'a')).toBe(0);
    expect(r.node.textContent).toBe('링크 글');
    expect(count(r.node, 'rect')).toBe(1);
    expect(r.node.outerHTML ?? '').not.toContain('evil');
  });

  it('keeps order when unwrapping anchors', () => {
    const r = run(wrap('<text id="a">1</text><a><text id="b">2</text><text id="c">3</text></a><text id="d">4</text>'))!;
    expect([...r.node.getElementsByTagName('text')].map((t) => t.id)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('survives deep nesting without stack overflow', () => {
    const depth = 3000;
    const s = wrap('<g>'.repeat(depth) + '<text>x</text>' + '</g>'.repeat(depth));
    const r = run(s);
    // 구현이 그대로 통과시키거나 null이어도 되지만 던지면 안 된다.
    if (r) expect(r.node.textContent).toBe('x');
    // 던지지 않는지만 본다. jsdom은 깊은 중첩에서 느려서(리눅스 1초, CI 맥 7.5초) 기본 5초 기한으로는 맥에서 가끔 넘는다.
  }, 30_000);
});

describe('sanitizeSvg: 속성', () => {
  it('drops_event_handlers', () => {
    const s = ser(wrap('<rect width="1" height="1" onload="alert(1)" onclick="alert(2)" onmouseover="x" OnClick="y" ONLOAD="z"/><g onfocus="1"/>', 'onload="alert(3)"'))!;
    expect(s.toLowerCase()).not.toContain('onload');
    expect(s.toLowerCase()).not.toContain('onclick');
    expect(s.toLowerCase()).not.toContain('onmouseover');
    expect(s.toLowerCase()).not.toContain('onfocus');
    expect(s).not.toContain('alert');
  });

  it('drops event handlers declared with xlink or other namespaces', () => {
    const s = ser(wrap('<rect width="1" height="1" xmlns:x="urn:x" x:onclick="alert(1)" xlink:onclick="alert(2)"/>'))!;
    expect(s).not.toContain('alert');
  });

  it('drops unknown attributes but keeps data-rhwp-*', () => {
    const r = run(wrap('<rect width="1" height="1" data-evil="1" data-rhwp-kind="a" data-ole-chart-presentation="x" foo="bar" contenteditable="true" tabindex="0"/>'))!;
    const rect = r.node.getElementsByTagName('rect')[0];
    expect(rect.getAttribute('data-rhwp-kind')).toBe('a');
    expect(rect.getAttribute('data-ole-chart-presentation')).toBe('x');
    expect(rect.hasAttribute('data-evil')).toBe(false);
    expect(rect.hasAttribute('foo')).toBe(false);
    expect(rect.hasAttribute('tabindex')).toBe(false);
    expect(rect.hasAttribute('contenteditable')).toBe(false);
    expect(r.report.removedAttributes).toBe(4);
  });

  const BAD_HREFS = [
    'http://evil.example/a.png',
    'https://evil.example/a.png',
    'HTTP://evil.example/a.png',
    'file:///etc/passwd',
    '//evil.example/a.png',
    'javascript:alert(1)',
    'JavaScript:alert(1)',
    ' javascript:alert(1)',
    'jav&#x09;ascript:alert(1)',
    '&#106;avascript:alert(1)',
    '&#x6A;avascript&#58;alert(1)',
    'jav&#10;ascript:alert(1)',
    'vbscript:msgbox(1)',
    'data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==',
    'data:image/png,notbase64',
    'data:application/javascript;base64,YWxlcnQoMSk=',
    'blob:http://x/y',
    'ftp://x/y',
    '/local/path.png',
    'relative.png',
    'image.png#frag',
    '',
  ];
  it('drops_external_href (href and xlink:href, on image)', () => {
    for (const h of BAD_HREFS) {
      for (const attr of ['href', 'xlink:href']) {
        const s = ser(wrap(`<image width="1" height="1" ${attr}="${h}"/>`))!;
        expect(s, `${attr}=${h}`).not.toMatch(/href=/);
      }
    }
  });
  it('drops external href on gradients and others', () => {
    const s = ser(wrap('<defs><linearGradient id="g" href="http://evil/g"/><linearGradient id="h" xlink:href="//evil/g"/></defs>'))!;
    expect(s).not.toContain('evil');
    expect(s).not.toMatch(/href=/);
  });
  it('drops href with a foreign namespace prefix named xlink', () => {
    const s = ser(
      `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://evil.example/ns"><image width="1" height="1" xlink:href="#a"/></svg>`,
    )!;
    expect(s).not.toMatch(/href=/);
  });

  it('keeps_data_png_href and internal refs', () => {
    const png = 'data:image/png;base64,iVBORw0KGgo=';
    const r = run(wrap(`<defs><linearGradient id="g"/><linearGradient id="h" xlink:href="#g"/></defs><image width="1" height="1" href="${png}"/><image width="1" height="1" xlink:href="data:image/jpeg;base64,/9j/4AAQ"/><image width="1" height="1" href="DATA:IMAGE/GIF;BASE64,R0lGOD"/>`))!;
    const imgs = [...r.node.getElementsByTagName('image')];
    expect(imgs).toHaveLength(3);
    expect(imgs[0].getAttribute('href')).toBe(png);
    expect(imgs[1].getAttributeNS('http://www.w3.org/1999/xlink', 'href')).toBe('data:image/jpeg;base64,/9j/4AAQ');
    expect(r.node.getElementsByTagName('linearGradient')[1].getAttributeNS('http://www.w3.org/1999/xlink', 'href')).toBe('#g');
    expect(r.report.removedAttributes).toBe(0);
  });

  it('keeps_svg_data_href_on_image_only', () => {
    const svgData = 'data:image/svg+xml;base64,PHN2Zy8+';
    const ok = run(wrap(`<image width="1" height="1" href="${svgData}"/>`))!;
    expect(ok.node.getElementsByTagName('image')[0].getAttribute('href')).toBe(svgData);
    // 다른 요소에서는 요소째 제거(pattern, use)되거나 속성이 지워진다
    const other = ser(wrap(`<pattern id="p" href="${svgData}"/><use href="${svgData}"/><linearGradient id="g" href="${svgData}"/>`))!;
    expect(other).not.toContain('svg+xml');
    expect(other).not.toContain('<pattern');
    expect(other).not.toContain('<use');
  });

  it('drops_external_url_in_style_and_fill', () => {
    const evil = [
      'url(http://evil/x)',
      'url("http://evil/x")',
      "url('http://evil/x')",
      'url( http://evil/x )',
      'URL(http://evil/x)',
      'url(//evil/x)',
      'url(data:image/png;base64,AAAA)',
      'url(javascript:alert(1))',
      'url(file:///etc/passwd)',
      'url(#a) url(http://evil/x)',
      'url(#a), url(http://evil/x)',
      '&#117;rl(http://evil/x)',
      'u&#x72;l(http://evil/x)',
      'image-set("http://evil/x" 1x)',
      'image-set(url(http://evil/x) 1x)',
      'src(http://evil/x)',
    ];
    for (const raw of evil) {
      const v = raw.replace(/"/g, '&quot;');
      for (const a of ['fill', 'stroke', 'clip-path', 'mask', 'filter', 'marker-start', 'marker-end']) {
        const s = ser(wrap(`<rect width="1" height="1" ${a}="${v}"/>`))!;
        expect(s, `${a}=${v}`).not.toContain('evil');
        expect(s, `${a}=${v}`).not.toMatch(new RegExp(`${a}=`));
      }
      const s = ser(wrap(`<rect width="1" height="1" style="fill:${v}"/>`))!;
      expect(s, `style ${v}`).not.toContain('evil');
      expect(s, `style ${v}`).not.toContain('style=');
    }
  });

  it('keeps local url(#id) refs', () => {
    const r = run(wrap('<defs><clipPath id="c"/><mask id="m"/><filter id="f"/></defs><rect width="1" height="1" fill="url(#c)" clip-path="url(#c)" mask="url( #m )" filter="url(&quot;#f&quot;)" style="fill:url(#c);stroke:#000;opacity:0.5"/>'))!;
    const rect = r.node.getElementsByTagName('rect')[0];
    expect(rect.getAttribute('clip-path')).toBe('url(#c)');
    expect(rect.getAttribute('mask')).toBe('url( #m )');
    expect(rect.getAttribute('filter')).toBe('url("#f")');
    expect(rect.getAttribute('style')).toBe('fill:url(#c);stroke:#000;opacity:0.5');
    expect(r.report.removedAttributes).toBe(0);
  });

  it('drops dangerous style content', () => {
    const bad = [
      '@import url(http://evil/x.css)',
      '@IMPORT "http://evil/x.css"',
      'width:expression(alert(1))',
      'EXPRESSION(alert(1))',
      'background:javascript:alert(1)',
      'behavior:url(http://evil/x.htc)',
      '-moz-binding:url(http://evil/x.xml#b)',
      'fill:\\75 rl(http://evil/x)',
      'fill:u\\rl(http://evil/x)',
      'fill:red;/*x*/@import "http://evil/x"',
    ];
    for (const v of bad) {
      const s = ser(wrap(`<rect width="1" height="1" style="${v.replace(/"/g, '&quot;')}"/>`))!;
      expect(s, v).not.toContain('style=');
      expect(s, v).not.toContain('evil');
    }
  });

  it('keeps harmless style', () => {
    const r = run(wrap('<text style="font-family:&apos;Noto Sans KR&apos;,sans-serif;font-size:12px">가</text>'))!;
    expect(r.node.getElementsByTagName('text')[0].getAttribute('style')).toContain('Noto Sans KR');
  });

  it('drops animation / href-setting attributes on allowed elements', () => {
    const s = ser(wrap('<rect width="1" height="1" begin="0s" attributeName="href" to="javascript:1" by="1" from="2"/>'))!;
    expect(s).not.toContain('javascript');
    expect(s).not.toContain('attributeName');
  });
});

describe('sanitizeSvg: 파싱', () => {
  it('rejects_malformed_xml', () => {
    expect(run('<svg xmlns="http://www.w3.org/2000/svg"><g></svg>')).toBeNull();
    expect(run('')).toBeNull();
    expect(run('not xml at all')).toBeNull();
    expect(run('<svg xmlns="http://www.w3.org/2000/svg"><rect width=1/></svg>')).toBeNull();
  });
  it('rejects non-svg roots', () => {
    expect(run('<html xmlns="http://www.w3.org/1999/xhtml"><body><script>alert(1)</script></body></html>')).toBeNull();
    expect(run('<svg><rect/></svg>')).toBeNull(); // SVG 이름공간 없음
    expect(run('<svg xmlns="http://evil.example/ns"><rect/></svg>')).toBeNull();
  });

  it('drops_doctype_entities', () => {
    const xxe = `<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x "펼쳐짐"><!ENTITY xxe SYSTEM "file:///etc/passwd">]><svg ${NS}><text>&x;&xxe;</text></svg>`;
    const r = run(xxe);
    if (r) {
      expect(r.node.textContent).not.toContain('펼쳐짐');
      expect(r.node.textContent).not.toContain('root:');
    }
    // 이 구현은 DOCTYPE이 있으면 거절한다.
    expect(r).toBeNull();
    expect(run(`<!doctype svg><svg ${NS}/>`)).toBeNull();
    expect(run(`<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg ${NS}/>`)).toBeNull();
  });

  it('billion laughs does not expand', () => {
    const laugh = `<!DOCTYPE svg [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">]><svg ${NS}><text>&c;</text></svg>`;
    expect(run(laugh)).toBeNull();
  });

  it('drops processing instructions and comments', () => {
    const s = ser(wrap('<?xml-stylesheet href="http://evil/x.css"?><!-- <script>x</script> --><text>a</text>'))!;
    expect(s).not.toContain('evil');
    expect(s).not.toContain('<!--');
    expect(s).not.toContain('<?');
  });

  it('returns a node owned by the given document', () => {
    const d = document.implementation.createHTMLDocument('x');
    const r = sanitizeSvg(wrap('<text>a</text>'), d)!;
    expect(r.node.ownerDocument).toBe(d);
  });
});

describe('sanitizeSvg: 맨 바깥 svg는 칸을 벗어나지 못한다', () => {
  const ESCAPE = `<svg ${NS} viewBox="0 0 10 10" style="position:fixed;inset:0;z-index:2147483647;width:100vw;height:100vh" transform="scale(40)" class="screen"><text x="1" y="1">a</text></svg>`;

  it('drops_style_class_transform_on_root_svg', () => {
    const r = run(ESCAPE)!;
    expect(r.node.hasAttribute('style')).toBe(false);
    expect(r.node.hasAttribute('class')).toBe(false);
    expect(r.node.hasAttribute('transform')).toBe(false);
    expect(r.node.getAttribute('viewBox')).toBe('0 0 10 10');
    expect(r.report.removedAttributes).toBe(3);
    expect(r.node.textContent).toBe('a');
  });

  it('root_svg_keeps_only_viewBox_size_and_aspect', () => {
    const r = run(
      `<svg ${NS} width="10" height="20" viewBox="0 0 10 20" preserveAspectRatio="xMidYMid meet" id="x" overflow="visible" opacity=".5" filter="url(#f)" data-rhwp-a="1"><text>a</text></svg>`,
    )!;
    expect(r.node.getAttributeNames().sort()).toEqual(['height', 'preserveAspectRatio', 'viewBox', 'width']);
    expect(r.report.removedAttributes).toBe(5);
  });

  it('nested_svg_keeps_current_rules', () => {
    const r = run(wrap('<svg x="1" y="1" width="5" height="5" viewBox="0 0 5 5" style="fill:red" class="n"><rect width="1" height="1"/></svg>'))!;
    const inner = r.node.getElementsByTagName('svg')[0];
    expect(inner.getAttribute('style')).toBe('fill:red');
    expect(inner.getAttribute('class')).toBe('n');
  });
});

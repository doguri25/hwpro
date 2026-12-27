// 종이 위에 뜨는 것은 모두 `data-floats`를 단다. AI로 나갈 문단을 그것이 가리면 Enter 한 번으로 보내지 않는데(`AiPaint`), 하나라도 빠지면
// 가려진 글이 나간다. 뜨는 것은 유리(`glass`)로 그리므로 소스에서 유리인 태그를 모두 찾아 본다.
import { expect, test } from 'vitest';

const files = import.meta.glob('/src/{App,lib/**/*}.svelte', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

/** 문서가 열려 있지 않을 때만 뜬다. */
const NO_DOC = ['/src/lib/chrome/Welcome.svelte'];

/** `at`에서 시작하는 여는 태그 하나. 따옴표와 중괄호 안의 `>`는 끝이 아니다. */
function tagAt(src: string, at: number): string {
  let depth = 0;
  let quote = '';
  for (let i = at; i < src.length; i++) {
    const c = src[i];
    if (quote) quote = c === quote ? '' : quote;
    else if (c === '{') depth++;
    else if (c === '}') depth--;
    else if (depth === 0 && c === '"') quote = c;
    else if (depth === 0 && c === '>') return src.slice(at, i + 1);
  }
  return '';
}

test('유리로 그리는 것은 모두 표시를 단다', () => {
  const tags = Object.entries(files)
    .filter(([path]) => !NO_DOC.includes(path))
    .flatMap(([path, src]) => {
      const html = src.replace(/<script[\s\S]*?<\/script>|<style[\s\S]*?<\/style>|<!--[\s\S]*?-->/g, '');
      return [...html.matchAll(/<[a-z]/g)].map((m) => ({ path, tag: tagAt(html, m.index) }));
    })
    .filter(({ tag }) => /\sclass="[^"]*\bglass\b/.test(tag));
  expect(tags.length).toBeGreaterThan(25);
  expect(tags.filter(({ tag }) => !/\sdata-floats[\s=>]/.test(tag)).map(({ path, tag }) => `${path}: ${tag.slice(0, 80)}`)).toEqual([]);
});

test('유리가 아닌 채 뜨는 것도 표시를 단다: 입력 막대, 끝내기 카드', () => {
  for (const name of ['InputBar', 'ExitCard']) expect(files[`/src/lib/chrome/${name}.svelte`], name).toMatch(/<div[^>]*\sdata-floats/);
});

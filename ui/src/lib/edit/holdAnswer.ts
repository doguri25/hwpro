// 시험 전용: 가짜 백엔드의 답 하나를 붙든다(시간에 기대지 않고 "묻는 사이"를 만든다).
import type { FakeBackend } from '../backend.fake';

/**
 * 지금부터 `name`을 `nth`번째로 부른 답을 붙든다. 일은 핵심부처럼 바로 하고 답만 늦는다. `asked`는 그것을 부르면 풀리고 `free`를 부르면
 * 답한다. `fault`가 있으면 일을 하지 않고 그것으로 거절한다.
 */
export function holdAnswer(fake: FakeBackend, name: 'docEdit' | 'docCompose' | 'docText' | 'tables', nth = 1, fault?: Error): { asked: Promise<void>; free: () => void } {
  const [asked, freed] = [Promise.withResolvers<void>(), Promise.withResolvers<void>()];
  const real = (fake[name] as (...a: unknown[]) => Promise<unknown>).bind(fake);
  let n = 0;
  const put = async (...a: unknown[]) => {
    if (++n !== nth) return real(...a);
    const answer = fault ? Promise.reject(fault) : real(...a);
    asked.resolve();
    await Promise.allSettled([answer, freed.promise]);
    return answer;
  };
  Object.assign(fake, { [name]: put });
  return { asked: asked.promise, free: freed.resolve };
}

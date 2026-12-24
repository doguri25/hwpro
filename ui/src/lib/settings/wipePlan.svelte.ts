// 지울 것의 셈(`wipe_plan`) 하나를 "이 컴퓨터에 두는 것"과 "모두 제거"가 함께 본다. 같은 때의 물음은 한 번만 간다.
import type { AppBackend, WipePlan } from '../backend';
import { dataVersion } from './dataChanged.svelte';

class PlanState {
  /** 마지막으로 읽은 셈. 아직 읽지 못했으면 null. */
  plan = $state.raw<WipePlan | null>(null);
  private turn = 0;
  private running: { version: number; answer: Promise<boolean> } | null = null;
  /** 마지막으로 끝난 가장 새 셈이 읽혔는가. */
  private last = false;

  constructor(private backend: AppBackend) {}

  /** 다시 센다. 늦게 온 옛 답은 버리고 가장 새 물음의 답을 기다린다. 읽지 못하면 false(읽어 둔 것은 그대로). */
  load(): Promise<boolean> {
    const version = dataVersion();
    if (this.running?.version === version) return this.running.answer;
    const mine = ++this.turn;
    const done = (plan: WipePlan | null): boolean | Promise<boolean> => {
      // 옛 답은 버리고 새 물음의 것을 따른다(이미 끝났으면 그 결과).
      if (mine !== this.turn) return this.running?.answer ?? this.last;
      this.running = null;
      if (plan) this.plan = plan;
      return (this.last = plan !== null);
    };
    const answer = this.backend.wipePlan().then(done, () => done(null));
    this.running = { version, answer };
    return answer;
  }
}

const states = new WeakMap<AppBackend, PlanState>();

/** 백엔드 하나에 셈 하나. */
export function planOf(backend: AppBackend): PlanState {
  let state = states.get(backend);
  if (!state) states.set(backend, (state = new PlanState(backend)));
  return state;
}

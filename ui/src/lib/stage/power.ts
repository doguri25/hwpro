// 배터리로 쓰면 빛 무대를 낮추는 규칙. 전원 상태는 핵심부가 읽어 준다(`app_power`).
import type { Power } from '../protocol';
import type { EffectsLevel } from '../theme/theme';
import type { LightLevel } from './effects';

/**
 * 빛 무대가 지금 단계 `current`에서 옮겨 갈 단계. 배터리면 "전체"도 "잔잔"까지만 간다(모름은 낮추지 않는다).
 * 느려서 멈춘 장(`still`)은 전원이 바뀌었다고(`by: 'power'`) 되살리지 않는다. 사용자가 "전체"를 고르면 되살린다.
 */
export function nextLevel(current: LightLevel, effects: EffectsLevel, power: Power, by: 'user' | 'power'): LightLevel {
  const to = effects === 'full' && power !== 'battery' ? 'full' : 'calm';
  return current === 'still' && (to === 'calm' || by === 'power') ? 'still' : to;
}

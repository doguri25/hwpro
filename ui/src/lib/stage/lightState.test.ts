import { describe, expect, test } from 'vitest';
import { themeKeys, tokens } from '../theme/theme';
import {
  BUSY_OFF_MS, SAVE_MS, addSave, busyAt, glideLevel, justSaved, lightState, noSignals, recAt, saveAt, sceneUniforms, setBusy, setRec,
  type LightInput, type Signals,
} from './lightState';

const at = (over: Partial<LightInput> = {}) => lightState({ theme: 'aurora', t: 0, now: 0, signals: noSignals(), calm: 0, ...over });

describe('첫 장과 움직임', () => {
  test.each(themeKeys)('%s: 시간이 0이면 토큰의 멈춘 그림과 같은 자리다', (theme) => {
    const k = tokens[theme];
    const u = at({ theme });
    k.lights.forEach(([x, y, w, h, , blur], i) => {
      const [cx, cy, ix, iy] = u.uL.slice(i * 4, i * 4 + 4);
      expect([cx, cy]).toEqual([x + w / 2, y + h / 2]);
      expect(1 / ix).toBeCloseTo(w / 2 + blur);
      expect(1 / iy).toBeCloseTo(h / 2 + blur);
    });
    if (k.curtains) expect(u.uCx).toEqual(k.curtains.xs);
    k.ribbons.forEach((r, i) => expect(u.uR.slice(i * 4, i * 4 + 4)).toEqual([r.cx, r.cy, r.h / 2, r.op]));
    expect(u.uG.slice(0, 2)).toEqual([450, 790]);
    expect(u.uY.slice(0, 4)).toEqual([240, 625, 35, k.rayOp[0]]);
    // 색 돌리기·가장자리 물결·신호는 모두 꺼져 있다.
    expect(u.uFlow).toEqual([0, 0, 0, 0]);
    expect([u.uWarp[0], u.uWarp[3]]).toEqual([0, 0]);
    expect([u.uPulse[3], u.uFocus[2], u.uVoice[0], u.uVoice[1]]).toEqual([0, 0, 0, 0]);
  });

  test('셰이더 배열의 길이가 늘 같다(테마마다 빛·띠 수가 달라도)', () => {
    for (const theme of themeKeys) {
      const s = sceneUniforms(theme);
      const u = at({ theme, t: 12 });
      expect([s.uLc.length, s.uLs.length, s.uCc.length, s.uGc.length, s.uRc.length, s.uRs.length, s.uTint.length, s.uWave.length]).toEqual([20, 5, 20, 8, 15, 2, 9, 9]);
      expect([u.uL.length, u.uCx.length, u.uG.length, u.uR.length, u.uY.length]).toEqual([20, 5, 8, 8, 8]);
      for (const v of [...Object.values(s), ...Object.values(u)]) expect(v.every(Number.isFinite)).toBe(true);
    }
  });

  test('빛은 천천히 움직인다: 0.1초에 2px 아래, 며칠 뒤에도 자리를 벗어나거나 튀지 않는다', () => {
    for (const theme of themeKeys) {
      const n = tokens[theme].lights.length;
      for (const from of [0, 100, 3 * 86_400]) {
        for (let t = from; t < from + 80; t += 0.1) {
          const [a, b, zero] = [at({ theme, t }), at({ theme, t: t + 0.1 }), at({ theme })];
          for (let i = 0; i < n; i++) {
            expect(Math.hypot(b.uL[i * 4] - a.uL[i * 4], b.uL[i * 4 + 1] - a.uL[i * 4 + 1])).toBeLessThan(2);
            expect(Math.hypot(a.uL[i * 4] - zero.uL[i * 4], a.uL[i * 4 + 1] - zero.uL[i * 4 + 1])).toBeLessThan(110);
          }
        }
      }
    }
  });

  test('잔잔에서는 앞의 세 덩어리만 움직이고 장막·일렁임이 멎는다', () => {
    const [u, zero] = [at({ theme: 'holo', t: 9, calm: 1 }), at({ theme: 'holo' })];
    expect(u.uL[0]).not.toBe(zero.uL[0]);
    expect(u.uL.slice(12)).toEqual(zero.uL.slice(12));
    expect(at({ t: 9, calm: 1 }).uCx).toEqual(tokens.aurora.curtains!.xs);
    expect([u.uWarp[0], u.uWarp[3]]).toEqual([0, 0]);
  });
});

describe('저장 신호', () => {
  test('저장됨으로 바뀐 순간만: 처음 연 문서, 탭 바꿈, 그대로인 저장됨은 아니다', () => {
    const d = (docId: string | null, saved: boolean) => ({ docId, saved });
    expect(justSaved(null, d('a', true))).toBe(false);
    expect(justSaved(d('a', false), d('a', true))).toBe(true);
    expect(justSaved(d('a', true), d('a', true))).toBe(false);
    expect(justSaved(d('a', false), d('b', true))).toBe(false);
    expect(justSaved(d(null, false), d(null, true))).toBe(false);
  });

  test('0.9초 동안 알약 자리에서 퍼지고 사라진다', () => {
    const s = addSave(noSignals(), 210, 46, 1000);
    expect(saveAt(s, 1000).power).toBe(0);
    let r = 0;
    for (let ms = 100; ms < SAVE_MS; ms += 100) {
      const v = saveAt(s, 1000 + ms);
      expect(v.radius).toBeGreaterThan(r);
      expect(v.power).toBeGreaterThan(0);
      r = v.radius;
    }
    expect(saveAt(s, 1000 + SAVE_MS).power).toBe(0);
    expect(saveAt(s, 9_999_999).power).toBe(0);
    expect(at({ now: 1300, signals: s }).uPulse.slice(0, 2)).toEqual([210, 46]);
  });

  test('퍼지는 중에 또 저장되면 앞 물결을 잇고, 끝난 뒤면 새로 낸다', () => {
    const s = addSave(noSignals(), 210, 46, 1000);
    expect(addSave(s, 500, 46, 1500)).toBe(s);
    expect(addSave(s, 500, 46, 1000 + SAVE_MS).save).toEqual({ at: 1000 + SAVE_MS, x: 500, y: 46 });
  });
});

describe('AI 처리·녹음 신호', () => {
  test('AI: 모였다가 끝나면 0.6초에 풀린다', () => {
    let s = setBusy(noSignals(), true, 1000);
    expect(busyAt(s, 1000)).toBe(0);
    expect(busyAt(s, 2000)).toBe(1);
    // 몇 분이 걸려도 모인 채다.
    expect(busyAt(s, 300_000)).toBe(1);
    s = setBusy(s, false, 300_000);
    expect(busyAt(s, 300_000 + BUSY_OFF_MS / 2)).toBeCloseTo(0.5);
    expect(busyAt(s, 300_000 + BUSY_OFF_MS)).toBe(0);
    // 빛 덩어리가 막대(720, 834) 쪽으로 온다.
    const far = (sig: Signals) => {
      const u = at({ now: 2000, signals: sig });
      return Math.hypot(u.uL[0] - 720, u.uL[1] - 834);
    };
    expect(far(setBusy(noSignals(), true, 1000))).toBeLessThan(far(noSignals()) * 0.7);
  });

  test('풀리는 중에 다시 켜도 세기가 튀지 않고, 같은 상태를 또 알려도 그대로다', () => {
    let s = setBusy(noSignals(), true, 0);
    s = setBusy(s, false, 1000);
    const mid = busyAt(s, 1300);
    expect(setBusy(s, false, 1300)).toBe(s);
    s = setBusy(s, true, 1300);
    expect(busyAt(s, 1300)).toBeCloseTo(mid);
    expect(busyAt(s, 1316)).toBeGreaterThanOrEqual(mid);
    expect(busyAt(s, 3000)).toBe(1);
  });

  test('시계가 뒤로 가도 값은 0과 1 사이다', () => {
    const s = addSave(setRec(setBusy(noSignals(), true, 5000), true, 5000), 1, 1, 5000);
    for (const now of [-1e9, 0, 4999, 5000, 5300, 1e12]) {
      for (const v of [busyAt(s, now), recAt(s, now), saveAt(s, now).power]) {
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThanOrEqual(1);
      }
    }
    // 시계가 뒤로 간 뒤의 저장도 새 물결이 된다.
    expect(addSave(s, 2, 2, 100).save).toEqual({ at: 100, x: 2, y: 2 });
  });

  test('셋이 겹쳐도 저마다 자기 몫만 바꾼다', () => {
    let s = setBusy(noSignals(), true, 0);
    s = setRec(s, true, 0);
    s = { ...addSave(s, 210, 46, 2000), level: 0.8 };
    const u = at({ now: 2400, signals: s });
    expect(u.uFocus[2]).toBe(1);
    expect([u.uVoice[0], u.uVoice[1]]).toEqual([1, 0.8]);
    expect(u.uPulse[3]).toBeGreaterThan(0);
    // 녹음이 끝나면 크기가 남아 있어도 일렁임이 0이 된다.
    expect(at({ now: 9000, signals: setRec(s, false, 3000) }).uVoice.slice(0, 2)).toEqual([0, 0]);
  });

  test('목소리 크기: 빠르게 커지고 천천히 작아지며 넘치지 않는다', () => {
    const up = glideLevel(0, 1, 50);
    const down = 1 - glideLevel(1, 0, 50);
    expect(up).toBeGreaterThan(0.4);
    expect(down).toBeLessThan(0.25);
    expect(glideLevel(0.2, 5, 1e6)).toBe(1);
    expect(glideLevel(0.2, NaN, 1e6)).toBeCloseTo(0);
    expect(glideLevel(0.4, 1, -100)).toBe(0.4);
  });
});

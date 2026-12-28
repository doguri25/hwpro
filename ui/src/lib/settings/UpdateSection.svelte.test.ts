import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { parseCommand, updateCommandItem } from '../chrome/commands';
import { runFeature, type FeatureCtx } from '../features/barCommands';
import { UpdateSession, type InstallDeps } from '../update/updateSession.svelte';
import { relocateErrorText, UPDATE_TEXT, updateErrorText } from '../update/updateText';
import { SETTINGS_SECTIONS } from './sections';
import UpdateSection from './UpdateSection.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settleUi(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

async function mountSection(backend = new FakeBackend(), deps: InstallDeps | null = null) {
  const session = new UpdateSession(backend, 100_000);
  session.deps = deps;
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(UpdateSection, { target, props: { session } });
  cleanup.push(() => {
    session.dispose();
    void unmount(comp);
  });
  await settleUi();
  const q = (id: string) => target.querySelector(`[data-testid="update-${id}"]`);
  const button = (label: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label)!;
  const toggle = () => target.querySelector<HTMLButtonElement>('[role="switch"]')!;
  return { backend, session, target, q, button, toggle };
}

describe('설정의 업데이트 구역', () => {
  test('지금 버전, 나가는 것 한 줄, 켬·끔', async () => {
    const { backend, target, q, toggle } = await mountSection();
    expect(q('version')?.textContent).toBe('지금 버전 0.1.0-demo.3');
    expect(q('checked')?.textContent).toBe(UPDATE_TEXT.never);
    expect(target.textContent).toContain('켤 때와 그 뒤 세 시간마다 GitHub에서 새 버전 목록을 읽습니다. 문서나 사용자 정보는 보내지 않습니다.');
    expect(toggle().getAttribute('aria-checked')).toBe('true');
    toggle().click();
    await settleUi();
    expect(toggle().getAttribute('aria-checked')).toBe('false');
    expect(backend.calls.filter((c) => c.name === 'update_auto').map((c) => c.args)).toEqual([{ on: false }]);
  });

  test.each([
    ['최신', { phase: 'idle' as const, error: null }, UPDATE_TEXT.latest],
    ['새 버전', { phase: 'ready' as const, latest: '0.1.0-demo.4', notes: ['고침 하나'] }, '새 버전 0.1.0-demo.4 받기를 마쳤습니다.'],
    ['실패', { phase: 'idle' as const, error: 'UPDATE_OFFLINE' as const }, updateErrorText('UPDATE_OFFLINE')],
  ])('지금 확인: %s', async (_name, found, want) => {
    const backend = new FakeBackend();
    backend.updateFound = found;
    const { q, button } = await mountSection(backend);
    button(UPDATE_TEXT.check).click();
    await settleUi();
    expect(q('result')?.textContent).toBe(want);
    expect(q('checked')?.textContent).toContain('마지막 확인');
    if (found.phase === 'ready') expect(q('notes')?.textContent).toContain('고침 하나');
  });

  test('저절로 확인하다 난 실패는 말하지 않고, 받는 중은 %를 보인다', async () => {
    const backend = new FakeBackend();
    backend.update = { ...backend.update, error: 'UPDATE_OFFLINE', checkedAt: 1 };
    const { q } = await mountSection(backend);
    expect(q('result')?.textContent).toBe('');
    backend.update = { ...backend.update, phase: 'downloading', received: 250, bytes: 1000, error: null };
    const again = await mountSection(backend);
    expect(again.target.querySelector('[data-testid="update-result"]')?.textContent).toBe('받는 중 25%');
  });

  test('off면 한 줄만', async () => {
    const backend = new FakeBackend();
    backend.update = { ...backend.update, phase: 'off' };
    const { target } = await mountSection(backend);
    expect(target.textContent?.trim()).toBe('이 판은 자동 업데이트를 받지 않습니다.');
    expect(target.querySelectorAll('button')).toHaveLength(0);
  });

  test('/업데이트는 설정 섬을 열고 구역에 초점을 둔다', async () => {
    const cmd = parseCommand('/업데이트');
    expect(cmd).toEqual({ kind: 'update', arg: '' });
    expect(updateCommandItem().name).toBe('업데이트');
    expect(SETTINGS_SECTIONS.map((s) => s.id)).toEqual(['look', 'key', 'model', 'words', 'memo', 'update', 'defaults', 'storage', 'wipe', 'licenses']);
    const section = document.createElement('div');
    section.tabIndex = -1;
    section.dataset.testid = 'update-section';
    let opened = 0;
    const layer = { openSettings: () => void (opened++, document.body.append(section)) };
    const done = await runFeature(cmd as { kind: 'update'; arg: string }, { layer } as unknown as FeatureCtx);
    expect(done).toBe(true);
    expect(opened).toBe(1);
    expect(document.activeElement).toBe(section);
  });
});

describe('설정의 업데이트 구역: 이번 판에서 바뀐 것', () => {
  test('새 판이 없으면 바뀐 것을 보인다', async () => {
    const backend = new FakeBackend();
    backend.update = { ...backend.update, arrived: { notes: ['고침 하나', '고침 둘'] } };
    const { target, q } = await mountSection(backend);
    expect(target.textContent).toContain('이번 판에서 바뀐 것');
    expect(q('notes')?.querySelectorAll('li')).toHaveLength(2);
  });

  test('새 판이 있으면 새 판의 것만', async () => {
    const backend = new FakeBackend();
    backend.update = { ...backend.update, phase: 'ready', latest: '0.1.0-demo.4', notes: ['새것'], arrived: { notes: ['지난 것'] } };
    const { target } = await mountSection(backend);
    expect(target.textContent).toContain('0.1.0-demo.4에서 바뀐 것');
    expect(target.textContent).not.toContain('이번 판에서 바뀐 것');
    expect(target.textContent).not.toContain('지난 것');
  });
});

describe('설정의 업데이트 구역: 깔 수 없는 자리', () => {
  function deps(log: string[], blocked = false): InstallDeps {
    return {
      settle: async () => (log.push('settle'), true),
      restart: async () => void log.push('restart'),
      blocked: () => blocked,
      say: (m) => void log.push(`say:${m}`),
    };
  }
  function misplaced(): FakeBackend {
    const backend = new FakeBackend();
    backend.update = { ...backend.update, misplaced: true };
    return backend;
  }

  test('까닭 한 줄과 옮기는 단추, 누르면 알약과 같은 길', async () => {
    const log: string[] = [];
    const { backend, q, button } = await mountSection(misplaced(), deps(log));
    expect(q('misplaced')?.textContent).toBe('지금 자리에서는 새 버전을 깔 수 없습니다.');
    button('응용 프로그램으로 옮기고 다시 켜기').click();
    await settleUi();
    expect(log).toEqual(['settle', 'restart']);
    expect(backend.calls.filter((c) => c.name === 'update_relocate')).toHaveLength(1);
  });

  test('실패한 까닭은 이 구역 안에 보인다', async () => {
    const log: string[] = [];
    const backend = misplaced();
    backend.failNextUpdateRelocate('UPDATE_MOVE_DENIED');
    const { q, button } = await mountSection(backend, deps(log));
    button(UPDATE_TEXT.relocate).click();
    await settleUi();
    expect(q('note')?.textContent).toBe(relocateErrorText('UPDATE_MOVE_DENIED'));
    expect(log).toEqual(['settle']);
  });

  test('녹음 중에는 누를 수 없고, 제자리의 앱에는 보이지 않는다', async () => {
    const { q, button } = await mountSection(misplaced(), deps([], true));
    expect(button(UPDATE_TEXT.relocateRecording).disabled).toBe(true);
    expect(q('misplaced')).not.toBeNull();
    const here = await mountSection();
    expect(here.q('misplaced')).toBeNull();
    expect(here.target.textContent).not.toContain('응용 프로그램');
  });
});

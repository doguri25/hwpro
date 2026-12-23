import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { UpdatePhase } from '../protocol';
import { UpdateSession } from '../update/updateSession.svelte';
import { arrivedText, installingText, relocateErrorText, UPDATE_TEXT, updateErrorText } from '../update/updateText';
import UpdatePill from './UpdatePill.svelte';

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

async function mountPill(phase: UpdatePhase, opts: { recording?: boolean; settle?: () => Promise<boolean>; restart?: () => Promise<void>; arrived?: boolean; misplaced?: boolean } = {}) {
  const backend = new FakeBackend();
  backend.update = { ...backend.update, phase, latest: '0.1.0-demo.4', arrived: opts.arrived ? { notes: ['고침 하나'] } : null, misplaced: !!opts.misplaced };
  const session = new UpdateSession(backend, 100_000);
  await session.refresh();
  const log: string[] = [];
  const target = document.createElement('div');
  document.body.append(target);
  const install = backend.updateInstall.bind(backend);
  backend.updateInstall = async () => {
    log.push('install');
    return install();
  };
  const relocate = backend.updateRelocate.bind(backend);
  backend.updateRelocate = async () => {
    log.push('relocate');
    return relocate();
  };
  const comp = mount(UpdatePill, {
    target,
    props: {
      session,
      recording: opts.recording,
      settle: opts.settle ?? (async () => (log.push('settle'), true)),
      restart: opts.restart ?? (async () => void log.push('restart')),
      say: (m: string) => log.push(`say:${m}`),
      onnotes: () => void log.push('notes'),
      onfocusreturn: () => void log.push('focus'),
    },
  });
  cleanup.push(() => {
    session.dispose();
    void unmount(comp);
  });
  await settleUi();
  const pill = () => target.querySelector<HTMLElement>('[data-testid="update-pill"]');
  const main = () => pill()!.querySelector<HTMLButtonElement>('.main')!;
  const live = () => target.querySelector('[data-testid="update-live"]')!.textContent;
  return { backend, session, log, target, pill, main, live };
}

describe('새 버전 알약', () => {
  test.each(['off', 'idle', 'checking', 'downloading'] as const)('%s에서는 뜨지 않는다', async (phase) => {
    const { pill, live } = await mountPill(phase);
    expect(pill()).toBeNull();
    expect(live()).toBe('');
  });

  test('준비되면 초점을 뺏지 않고 뜨고, 낭독기에 status로 알린다', async () => {
    const { main, live } = await mountPill('ready');
    expect(main().textContent?.trim()).toBe('새 버전 준비됨 · 다시 켜기');
    expect(live()).toBe(UPDATE_TEXT.ready);
    expect(document.activeElement).toBe(document.body);
  });

  test('누르면 마무리 → 설치 → 다시 켜기, 두 번 눌러도 한 번만', async () => {
    let release!: (done: boolean) => void;
    const gate = new Promise<boolean>((r) => (release = r));
    let settled = 0;
    const m = await mountPill('ready', {
      settle: async () => {
        settled++;
        m.log.push('settle');
        return gate;
      },
    });
    m.main().click();
    m.main().click();
    await settleUi();
    expect(m.main().textContent?.trim()).toBe(UPDATE_TEXT.settling);
    expect(m.main().getAttribute('aria-disabled')).toBe('true');
    expect(installingText(false)).toContain('암호를 물으면');
    expect(installingText(true)).not.toContain('암호');
    expect(m.log).toEqual(['settle']);
    release(true);
    await settleUi();
    expect(m.log).toEqual(['settle', 'install', 'restart']);
    expect(settled).toBe(1);
  });

  test('깐 뒤에 다시 누르면 다시 켜기만 한다', async () => {
    const { main, log } = await mountPill('installed');
    main().click();
    await settleUi();
    expect(log).toEqual(['settle', 'restart']);
  });

  test('실패하면 알림 한 줄, 알약은 남는다', async () => {
    const { backend, main, log } = await mountPill('ready');
    backend.failNextUpdateInstall('UPDATE_MOVE_APP');
    main().click();
    await settleUi();
    expect(log).toEqual(['settle', 'install', `say:${updateErrorText('UPDATE_MOVE_APP')}`]);
    expect(main().textContent?.trim()).toBe(UPDATE_TEXT.ready);
  });

  test('암호 창을 닫으면 말없이 ready로', async () => {
    const { backend, main, log } = await mountPill('ready');
    backend.failNextUpdateInstall('UPDATE_CANCELLED');
    main().click();
    await settleUi();
    expect(log).toEqual(['settle', 'install']);
    expect(main().textContent?.trim()).toBe(UPDATE_TEXT.ready);
  });

  test('마무리가 실패하면 깔지 않는다', async () => {
    const { main, log } = await mountPill('ready', { settle: async () => Promise.reject(new Error('x')) });
    main().click();
    await settleUi();
    expect(log).toEqual([`say:${updateErrorText('UPDATE_FAILED')}`]);
  });

  test('녹음 중에는 누를 수 없고 까닭을 말한다', async () => {
    const { main, log } = await mountPill('ready', { recording: true });
    expect(main().getAttribute('aria-disabled')).toBe('true');
    expect(main().textContent).toContain('녹음이 끝나면');
    main().click();
    await settleUi();
    expect(log).toEqual([]);
  });

  test('닫으면 이번 실행 동안 숨고, 지금 확인을 누르면 다시 보인다', async () => {
    const { session, backend, pill } = await mountPill('ready');
    pill()!.querySelector<HTMLButtonElement>('.close')!.click();
    await settleUi();
    expect(pill()).toBeNull();
    await session.refresh();
    await settleUi();
    expect(pill()).toBeNull();
    backend.updateFound = { phase: 'ready' };
    await session.check();
    await settleUi();
    expect(pill()).not.toBeNull();
  });

  test('저절로 확인하다 난 실패는 조용하다', async () => {
    const { session, backend, pill, live, log } = await mountPill('idle');
    session.apply({ ...backend.update, error: 'UPDATE_OFFLINE' });
    await settleUi();
    expect(pill()).toBeNull();
    expect(live()).toBe('');
    expect(log).toEqual([]);
  });
});

describe('새 버전으로 바뀌었다는 알약', () => {
  const text = '0.1.0-demo.3으로 바뀌었습니다 · 바뀐 것 보기';

  test.each([
    ['0.1.0-demo.0', '으로'], ['0.1.0-demo.1', '로'], ['0.1.0-demo.2', '로'], ['0.1.0-demo.3', '으로'], ['0.1.0-demo.4', '로'],
    ['0.1.0-demo.5', '로'], ['0.1.0-demo.6', '으로'], ['0.1.0-demo.7', '로'], ['0.1.0-demo.8', '로'], ['0.1.0-demo.9', '로'],
    ['0.1.0-demo.10', '으로'], ['1.2.0', '으로'],
  ])('조사는 끝 숫자를 읽는 대로: %s%s', (version, ro) => {
    expect(arrivedText(version)).toBe(`${version}${ro} 바뀌었습니다 · 바뀐 것 보기`);
  });

  test('새 판 알약이 없으면 같은 자리에 뜨고, 초점을 뺏지 않고, 낭독기에 알린다', async () => {
    const { main, live } = await mountPill('idle', { arrived: true });
    expect(main().textContent?.trim()).toBe(text);
    expect(live()).toBe(text);
    expect(document.activeElement).toBe(document.body);
  });

  test.each(['ready', 'installed', 'installing'] as const)('%s에서는 새 버전 알약이 먼저다', async (phase) => {
    const { pill, target, live } = await mountPill(phase, { arrived: true });
    expect(pill()?.textContent).not.toContain('바뀌었습니다');
    expect(target.querySelectorAll('[data-testid="update-pill"]')).toHaveLength(1);
    expect(live()).not.toContain('바뀌었습니다');
  });

  test('새 버전 알약을 닫아도 그 자리에 나타나지 않는다', async () => {
    const { pill } = await mountPill('ready', { arrived: true });
    pill()!.querySelector<HTMLButtonElement>('.close')!.click();
    await settleUi();
    expect(pill()).toBeNull();
  });

  test('누르면 바뀐 것을 열고 알약은 사라진다', async () => {
    const { main, pill, log, live, session } = await mountPill('idle', { arrived: true });
    main().click();
    await settleUi();
    expect(log).toEqual(['notes']);
    expect(pill()).toBeNull();
    expect(live()).toBe('');
    await session.refresh();
    await settleUi();
    expect(pill()).toBeNull();
  });

  test('닫기 단추로도 사라지고, 초점이 알약에 있었으면 종이로', async () => {
    const { pill, log } = await mountPill('idle', { arrived: true });
    const close = pill()!.querySelector<HTMLButtonElement>('.close')!;
    close.focus();
    close.click();
    await settleUi();
    expect(pill()).toBeNull();
    expect(log).toEqual(['focus']);
  });
});

describe('응용 프로그램으로 옮기는 알약', () => {
  test('켜자마자 뜨고, 초점을 뺏지 않고, 낭독기에 알린다', async () => {
    const { main, live } = await mountPill('idle', { misplaced: true });
    expect(main().textContent?.trim()).toBe('응용 프로그램으로 옮기고 다시 켜기');
    expect(live()).toBe(UPDATE_TEXT.relocate);
    expect(document.activeElement).toBe(document.body);
  });

  test('한 번 누르면 마무리 → 옮기기 → 다시 켜기, 두 번 눌러도 한 번만', async () => {
    let release!: (done: boolean) => void;
    const gate = new Promise<boolean>((r) => (release = r));
    const m = await mountPill('idle', { misplaced: true, settle: () => gate });
    m.main().click();
    m.main().click();
    await settleUi();
    expect(m.main().textContent?.trim()).toBe(UPDATE_TEXT.settling);
    expect(m.main().getAttribute('aria-disabled')).toBe('true');
    expect(m.pill()!.querySelector('.close')).toBeNull();
    expect(m.log).toEqual([]);
    release(true);
    await settleUi();
    expect(m.log).toEqual(['relocate', 'restart']);
  });

  test.each(['ready', 'installed', 'checking'] as const)('%s이거나 바뀐 것이 있어도 이것이 먼저이고, 닫으면 다른 알약으로 바뀌지 않는다', async (phase) => {
    const { pill, main, target, session } = await mountPill(phase, { misplaced: true, arrived: true });
    expect(target.querySelectorAll('[data-testid="update-pill"]')).toHaveLength(1);
    expect(main().textContent?.trim()).toBe(UPDATE_TEXT.relocate);
    const close = pill()!.querySelector<HTMLButtonElement>('.close')!;
    expect(close.getAttribute('aria-label')).toBe(UPDATE_TEXT.relocateDismiss);
    close.click();
    await settleUi();
    expect(pill()).toBeNull();
    await session.check();
    await settleUi();
    expect(main().textContent?.trim()).toBe(UPDATE_TEXT.relocate);
  });

  test('녹음 중에는 누를 수 없고 까닭을 말한다', async () => {
    const { main, log } = await mountPill('idle', { misplaced: true, recording: true });
    expect(main().getAttribute('aria-disabled')).toBe('true');
    expect(main().textContent).toContain('녹음이 끝나면');
    main().click();
    await settleUi();
    expect(log).toEqual([]);
  });

  test.each(['UPDATE_MOVE_DENIED', 'UPDATE_FAILED', 'UPDATE_BUSY'] as const)('%s: 까닭을 말하고 다시 켜지 않으며, 다시 누를 수 있다', async (code) => {
    const { backend, main, log } = await mountPill('idle', { misplaced: true });
    backend.failNextUpdateRelocate(code);
    main().click();
    await settleUi();
    expect(log).toEqual(['settle', 'relocate', `say:${relocateErrorText(code)}`]);
    main().click();
    await settleUi();
    expect(log.slice(3)).toEqual(['settle', 'relocate', 'restart']);
  });

  test('마무리가 실패하면 옮기지 않고, 다시 켜지 못하면 옮긴 자리를 알려 준다', async () => {
    const a = await mountPill('idle', { misplaced: true, settle: () => Promise.reject(new Error('x')) });
    a.main().click();
    await settleUi();
    expect(a.log).toEqual([`say:${relocateErrorText('UPDATE_FAILED')}`]);
    const b = await mountPill('idle', { misplaced: true, restart: () => Promise.reject(new Error('x')) });
    b.main().click();
    await settleUi();
    expect(b.log).toEqual(['settle', 'relocate', `say:${UPDATE_TEXT.relocatedNotRestarted}`]);
  });
});

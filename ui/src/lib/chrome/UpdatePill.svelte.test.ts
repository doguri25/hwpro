import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { UpdatePhase } from '../protocol';
import { UpdateSession } from '../update/updateSession.svelte';
import { installingText, UPDATE_TEXT, updateErrorText } from '../update/updateText';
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

async function mountPill(phase: UpdatePhase, opts: { recording?: boolean; settle?: () => Promise<void> } = {}) {
  const backend = new FakeBackend();
  backend.update = { ...backend.update, phase, latest: '0.1.0-demo.4' };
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
  const comp = mount(UpdatePill, {
    target,
    props: {
      session,
      recording: opts.recording,
      settle: opts.settle ?? (async () => void log.push('settle')),
      restart: async () => void log.push('restart'),
      say: (m: string) => log.push(`say:${m}`),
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
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let settled = 0;
    const m = await mountPill('ready', {
      settle: async () => {
        settled++;
        m.log.push('settle');
        await gate;
      },
    });
    m.main().click();
    m.main().click();
    await settleUi();
    expect(m.main().textContent?.trim()).toBe(installingText(false));
    expect(installingText(false)).toContain('암호를 물으면');
    expect(installingText(true)).not.toContain('암호');
    expect(m.log).toEqual(['settle']);
    release();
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

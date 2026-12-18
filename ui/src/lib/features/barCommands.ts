// 첫 바퀴 기능의 입구 하나(P0). 입력 막대의 기능 명령(`/pdf`·`/인쇄`·`/쪽`·`/설정`·`/모두제거`·`/녹음`·`/요약`·`/음성모델`)과
// 기능 글쇠(Mod+Shift+E·Mod+P·Mod+Alt+R)가 모두 `runFeature`로 온다. App은 이 함수만 부른다.
// 기능 과제는 아래 `switch`의 자기 갈래 하나만 채운다(인자 풀기도 거기서). 카드는 `FeatureLayer.svelte`에 얹고,
// 여는 함수를 `FeatureLayerApi`에 더한다.
import { tick } from 'svelte';
import type { KeyAction } from '../keys';
import type { AppBackend } from '../backend';
import { BackendError } from '../backend';
import { EXPORT_TEXT } from '../export/exportText';
import type { ExportDeps, Printer } from '../export/types';
import type { DocId, DocStatus } from '../protocol';
import type { FeatureCommand } from '../chrome/commands';
import { REC_TEXT } from '../rec/recText';
import type DocView from '../view/DocView.svelte';

export const FEATURE_TEXT = {
  notReady: '아직 준비 중입니다.',
} as const;

/** `/녹음`이 쓰는 녹음 세션의 몫(`RecSession`). */
export interface RecControl {
  readonly state: 'idle' | 'starting' | 'recording' | 'stopping' | 'done';
  start(docId: DocId): Promise<boolean>;
  stop(): Promise<boolean>;
}

/** `FeatureLayer.svelte`가 내보내는 함수들. 기능 과제가 자기 카드를 여는 함수를 여기와 그 파일에 함께 더한다. */
export interface FeatureLayerApi {
  openSettings(): void;
  closeSettings(): void;
  isSettingsOpen(): boolean;
  /** B4: PDF 카드(`/pdf`). */
  openPdf(deps: ExportDeps): void;
  /** B4: 인쇄 카드(`/인쇄`). 프린터 목록은 미리 받아 온 것. */
  openPrint(deps: ExportDeps, printers: readonly Printer[]): void;
}

/** `runFeature`가 받는 것. App이 부를 때마다 새로 만든다(지금 탭·보기가 바뀌므로). */
export interface FeatureCtx {
  /** 지금 탭. 문서가 없으면 null. `status.state === 'ready'`인지는 기능이 본다. */
  tab: { docId: DocId; name: string; status: DocStatus } | null;
  /** 핵심부 명령(기능 과제가 메서드를 더한다). */
  backend: AppBackend;
  /** 지금 문서 보기(DocView). 쪽 보기가 없으면 undefined. `/쪽`(B4)이 여기서 모두 보기를 부른다. */
  view: ReturnType<typeof DocView> | undefined;
  /** 카드 층. 그리기 전이면 undefined. */
  layer: FeatureLayerApi | undefined;
  /** Tauri 앱 안인가(브라우저 개발 서버면 false — 대화 상자·OS 기능이 없다). */
  inApp: boolean;
  isMac: boolean;
  /** 녹음 세션(E3a). 없으면 `/녹음`은 마치지 못한다. */
  rec?: RecControl;
  /** 가운데 아래 알림 한 줄. */
  say: (msg: string, ms?: number) => void;
  /** 초점을 종이로 돌린다. */
  focusDoc: () => void;
}

/** PDF·인쇄 카드가 쓸 것. 준비된 문서가 없으면 알림 한 줄을 내고 null. */
function exportDeps(ctx: FeatureCtx): ExportDeps | null {
  if (!ctx.tab || ctx.tab.status.state !== 'ready') {
    ctx.say(EXPORT_TEXT.noDoc);
    return null;
  }
  return { backend: ctx.backend, docId: ctx.tab.docId, name: ctx.tab.name, inApp: ctx.inApp, say: ctx.say };
}

/** 기능 글쇠를 기능 명령으로. 기능 글쇠가 아니면 null. */
export function keyFeature(a: KeyAction): FeatureCommand | null {
  if (a === 'pdf') return { kind: 'pdf', arg: '' };
  if (a === 'print') return { kind: 'print', arg: '' };
  if (a === 'record') return { kind: 'record', arg: '' };
  return null;
}

/**
 * 기능 명령 하나를 실행한다. 명령을 마쳐 막대를 비워도 되면 true, 아니면(아직 준비 중·인자 오류) false.
 * 아직 없는 기능은 "아직 준비 중입니다." 알림만 낸다.
 */
export async function runFeature(cmd: FeatureCommand, ctx: FeatureCtx): Promise<boolean> {
  switch (cmd.kind) {
    case 'settings':
      ctx.layer?.openSettings();
      return ctx.layer !== undefined;
    case 'wipe': {
      // A3: 설정 섬을 열고 "모두 제거" 구역에 초점을 둔다. 바로 지우지 않는다(구역에서 Enter 두 번).
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="wipe-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      section?.focus({ preventScroll: true });
      return true;
    }
    case 'pdf': {
      const deps = exportDeps(ctx);
      if (!deps || !ctx.layer) return false;
      ctx.layer.openPdf(deps);
      return true;
    }
    case 'print': {
      const deps = exportDeps(ctx);
      if (!deps || !ctx.layer) return false;
      let printers: Printer[];
      try {
        printers = (await ctx.backend.printList()).printers;
      } catch (e) {
        if (!(e instanceof BackendError) || e.code !== 'NO_PRINTER') throw e;
        // 프린터가 없으면 카드 대신 알림, 그리고 PDF 카드.
        ctx.say(EXPORT_TEXT.noPrinter, 5000);
        ctx.layer.openPdf(deps);
        return true;
      }
      ctx.layer.openPrint(deps, printers);
      return true;
    }
    case 'pages': // B4: 모두 보기
      if (!ctx.view) return false;
      await ctx.view.showAll();
      return true;
    case 'voiceModel': {
      // E2: 설정 섬을 열고 "음성 모델" 구역에 초점을 둔다(구역에서 Enter로 받는다).
      if (!ctx.layer) return false;
      ctx.layer.openSettings();
      await tick();
      const section = document.querySelector<HTMLElement>('[data-testid="model-section"]');
      section?.scrollIntoView?.({ block: 'nearest' });
      section?.focus({ preventScroll: true });
      return true;
    }
    case 'record': {
      // E3a: 녹음 중이면 멈추고, 아니면 지금 탭 문서로 시작한다.
      const rec = ctx.rec;
      if (!rec) return false;
      if (rec.state === 'recording') return rec.stop();
      if (rec.state === 'starting' || rec.state === 'stopping') return false;
      if (!ctx.tab || ctx.tab.status.state !== 'ready') {
        ctx.say(REC_TEXT.noDoc);
        return false;
      }
      return rec.start(ctx.tab.docId);
    }
    case 'summary': // E3
      ctx.say(FEATURE_TEXT.notReady);
      return false;
  }
}

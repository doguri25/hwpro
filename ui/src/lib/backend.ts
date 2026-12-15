// 백엔드와 말하는 유일한 곳. Tauri 안에서는 invoke, 일반 브라우저에서는 개발 서버(HTTP).
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  isCmdError,
  type AppInfo,
  type Backend,
  type CmdError,
  type DocId,
  type DocSummary,
  type ErrorCode,
  type PageSvg,
  type PagesInfo,
} from './protocol';

export type { AppInfo } from './protocol';

const DEV_URL: string = import.meta.env.VITE_BITGEUL_DEV_URL ?? 'http://127.0.0.1:8787';

/** Tauri와 개발 서버의 실패를 같은 모양으로 만든다. */
export class BackendError extends Error {
  code: ErrorCode;
  constructor(e: CmdError) {
    super(e.message);
    this.name = 'BackendError';
    this.code = e.code;
  }
}

/** 오류 문구는 규약 표 그대로 핵심부가 준다. 모양을 알 수 없을 때만 쓰는 대비용. */
function internalError(code: ErrorCode): BackendError {
  return new BackendError({ code, message: `내부 오류입니다(코드: ${code}).` });
}

async function call<T>(name: string, args: unknown = null): Promise<T> {
  if (isTauri()) {
    try {
      return await invoke<T>('cmd', { name, args });
    } catch (e) {
      throw isCmdError(e) ? new BackendError(e) : internalError('ENGINE_GONE');
    }
  }
  let res: Response;
  try {
    res = await fetch(`${DEV_URL}/cmd/${name}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(args),
    });
  } catch {
    throw internalError('ENGINE_GONE');
  }
  let body: unknown;
  try {
    body = await res.json();
  } catch {
    throw internalError('ENGINE_GONE');
  }
  if (!res.ok) {
    const err = (body as { error?: unknown } | null)?.error;
    throw isCmdError(err) ? new BackendError(err) : internalError('ENGINE_GONE');
  }
  return body as T;
}

export function createBackend(): Backend {
  return {
    appInfo: () => call<AppInfo>('app_info'),
    docList: () => call<DocSummary[]>('doc_list'),
    docStatus: (docId: DocId) => call<DocSummary>('doc_status', { docId }),
    docPages: (docId: DocId) => call<PagesInfo>('doc_pages', { docId }),
    pageSvg: (docId: DocId, page: number) => call<PageSvg>('page_svg', { docId, page }),
    docClose: async (docId: DocId) => {
      await call<null>('doc_close', { docId });
    },
    openDialog: async () => {
      if (!isTauri()) return [];
      try {
        return await invoke<DocSummary[]>('open_dialog');
      } catch (e) {
        throw isCmdError(e) ? new BackendError(e) : internalError('ENGINE_GONE');
      }
    },
    devOpenPath: async (path: string) => {
      // 배포 앱(Tauri)에서 화면부가 경로를 보내는 일은 없다.
      if (isTauri()) throw internalError('FORBIDDEN');
      return call<DocSummary>('doc_open_path', { path });
    },
    onDocsAdded: (cb) => {
      if (!isTauri()) return () => {};
      let off: (() => void) | null = null;
      let disposed = false;
      listen<DocSummary[]>('bitgeul://docs-added', (ev) => cb(ev.payload)).then((un) => {
        if (disposed) un();
        else off = un;
      });
      return () => {
        disposed = true;
        off?.();
        off = null;
      };
    },
  };
}

export const backend: Backend = createBackend();

export const appInfo = () => backend.appInfo();

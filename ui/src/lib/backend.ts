// 백엔드와 말하는 유일한 곳. Tauri 안에서는 invoke, 일반 브라우저에서는 개발 서버(HTTP).
import { invoke, isTauri } from '@tauri-apps/api/core';

export interface AppInfo {
  name: string;
  version: string;
}

const DEV_URL: string = import.meta.env.VITE_BITGEUL_DEV_URL ?? 'http://127.0.0.1:8787';

async function call<T>(name: string, args: unknown = null): Promise<T> {
  if (isTauri()) {
    return invoke<T>('cmd', { name, args });
  }
  const res = await fetch(`${DEV_URL}/cmd/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(args),
  });
  const body = await res.json();
  if (!res.ok) throw new Error(body?.error ?? `HTTP ${res.status}`);
  return body as T;
}

export const appInfo = () => call<AppInfo>('app_info');

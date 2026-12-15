/// <reference types="svelte" />
/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_BITGEUL_DEV_URL?: string;
  /** 촬영용: 주소에 ?theme= 가 없을 때의 테마(aurora|holo). */
  readonly VITE_BITGEUL_THEME?: string;
}

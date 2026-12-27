// PDF 내보내기·인쇄 명령의 응답(첫 바퀴 B4). 핵심부 `commands/export_types.rs`·`print.rs`와 같은 모양(JSON은 camelCase).
// 화면은 경로를 다루지 않는다: 응답에는 이름과 쪽 번호만 있다.
import type { AppBackend } from '../backend';

/** `pdf_export`·`pdf_save_dialog`의 응답. 문서 옆에 둘 수 없으면 `needsPlace: true`이고 파일은 만들지 않았다(`name`은 null). */
export interface PdfExported {
  name: string | null;
  pages: number;
  /** 글자가 그림으로 들어가 선택·검색이 안 되는 쪽(문서 쪽 번호, 1부터). */
  textAsPaths: number[];
  needsPlace: boolean;
}

export interface Printer {
  name: string;
  isDefault: boolean;
  /** 양면 지원. 모르면 null(또는 없음) — `false`일 때만 흐리게 한다. */
  duplex?: boolean | null;
}

/** `print_list`의 응답. 프린터가 없으면 오류 `NO_PRINTER`, 프린터 서비스가 답하지 않으면 `PRINTER_SILENT`가 온다. */
export interface Printers {
  printers: Printer[];
}

/** `print_duplex`의 응답: 고른 프린터 하나의 양면 지원. `duplexNone`이면 한 면을 `Duplex=None`으로도 말한다. */
export interface PrinterDuplex {
  duplex: boolean | null;
  duplexNone: boolean;
}

/** `doc_print`의 응답. 일감 이름은 빈 글일 수 있다. */
export interface PrintSent {
  job: string;
}

/** `doc_print`의 인자(문서·프린터 말고는 고르지 않으면 생략). */
export interface PrintOptions {
  range?: string;
  copies: number;
  duplex: boolean;
  /** 고른 프린터가 `Duplex=None`을 안다고 답했다(한 면일 때만 쓴다). */
  duplexNone?: boolean;
}

/** 카드가 일하는 데 필요한 것. 카드를 여는 쪽(`runFeature`)이 채워 준다. */
export interface ExportDeps {
  backend: AppBackend;
  docId: string;
  /** 문서 이름(확장자 포함). */
  name: string;
  /** Tauri 앱 안인가 — "다른 곳에…" 저장 대화 상자는 앱에서만 쓴다. */
  inApp: boolean;
  /** 가운데 아래 알림 한 줄. */
  say: (msg: string, ms?: number) => void;
  /** 카드가 사라진 뒤에 온 실패를 알린다. 다른 문서를 보고 있을 수 있어 문서 이름이 붙는다. */
  missed: (msg: string, ms?: number) => void;
}

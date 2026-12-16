# rhwp 확인 (기술 스파이크)

2026-12-15, Ubuntu 24.04 x86_64, 4코어, rustc 1.97. rhwp 0.9.2(crates.io)를 의존성으로 걸고 실제로 돌려 확인한 결과다. 확인 코드는 `spikes/rhwp/`에 있고, 각 `src/bin/*.rs`가 질문 하나를 증명한다. 표본 문서는 rhwp 저장소(`edwardkim/rhwp`, 커밋 c200afa55 = v0.9.2+2)의 `samples/` 2,171개를 썼다. 표본은 저장소에만 있고 크레이트에는 없다. 저장소 클론은 약 23GB(깊이 50)라 스크래치 영역에 두었다.

실행 방법: `cd spikes/rhwp && cargo build --release` 뒤 `./target/release/<bin> <파일>`. Skia 경로는 `cargo build --release --features skia --target-dir target-skia`. 실행 기록은 `spikes/rhwp/out/`에 있다.

## 1. 의존성

- 저장소 https://github.com/edwardkim/rhwp, crates.io에 `rhwp` 0.9.2(2026-12-06)로 올라가 있다. 라이선스 MIT, `rust-version = 1.93.1`(저장소의 rust-toolchain도 1.93.1). 하위 크레이트 `rhwp-contracts`, `rhwp-ooxml-chart`, `rhwp-password-crypto`, 포크한 `rhwp-svg2pdf`·`rhwp-zune-jpeg`·`rhwp-jpeg-encoder`도 crates.io에 있다. git 의존 없이 받을 수 있다.
- 기능 플래그: 기본값은 `wasm-api`, `pdf-import`, `pdf-jbig2`, `pdf-jpeg2000`, `pdf-icc`, `console_error_panic_hook`이다. 그 밖에 `native-skia`, `native-skia-gl`, `native-skia-metal`, `native-skia-d3d`, `dev-tools`, `subsecond-dev`가 있다. 우리는 `default-features = false`로 쓴다(Cargo.toml).
- 라이브러리로 빌드된다. 깨끗한 release 빌드(의존성 전체, `default-features=false`) 8분 22초(실시간, user 20분 51초). `native-skia`를 켠 별도 빌드 7분 24초. 스파이크만 다시 빌드할 때는 2초.
- 바이너리 크기: rhwp를 링크한 실행 파일 하나가 strip 뒤 26.8MB, Skia를 켜면 38.9MB다(`q3_render` 기준). 글꼴 메트릭 표(`font_metrics_generated.rs` 2.2MB 소스, 595개 글꼴)와 기능 전체가 들어간다.
- C 의존: wasm이 아닌 대상에서는 `ureq` → `rustls` → `aws-lc-sys`(C 컴파일 필요)가 항상 딸려 온다. 라이브러리 안에서 `ureq`는 CLI용 웹 글꼴 내려받기(`renderer/native_webfonts.rs`)에만 쓰인다. `native-skia`는 미리 빌드된 Skia를 GitHub 릴리스에서 내려받는다(`skia-binaries 0.158.0 ... x86_64-unknown-linux-gnu`, 성공). Skia를 켜면 libstdc++, libfontconfig, libfreetype에 동적 링크된다.
- macOS 이식성(코드 읽기로만 판단, 빌드는 못 해 봄): `cfg(unix)` libc, macOS 글꼴 폴더(`/Library/Fonts`, `/System/Library/Fonts`), `native-skia-metal`이 코드에 있다. 리눅스 전용 경로는 보이지 않았다. 저장소 안에 Tauri 2 앱 `rhwp-desk`와 `rhwp-ios`, `rhwp-safari`가 있다. **macOS 빌드는 검증하지 않았다.**

## 2. 열기

- `rhwp::DocumentCore::from_bytes(&[u8])`로 형식을 스스로 판별해 연다(HWP 5, HWPX, HWP 3, HML; `pdf-import` 기능을 켜면 PDF도). 증명: `q2_open <디렉터리>`, 기록 `out/q2_samples.txt`.
- 표본 2,171개 중 2,168개가 열렸다(hwp 1,052, hwpx 1,113, panic 0). 실패 3개는 모두 암호 문서로, `from_bytes_with_password`를 써야 한다는 오류다. hwp 확장자 중 HWP 3 문서 31개도 열렸다.
- 여는 시간(조판·쪽 나눔 포함): 중앙값 3.3ms, 90%값 50ms, 99%값 2.8초. 가장 느린 것은 `issue2063_huge_cellbreak_table.hwp`(694KB, 161쪽) 132초, 315쪽 통계 문서 11초, 수식이 많은 23쪽 시험지(5.8MB) 3~4.5초다. 215쪽 보고서(hwp 7.1MB) 0.43초, 같은 문서 hwpx 0.48초다.

## 3. 조판과 쪽

- `page_count()`, `get_page_info_native(쪽)`(JSON: 쪽 크기 px@96dpi, 여백, 머리·꼬리 영역, 단 위치)이 있다. A4가 793.7×1122.5로 나온다.
- 원시 출력: (가) SVG 문자열 `render_page_svg_native`, (나) 그리기 목록 `build_page_layer_tree`(구조체 `rhwp::paint::PageLayerTree`, Send+Sync) 또는 `get_page_layer_tree_native`(JSON 문자열), (다) PDF `render_pages_pdf_native`(Skia 없이 svg2pdf로), (라) `native-skia`를 켜면 PNG `render_page_png_native`, Skia 직접 PDF `render_document_pdf_direct_native`, 그리고 픽셀 프레임·타일을 주는 `native_host` 계층. Canvas 2D 백엔드(`renderer/web_canvas.rs`)는 web-sys를 쓰는 wasm 전용이다.
- SVG는 글자를 `<text>`로 내고 `font-family`에 대체 글꼴 목록을 붙인다(예: `'휴먼명조','Haansoft Batang','Batang',…,'Noto Serif KR',…,serif`). 윤곽선(path)으로 바꾸지 않고, `@font-face`도 넣지 않는다. 글꼴 파일은 보는 쪽이 갖춰야 한다.
- 그리기 목록 JSON은 `textRun`마다 글자 묶음(cluster)별 위치, 기준선, 변환 행렬을 담는다(약 300~500KB/쪽). 구조체는 `serde::Serialize`가 아니어서, 바이너리로 넘기려면 우리가 직접 인코딩해야 한다.
- 시간(`q3_render <파일> 1`): 71쪽 명세서 열기 163ms, 한 쪽 SVG 10.2ms(다시 부르면 2.6ms), 그리기 목록 구조체 0.1ms, JSON 1.8ms. 215쪽 hwpx 열기 407ms, 한 쪽 SVG 4.9ms(2.2ms), 그리기 목록 JSON 3.1ms.

## 4. PDF

- Skia 없이 되는 경로(`render_pages_pdf_native`, SVG→PDF): 글꼴 파일을 찾으면 부분 집합으로 넣고(CID TrueType, ToUnicode 있음) 글자 선택·복사가 된다(`pdffonts`, `pdftotext`로 확인, `out/policy_p1_pdf-1.png`). 맞는 한글 글꼴이 없으면 경고를 내고 글자를 윤곽선으로 그린다. 보이기는 하지만 선택되지 않는다(`out/nofont_p2-002.png`, 글꼴 표 비어 있음). 215쪽 전체가 62초, 100MB(글꼴 없을 때)로 느리고 크다.
- 71쪽 명세서는 "회전·세로쓰기·표시값 치환 링크의 출력 영역은 아직 지원하지 않습니다" 오류로 PDF 전체가 실패했다. 한 쪽의 미지원 요소가 문서 전체 내보내기를 막는다.
- Skia 직접 경로(`--features skia`): 215쪽 전체 4.2초, 18MB. 글꼴은 Type 3으로 들어가고 ToUnicode가 있어 글자 선택은 된다. 한 쪽 PNG 139ms.
- 결론: 인쇄·PDF는 Skia 직접 경로가 속도와 크기에서 낫다. 다만 Type 3 글꼴이라 다른 프로그램에서 글꼴 품질이 떨어질 수 있다. 판단은 0단계에서 한다.

## 5. 글꼴

- 조판의 글자 폭은 크레이트에 들어 있는 메트릭 표로 잰다(595개 글꼴: 바탕·돋움·굴림·함초롬·휴먼·HY 계열, 맑은 고딕, 영문 글꼴 등). 시스템 글꼴 없이도 줄바꿈과 쪽 나눔이 두 운영체제에서 같게 나온다. 열기와 SVG에는 글꼴 파일이 필요 없다(이 기계에는 한글 글꼴이 wqy-zenhei뿐이었는데도 쪽 수가 같았다).
- 실제 글꼴 파일은 래스터·PDF에서만 쓴다. 찾는 순서는 호출자가 준 경로 → 환경 변수 `RHWP_FONT_PATH` → OS 기본 글꼴 폴더 → `ttfs/opensource`(상대 경로, 크레이트에는 들어 있지 않음)다(`renderer/font_paths.rs`).
- 대체 연결 고리: `get_document_font_selection_plan()`이 문서가 요구하는 글꼴과 대체 후보를 JSON으로 주고, `set_font_environment(FontEnvironment)`로 조판 환경을 바꾼다. `native_host`에는 글꼴 바이트를 직접 넘기는 `set_font_sources`가 있다(한도 256개, 파일당 32MB, 합 64MB).
- 문서 글꼴이 없을 때: 조판은 메트릭 표로 그대로 하고, 그리기는 대체 목록의 다음 글꼴을 쓴다. PDF 경로는 경고 뒤 윤곽선으로 그린다(4절). 가변 글꼴(NotoSerifKR[wght])을 주었더니 ExtraLight 굵기로 들어갔다. 가변 글꼴은 피하고 정적 굵기 파일을 실어야 한다.

## 6. 편집

- 공개 API가 넓다. 하위 계층 `DocumentCore`: `insert_text_native`, `delete_text_native`, `apply_char_format_native`/`apply_para_format_native`(JSON 속성), `insert_text_in_cell_native`(+경로판 `_by_path`), `insert_picture_native`, 머리말·꼬리말·각주용 변형, `begin_batch_native`/`end_batch_native`. 위치 계산: `hit_test_native(쪽,x,y)`, `get_cursor_rect_native`, 타입이 있는 `native_hit_test`/`native_caret_rect`/`native_selection_rects`. 상위 계층 `rhwp::native_host`: `NativeDocumentSession`(열기, 쪽 크기, 렌더 프레임·타일·패치, 수정 번호, 2단계 저장), `NativeEditor`(선택 교체, 한글 입력 조합 begin/update/commit/cancel, 되돌리기·다시 하기), `NativeRuntime`(문서 하나를 전용 스레드에서 맡는 작업자, 렌더 합치기와 취소).
- 모두 실제로 불러 성공했다(`q6_edit`, 기록 `out/q6_edit.txt`): 굵게, 가운데 정렬, 표 칸 글자, 그림 넣기, `NativeEditor` 교체와 되돌리기, 조합 시작. 위치 찾기와 커서 사각형은 0.1ms 미만이다. `native_selection_rects`는 문단에 글자처럼 취급하는 개체가 있으면 Unsupported를 낸다(문서 주석에도 "글상자·캡션·각주·머리말은 초기 계약 밖"이라고 적혀 있다).
- **조판은 증분이 아니다.** 글자 하나 넣기: 7쪽 문서 4.8ms, 215쪽 보고서 134~147ms, 수식이 많은 23쪽 시험지 3.1~3.4초다. `NativeEditor.replace_selection`도 같다(2.6초). 넣기 한 번의 비용이 문서 전체를 다시 조판하는 비용에 가깝다. 지우기·서식 적용도 넣기와 같은 비용이다(셋 다 `apply_body_text_edit` → `paginate_if_needed()`로 고친 구역을 다시 쪽 나눔. 지우기 1자 중앙 2.1ms, 90% 39ms, 최대 2.9초, 145개 문서, `docs/dev/M2-조사.md` 5절). 처음 적은 "0.1ms 미만"은 틀렸다(고침 2026-12-16).
- 편집 뒤 쪽 다시 그리기는 2.7ms(캐시를 다시 채운 뒤 1.1ms)로 빠르다.

## 7. 저장

증명: `q7_save <파일>`(기록 `out/q7_save.txt`), `q7b_hwpdiff <a> <b>`(레코드 단위 비교).

- 저장 함수: `export_hwp_native`, `export_hwpx_native`, 손실 보고서판 `export_hwp_with_adapter_snapshot_with_report`, `export_hwpx_native_with_report`, `native_host`의 `prepare_save`/`acknowledge_save`. 두 형식 사이 변환도 된다. 215쪽 문서 hwp→hwpx, hwpx→hwp 모두 다시 열면 215쪽이다. 다만 hwpx→hwp 결과가 65MB로 원본(5.8MB)의 11배가 되었다(원인 미확인).
- **HWP, 고치지 않고 저장**: 파일 바이트는 다르다(7,149,056B → 6,916,096B). 그러나 압축을 푼 `DocInfo`와 `BodyText/Section0`은 바이트까지 같다(레코드 21,315개 전부, 문단 2,567개 전부). 다른 것은 deflate 압축 결과뿐이고 나머지 스트림(BinData, Prv*, Scripts, FileHeader, 요약 정보)은 그대로다.
- **HWP, 문단 하나 고쳐 저장**: 다시 열면 215쪽으로 같고 고친 글자도 들어가 있다. 원본과 비교하면 최상위 문단 2,567개 중 2,470개가 바이트까지 같고 97개가 달라졌다. 달라진 것은 (가) 고친 문단, (나) 하이퍼링크 필드가 있는 문단 96개의 PARA_TEXT 안 필드 컨트롤 부분(같은 길이, 일부 바이트), (다) DocInfo의 문서 속성 레코드(태그 16, 커서 위치로 보임), (라) **새 스트림 `/RhwpLineSegTags`가 추가됨**이다. 그림 넣기 등 다른 편집의 부작용은 재지 않았다.
- **HWPX, 고치지 않고 저장**: 다시 쓴다. `header.xml`과 `section0.xml`이 정규화된다(`<hp:t/>`→`<hp:t></hp:t>`, 선언부 공백, 크기 3,733,453→3,722,621B). `<hp:p` 조각 4,820개 중 원본과 같은 것은 1개뿐이다. zip 항목 순서가 바뀌고, Stored였던 PNG와 version.xml을 Deflated로 다시 압축하며, **`META-INF/rhwp-byte-alpha` 항목이 새로 생긴다.** 그림 바이트 자체는 같다.
- **HWPX, 문단 하나 고쳐 저장**: rhwp 자신의 무편집 저장본과 비교하면 `section0.xml`에서 고친 `<hp:p>` 하나만 다르다(4,819/4,820 동일). 출력이 결정적이고 편집 범위가 좁다는 뜻이다. 원본과 비교하면 위와 같이 전부 다르다.
- 손실 보고서는 두 형식 모두 비어 있었다. 그런데 hwpx를 hwp로 바꿀 때 "하이퍼링크 파라미터 5개 손실" 경고가 표준 출력에 수십 번 찍혔다. 보고서가 비어 있어도 손실이 없다는 보장은 아니다.
- 판단: "문단 단위 원본 보존 저장"은 rhwp 저장기만으로는 안 된다. 그래도 덧붙임 층은 기술 문서가 가정한 것보다 얇게 만들 수 있다. HWP는 rhwp 출력을 레코드로 풀어 고치지 않은 문단의 레코드를 원본 레코드로 바꿔 넣고, 원본에 없던 스트림은 빼고, DocInfo도 원본에서 가져오면 된다(새 글자 모양을 덧붙인 경우만 예외). 압축 스트림 자체는 다시 압축하므로 바이트 동일은 "풀린 레코드 기준"으로 정의해야 한다. HWPX는 저장기가 전부 정규화하므로 원본 XML을 문단 요소 단위로 잘라 두고 고친 문단만 rhwp 출력에서 옮겨 붙이는 패치 층을 우리가 만들어야 한다(header.xml에 새 항목이 생기면 그 부분도).

## 8. 스레드와 상태

증명: `q8_threads <파일> <개수>`.

- `DocumentCore`는 Send이고 Sync가 아니다(내부 RefCell 캐시). `Document`(IR)와 `PageLayerTree`는 Send+Sync다. `NativeDocumentSession`과 `NativeEditor`는 일부러 Send도 아니다(`PhantomData<Rc<()>>`, 만든 스레드에서만 쓰라는 계약). `NativeRuntime`은 Send다. 문서마다 전용 스레드를 두고 명령을 넘기는 구조가 맞다.
- 한 프로세스에 여러 문서를 열 수 있고, 문서 5개를 스레드 5개로 옮겨 동시에 전체 쪽 SVG를 만드는 것도 성공했다(7쪽 문서 5개 171ms).
- RSS: 처음 연 문서에 한 번만 드는 정적 표 초기화가 약 13MB다. 7쪽 1.4MB 문서는 두 번째부터 여는 비용이 1MB 미만이고, 전체 쪽을 그리면 약 23MB가 늘어 문서당 약 26MB다. 215쪽 7MB 문서는 여는 데 약 27MB, 전체 쪽을 그리면 약 255MB가 더 늘어 문서당 약 290MB다(쪽 캐시가 남는다). `NativeDocumentSession::clear_caches`가 있으니 보이지 않는 쪽의 캐시를 비우는 정책이 필요하다.

## 9. 기술 문서와 다른 점

| 기술 문서의 내용 | 확인 결과 |
|---|---|
| 0.9.2, 2026-12-06, MIT | 맞다. MSRV 1.93.1이 빠져 있다 |
| 읽기 HWP5·HWPX·HWP3·일부 HML | 맞다. 표본 2,171개 중 암호 문서 3개만 실패했다. PDF 가져오기도 있다(기본 켜짐, 우리는 끈다) |
| SVG·Canvas 2D·Skia(PNG·PDF)로 그린다 | 맞지만 Canvas 2D는 wasm 전용이다. PDF는 Skia 없이도 된다(svg2pdf, 느림). |
| hwp 저장은 고친 구역을 통째로 다시 쓴다 | 다시 직렬화하는 것은 맞다. 그러나 무편집 저장은 레코드가 전부 같고, 한 문단을 고치면 96% 문단이 그대로다. 다른 부분은 하이퍼링크 문단, DocInfo 한 레코드, 새 스트림 `/RhwpLineSegTags`다 |
| hwpx 저장은 항상 전부 다시 쓴다 | 맞다. 게다가 `META-INF/rhwp-byte-alpha`를 더하고 압축 방식과 항목 순서를 바꾼다 |
| 저장 때 손실 보고서를 낸다 | 맞다. 하지만 변환에서 경고가 찍히는데도 보고서는 비어 있었다 |
| 편집: 글자·모양·표·그림·메모·되돌리기 | 맞다. 그 위에 상위 계층(`native_host`: 편집기·한글 입력 조합·되돌리기·2단계 저장·작업 스레드)이 이미 있는데, 기술 문서에는 이 내용이 없다 |
| 영향받은 문단만 다시 조판, 명령 적용과 조판 10ms 예산 | **틀렸다.** 넣기 한 번이 문서 전체를 다시 조판하는 비용(215쪽 140ms, 수식 많은 23쪽 3초)이다. 지우기·서식 적용도 같은 비용이다(지우기 1자 중앙 2.1ms, 최대 2.9초) |
| 그리기 목록 PageLayerTree를 바이너리로 넘긴다 | 구조체는 공개되어 있으나 직렬화가 없다. JSON만 주니 바이너리 인코딩은 우리가 만든다 |
| 인쇄·PDF·축소 그림은 Skia로 | 가능하다(`native-skia`, 4.2초/215쪽). Type 3 글꼴이고 실행 파일이 12MB 커진다 |
| 검증된 빌드 대상이 Linux x86_64·wasm32 | 리눅스 빌드는 확인했다. macOS는 확인하지 못했다. 저장소에 Tauri 앱 `rhwp-desk`가 있다 |
| 설치 파일 30MB 목표 | rhwp를 링크한 실행 파일만 strip 뒤 26.8MB(Skia 38.9MB)다. 목표와 부딪힌다 |

## 설계에 주는 영향

1. **편집 지연이 가장 큰 문제다.** "글쇠에서 화면까지 50ms"는 rhwp를 그대로 쓰면 큰 문서에서 지킬 수 없다. 계획에 다음을 넣는다: (가) 핵심부 편집은 문서 전용 스레드에서 비동기로 하고, 화면부는 덧그림 층에 먼저 그린다(기술 문서의 "먼저 보여 주기"를 예비책이 아니라 기본으로). (나) 연속 입력은 묶어서 한 번만 다시 조판한다(조합 중에는 미리 보기만). (다) rhwp에 증분 조판(고친 문단부터 쪽 끝까지)을 기여하거나 우리가 맡는 작업을 0단계 위험 항목으로 올린다. WASM으로 옮겨도 같은 엔진이므로 해결되지 않는다.
2. **원본 보존 저장은 HWP와 HWPX가 다르다.** HWP는 rhwp 출력 위에 얇은 레코드 교체 층(문단 레코드 묶음 교체, rhwp 전용 스트림 제거, DocInfo 보존)으로 충분하다. HWPX는 rhwp가 전체를 정규화하므로 XML 문단 단위 패치 층을 우리가 따로 만들고, 고친 문단의 XML은 rhwp 출력에서 잘라 쓴다. 어느 쪽이든 rhwp가 더하는 `/RhwpLineSegTags`, `META-INF/rhwp-byte-alpha`는 기본으로 빼야 한다.
3. **그리기 목록 전달과 글꼴 처리를 우리가 맡는다.** 화면은 `PageLayerTree`를 바로 쓸 수 있지만 바이너리 인코더는 직접 만든다. 조판은 내장 메트릭 덕분에 OS와 상관없이 같으므로 "두 운영체제에서 같은 줄바꿈"은 rhwp가 보장한다. 대신 웹뷰가 그릴 글꼴과 PDF에 넣을 글꼴 파일은 우리가 공급해야 한다(정적 굵기 파일, `set_font_sources`/글꼴 경로). 메모리는 큰 문서에서 쪽 캐시가 수백 MB까지 커지므로 캐시 비우기 정책이 필요하다.

## 권장 연결 방식

- 의존: `rhwp = { version = "=0.9.2", default-features = false }`. 인쇄·PDF·축소 그림 품질을 0단계에서 확인한 뒤 `native-skia`를 켤지 정한다(빌드 시간 +7분, 실행 파일 +12MB, 빌드할 때 GitHub에서 Skia 바이너리를 받는다). `native-skia-metal`/`-gl`은 쓰지 않는다. 패치가 필요하면 `[patch.crates-io]`로 포크를 고정한다.
- 핵심부 래퍼(우리 크레이트 `bitgeul-core`의 `DocEngine`, 문서당 스레드 하나, 안에 `DocumentCore` 또는 `NativeEditor`):
  - `open(bytes, password) -> DocId`(원본 바이트와 문단 조각 표를 함께 보관)
  - `page_count()`, `page_size(page)`
  - `render_page(page) -> LayerTreeBlob`(PageLayerTree를 우리 바이너리로 인코딩), `render_page_svg(page)`(디버그·축소 그림용)
  - `hit_test(page, x, y) -> Pos`, `caret_rect(Pos)`, `selection_rects(Sel)`
  - `apply(EditCommand) -> EditResult{revision, changed_pages, caret}`: InsertText, DeleteRange, SetCharFormat, SetParaFormat, CellText, InsertPicture를 rhwp 호출로 옮기고 고친 문단에 표시를 남긴다. 되돌리기는 rhwp `NativeEditor`의 스냅샷 방식을 쓸지 우리 명령 기록으로 할지 0단계에서 메모리를 재 보고 정한다.
  - `save(format) -> bytes`: rhwp로 직렬화한 뒤 원본 보존 층(HWP 레코드 교체 / HWPX XML 패치)을 거치고, 다시 열어 쪽 수와 고치지 않은 조각의 해시를 검증한다.
  - `export_pdf(pages, fonts)`, `set_fonts(sources)`, `clear_caches()`
- `DocumentCore`는 Sync가 아니므로 Tauri 명령에서 바로 공유하지 말고 문서별 작업 스레드에 명령을 보낸다(rhwp `NativeRuntime`이 같은 모양이라 참고하거나 그대로 쓸 수 있다).

## 남은 위험 (큰 순서)

1. 편집할 때마다 문서 전체를 다시 조판하는 비용(23쪽 수식 문서 3초/글자). 증분 조판이 없으면 큰 문서 편집 경험이 무너진다.
2. 여는 시간이 극단적인 문서가 있다(161쪽 표 문서 132초, 315쪽 11초). 열기를 취소할 수 있게 하고 진행을 표시해야 한다(`open_with_progress`가 있으나 확인하지 않았다).
3. 실행 파일 크기(26.8MB, Skia 38.9MB)가 설치 파일 30MB 목표와 부딪힌다.
4. HWPX 원본 보존은 전부 우리 몫이다. rhwp가 더하는 사설 항목·스트림을 뺀 결과를 한컴 한글이 그대로 여는지는 아직 확인하지 않았다.
5. PDF: 미지원 요소 하나가 문서 전체 내보내기를 막는다(71쪽 명세서). svg2pdf 경로는 큰 문서에서 느리다(215쪽 62초).
6. macOS(arm64·x64) 빌드와 aws-lc-sys·Skia 바이너리 확보는 확인하지 못했다.
7. 0.9.x는 변화가 빠르다(0.9.0→0.9.2가 한 달). 버전을 정확히 고정하고 왕복 시험으로 올린다.

## 확인하지 못한 것

- macOS 빌드와 실행.
- 저장한 파일을 한컴 한글에서 여는지와 쪽 배치가 같은지(이 환경에 한글이 없다). 확인한 것은 rhwp로 다시 열었을 때 쪽 수가 같다는 것뿐이다.
- `open_with_progress`, 취소, 증분 조판 API(`*_deferred_pagination`은 표 칸용만 보였다). (지우기·서식 적용이 빠르다던 것은 잘못 잰 것이었다. 넣기와 같은 비용이다: 지우기 1자 중앙 2.1ms, 최대 2.9초.)
- rhwp WASM 크기(기술 문서의 35MB).
- 그림·표 편집 뒤 저장했을 때 바뀌는 범위(글자 넣기만 쟀다).
- 저장소 표본은 rhwp가 회귀 시험에 쓰는 문서라 실제 공문 분포보다 잘 열릴 가능성이 있다.

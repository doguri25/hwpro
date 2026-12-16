# 빛글 M3c "그림 넣기·맞추기" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 그림 파일을 종이에 끌어다 놓거나 붙여 넣거나 `/그림`으로 골라 글자처럼 넣고, 넣은 그림과 원래 있던 그림을 골라 손잡이로 크기를 맞추고, 끌어 옮기고, 배치(글자처럼·둘러싸기·글 위에)를 바꾸고, 지운다. hwp와 hwpx 모두 원본 보존 저장을 지킨다.

**Architecture:** 핵심부는 문서마다 **그림 표**(내용 해시가 이름)를 두고, 바이트를 먼저 올려(`pic_put`, Tauri는 경로로) 이름을 받은 뒤 편집 명령 셋(`InsertPicture`·`SetPicture`·`DeletePicture`)이 이름과 그림 자리(`PicRef`)만 든다. 새 컨트롤은 **단위가 통째로 열린 문단**(M3a `unit_open`, 또는 이번에 생긴 문단)에만 넣고 지운다. 쪽 위 그림은 rhwp 쪽 개체 목록으로 묻는다(`doc_pictures`). 저장은 hwpx 병합을 넓혀 R1에만 있는 그림 항목과 `content.hpf` 한 줄을 더하고, 검증이 그림 수·바이트 해시를 본다. 화면은 덧그림 층의 `PictureOverlay`(테·손잡이·끌기 미리 보기)와 이 앱의 첫 **맥락 도구** 틀(`ContextTool`)을 만든다.

**Tech Stack:** M3a·M3b와 같다. Rust 2021, rhwp `=0.9.2`, Svelte 5, TypeScript 5.9, Vitest, Playwright. 핵심부에 의존 둘을 더하지만 둘 다 이미 `Cargo.lock`에 있다(rhwp가 쓰는 판): `image = { version = "0.25", default-features = false, features = ["png", "jpeg", "gif", "bmp"] }`(rhwp Cargo.toml:218-226, 기능은 rhwp 것과 합쳐진다), `base64 = "0.23"`(rhwp Cargo.toml:160). 화면부 새 의존 없음.

**Spec:** `docs/PRD.md` 191행("그림 넣기": 끌어다 놓기·붙여 넣기, 끌어서 크기·자리, 글자처럼·둘러싸기 / 한컴에서 같은 자리·같은 크기), 149행·403행("버튼 대신 말과 맥락", "버튼을 줄이는 방법"), 376행("맥락 도구": 선택한 것에 맞는 도구 네댓 개), `docs/기술문서.md` 41행(덧그림 층)·156행(문단 단위 원본 보존 저장), 조사 `docs/dev/M3-조사-B-그림-찾기.md` P1~P5·"구현할 때 걸릴 것"(사실로 쓴다. "짐작"·"확인하지 못했다"는 이 계획의 시험으로 확인한다), 조사 `docs/dev/M3-조사-A-잠금-풀기.md` 1-3·1-4, 바로 앞 계획 `docs/superpowers/plans/2026-12-16-m3a-unlock-tables.md`의 "규약"(이름을 그대로 쓴다).

**전제:** M3a가 끝난 main 위에서 실행한다. 아래 Task가 M3a가 만지는 파일(`preserve/hwp.rs`·`hwpx.rs`·`mod.rs`·`verify.rs`, `engine/mod.rs`·`cell.rs`·`journal.rs`, `session/save.rs`, `testkit.rs`)을 고칠 때는 그 Task에 **"M3a 뒤의 모양을 다시 읽고 맞출 것"**이라고 적었다. 줄 번호는 M3a 전 것이므로 함수 이름으로 찾는다.

## 계획을 쓰며 확인한 사실 (2026-12-16, main `a3d67ae` 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| rhwp 본문 넣기 | `insert_picture_native`는 본문에서 **떠 있는 그림**(Paper 기준, 오프셋 HU, `Square`)을 `control_insert_index`로 글자 차례 자리에 끼우고 결과 JSON에 `controlIdx`를 준다(object_ops/picture.rs:2002-2069). 글자처럼은 뒤에 `set_picture_properties_native(.., {"treatAsChar":true})`(조사 P1) |
| rhwp 칸 넣기 | `insert_picture_native`에 칸 길을 주면 그림이 **표를 품은 본문 문단**에 붙는다(picture.rs:1924-2000). 칸 문단 안에 넣으려면 `insert_picture_in_cell_native`(:1708, 단·문단 기준, 오프셋 0) |
| 칸 그림 속성·지우기 | 본문 함수(`set_picture_properties_native` :509, `delete_picture_control_native` :1465)는 본문 문단만 찾는다(:108-156). 칸은 `set_cell_picture_properties_by_path_native`·`delete_cell_picture_control_by_path_native`·`get_cell_picture_properties_by_path_native`(object_ops/table.rs:1751, :1838, :1693, 칸 길 JSON `[{"controlIndex","cellIndex","cellParaIndex"}]`). 칸 setter는 글자처럼 바꿀 때의 줄 옮김(migration)을 하지 않는다(table.rs:1745-1750 주석) |
| 글자처럼 바꾸기의 부작용 | 본문 setter는 `treatAsChar`가 바뀌면 문단 `line_segs`를 다시 짠다(picture.rs:575-640). 변형 보관 `swap_picture_transform_native`는 `common`·`shape_attr`만 맞바꾼다(picture_transform_journal.rs:130-150) → **배치 바꾸기의 되돌리기에는 swap을 쓰지 않는다**(아래 "되돌리기") |
| 문단 조각 | `capture_delete_range_native(sec, a, b)`는 문단 `a..=b`를 통째로 복제해 두고, 복원은 그 자리를 갈아 끼운다. 전제는 "문단 수 = 잡을 때 수 − (b − a)"(delete_fragment.rs:83, :148-176). 그림 지우기·배치 바꾸기는 문단 수를 바꾸지 않으므로 `a = b = 최상위 문단`으로 잡으면 된다. 우리 `Undo::Fragment`(engine/edit.rs:36)·`exec_undo`·`discard_undo`가 이미 이 길을 쓴다 |
| 내보낼 때 그림 정리 | rhwp는 저장 사본에서 편집으로 참조가 끊긴 BinData를 빼고 **뒤 번호를 한 칸씩 당긴다**(document.rs:3677-3700, bin_data_prune.rs 머리말: `bin_data_id`는 1부터의 순번). 넣기는 끝에 덧붙인다(model/bin_data.rs:400-429). → hwp에서 그림을 지우면 그보다 큰 번호를 쓰는 다른 단위가 R1에서 바뀐다(아래 "잠금" 3) |
| 쪽 개체 목록 | `get_page_control_layout_native(page)`(queries/rendering.rs:4291), 그림 항목은 `type:"image"`, 쪽 px 네모, `secIdx/paraIdx/controlIdx`, 칸이면 `parentParaIdx`·`cellPath`, 머리말·바탕쪽 표시, `wrap`, `zOrder`(:4580-4605) |
| 그림 머리 읽기 | `image` 0.25(png·jpeg·gif·bmp·tiff 기능, rhwp가 켬)가 잠금 파일에 있다. `imagesize`는 `usvg`만 쓴다. `image::guess_format` + `ImageReader::with_guessed_format()?.into_dimensions()`로 머리만 읽는다 |
| 종이 SVG | 그림은 `data:` URI로 들어가고(조사 P4) 화면의 SVG 거르개가 `data:image/(png|jpeg|gif|webp|bmp)`만 통과시킨다(ui/src/lib/view/sanitize.ts:39) |
| 끌어 놓기 | Tauri 끌어 놓기는 Rust가 받아 모두 문서로 연다(src-tauri/src/lib.rs:81-86 `DragDrop::Drop` → `open::open_paths`). 화면은 "위에 있음"만 듣는다(ui/src/lib/native.ts `onDragHover`). 화면부는 경로를 다루지 않는다(open.rs 머리말) |
| 명령 방식 | 입력 막대는 `/`를 명령 방식으로 보이기만 하고 실행 길이 없다(App.svelte:279 `onbar`는 보기 전용 알림만). → `/그림`이 첫 명령이다 |
| 개발 서버 | 요청 몸 상한 1MiB(crates/bitgeul-devserver/src/main.rs:26) → 그림 바이트(base64 최대 약 27MB)를 못 받는다 |
| 검증 | `verify`는 글과 쪽 수만 본다(preserve/verify.rs:65-82). 그림은 보지 않는다 |
| hwpx 거절 자리 | `Fixer::item_for`(preserve/hwpx.rs:867-908)가 R1 항목을 "같은 바이트의 O 항목"으로만 바꾸고 없으면 `Unsupported`. `write_zip`(:1366-1397)은 O 항목만 옮긴다. R1에만 있는 항목은 `dropped_streams`(:1076) |
| 결과 모양 | `EditResult { doc_id, revision, caret, page_count }`(protocol.rs:412). 오류 코드 24개(`ErrorCode::ALL`, protocol.rs:68, 계약 `tests/contract/error_codes.json`) |

## Global Constraints

- M1·M2·M3a·M3b 것 그대로: rhwp `=0.9.2`, 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 남의 표본을 저장소·꾸러미에 넣지 않음(시험 문서는 `testkit`, 표본은 `BITGEUL_CORPUS_DIR` 아래 번호로만 적는다). 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않는다.
- 의존: 위 둘 말고 더하지 않는다. `Cargo.lock`의 바뀐 줄은 `bitgeul-core`의 의존 목록뿐이어야 한다(새 패키지·새 판 없음 — T1이 확인).
- 작업 폴더와 커밋은 조율자가 주는 작업자 규칙이 정한다. 작업자는 자기 Files 밖 파일을 고치지 않는다. 표본 관문(`#[ignore]`)은 조율자가 돌린다.
- **화면은 경로를 다루지 않는다.** 경로로 그림을 읽는 길은 Tauri 쪽 Rust(끌어 놓기·파일 고르기)뿐이고 `dispatch`에 경로를 받는 그림 명령을 두지 않는다. 화면이 올리는 것은 바이트뿐이다(붙여 넣기·웹 끌어 놓기·웹 파일 고르기).
- **받은 파일 보호**는 M2 그대로다. 저장 때 거절은 지금 있는 `SaveReason::MergeFailed`·`VerifyFailed`로 가고 받은 파일은 그대로다. 고칠 때 먼저 막고(잠금), 병합과 검증이 두 번째로 막는다.
- **그림 명령은 혼자 온다.** `doc_edit`의 `cmds`에 그림 명령이 있으면 그 하나뿐이어야 한다(아니면 `BAD_POSITION`). 그림 명령 하나 = 되돌리기 한 번. 글 명령과 묶이지 않는다(`InsertText`만 묶는 지금 규칙, history.rs `all_inserts`).
- **그림 바이트는 바꾸지 않는다.** 다시 압축·줄이기·돌리기 없음. 형식은 내용으로 가린다(확장자를 믿지 않는다). 파일 하나 20MB(`PICTURE_MAX_BYTES`).
- 범위는 "그림"(`Control::Picture`)뿐. 도형 안 그림·묶음 개체·글상자 안·머리말·꼬리말·바탕쪽 그림은 목록에 넣지 않는다(누르면 지금처럼 글 자리). 글 뒤 그림(`BehindText`)도 목록에 넣지 않는다.
- 넣지 않는 것: 자르기, 돌리기, 밝기·대비, 캡션, 그림 바꾸기, 글자처럼 둔 그림을 끌어 다른 문단으로 옮기기, 쪽을 넘는 옮기기(조사 P5 `relocate`), 문서 안 그림 복사·붙여넣기, 여러 그림 한꺼번에 고르기, 화살표 글쇠로 옮기기, 마크다운·ODT.
- 새 글귀는 "글귀" 표를 글자 그대로 쓴다. 높임말, 짧게. 화면 모양은 지금 입력 막대·알약과 같은 재질(테마 토큰), 한국 전통풍 장식 없음.
- 성능은 재서 `docs/dev/M3-측정.md`에 적고 막지 않는다.

## Review Focus

1. **같은 그림을 두 번 넣음** — 그림 표는 이름 하나, 문서에는 BinData 둘(hwp 스트림 둘), hwpx는 같은 바이트면 새 항목을 하나만 더한다. → T2 `put_same_bytes_twice_same_name`; T3 `insert_same_picture_twice`; T5 `two_new_pictures_same_bytes_add_one_item`.
2. **넣고 바로 되돌리고 저장** — 저장본이 받은 원본과 바이트째 같다(R1이 고아를 정리, 조사 P3). → T3 `insert_undo_leaves_document_unchanged`; T5 `insert_undo_save_equals_original`(hwp·hwpx).
3. **그림 넣은 뒤 그 문단을 나누기·지우기·합치기**, 그 뒤 되돌리기 여러 번 — 편집 지도·되돌리기 차례가 맞고 저장이 통과한다. → T3 `split_and_join_after_insert_then_undo_all`, `delete_text_range_over_inserted_picture`(개체를 지키는 지우기 규칙대로).
4. **문서 둘에 같은 그림** — 그림 표는 문서마다 따로, 한쪽을 닫아도 다른 쪽 넣기·되돌리기가 된다. → T2 `two_docs_same_picture_independent`, `close_drops_store`.
5. **아주 큰 그림·깨진 파일·확장자와 내용이 다른 파일** — 20MB 넘음 `PICTURE_TOO_LARGE`, 머리가 깨짐 `PICTURE_FORMAT`, `.png`인데 JPEG면 JPEG로 받음, `.jpg`인데 WebP면 `PICTURE_FORMAT`. 픽셀 크기 0 또는 한 변 30,000px 넘음도 `PICTURE_FORMAT`. → T2 `sniff_*`; T10 `drop_rejects_by_content_not_extension`.
6. **쪽 끝에서 그림 때문에 쪽이 늘어남** — `page_count`가 늘고 화면이 새 쪽을 받는다, 되돌리면 줄어든다. 그려 보기는 그림이 실제 놓인 쪽을 찾는다. → T3 `tall_picture_at_page_end_adds_page`; T14 e2e `page grows and shrinks with undo`.
7. **쪽 SVG 한도를 넘는 그림** — 넣기를 되돌리고 `PICTURE_UNRENDERABLE`, 다시 하기 목록에 남지 않는다. → T3 `unrenderable_insert_is_rolled_back`.
8. **끄는 도중 문서가 바뀜** — 끄는 동안 줄에 다른 고침이 있거나 수정 번호가 바뀌면 놓을 때 보내지 않고 목록을 다시 묻는다. 핵심부는 `PicRef`가 그림을 가리키지 않으면 `BAD_POSITION`. → T3 `set_picture_on_non_picture_is_bad_position`; T11 `drag commit is dropped when revision moved`.
9. **잠긴 그림·지우면 번호가 밀리는 hwp** — 잠긴 단위의 그림은 고르면 잠김 표시, 명령은 `PART_LOCKED`. hwp에서 지울 그림보다 큰 묶음 번호를 쓰는 그림이 열리지 않은 단위에 있으면 지우기를 `PART_LOCKED`로 막는다(저장이 영영 실패하지 않게). → T3 `delete_refused_when_renumber_hits_locked_unit`, `picture_lock_equals_unit_open`; T11 `locked picture shows lock and no handles`.
10. **M3a 칸 목록 지도와 순번 짝** — 그림 넣기·지우기가 칸 목록 지도·`ParaLock.controls` 짝을 어긋내지 않는다(아래 "M3a와 맞물림"). → T3 `picture_in_open_unit_keeps_cell_edits_open`, `inner_unit_refuses_picture_ops`.

---

## 그림 모형 (핵심부)

### M3a와 맞물림 (왜 "통째로 열린 문단에만"이면 어긋나지 않는가)

M3a 규약에서 순번 짝(모형 컨트롤 순번 ↔ 원본 나무 순번)을 쓰는 곳은 `UnitLock::Inner` 단위의 `ParaLock.controls`·`TableLock.tree`·`CellLock.tree`와, 그 단위를 병합하는 `merge_unit`·`verify_units`뿐이다. 칸 목록 편집 지도(`ListKey`, `cell_list`, `list_map`)를 읽는 곳도 `origin`(잠금 검사)과 `Inner` 단위 병합뿐이다.

1. 그림 명령의 잠금 질문은 최상위 문단 하나 `(TextPos{section, para, offset: 0, cell: []}, Need::Whole)`이다. M3a 규약에서 뿌리의 `whole`은 늘 거짓이므로 이 질문은 `origin`이 `New`면 열림, `Unknown`이면 잠김, `Orig{para: o}`면 `!base.unit_open(section, o)`와 **같다**(T3 `picture_lock_equals_unit_open`). 칸 안 그림도 칸 길을 보지 않고 품은 최상위 문단으로 묻는다.
2. 그래서 `Inner`·`Locked` 단위 안에서는 컨트롤이 늘거나 줄지 않는다. 기준을 만들 때 지은 순번 짝(`capture_with`)은 지금 모형에서도 그대로 맞는다.
3. `Open` 단위에서는 `lock_at`이 칸 길과 상관없이 거짓이고, 병합은 M2 규칙(R1 단위 통째)을 쓰며 칸 목록 지도를 읽지 않는다. `verify_units`의 단위 검사는 `Inner`(구조·밖 바이트)와 잠긴 단위(O 그대로)만 본다.
4. 이번에 생긴 최상위 문단(`New`)은 원본 단위가 없으므로 병합이 R1 문단을 통째로 쓴다.
5. 그림 명령은 최상위 문단 수를 바꾸지 않는다(rhwp 본문 넣기는 "새 paragraph 생성 X", 지우기·속성은 문단 안, 조각 복원은 같은 수). 편집 지도는 `touch`만 한다.
6. 남는 틈 하나: `Open` 단위의 표에서 칸을 나눈 뒤(M3a `cell_split`가 `ListKey{control: c}`를 적음) 같은 문단의 표 앞에 그림을 넣으면 표가 `c+1`이 되어 그 열쇠가 낡는다. 병합은 이 열쇠를 읽지 않지만, 그림을 다시 지우면 표가 `c`로 돌아와 낡은 지도가 지금 칸 목록과 길이가 달라지고 `origin`이 `Unknown`(→ 잠김)을 낼 수 있다(문서가 깨지지는 않고 잘못 막는 쪽). 그래서 T3이 `EditJournal::forget_cell_lists(section, para)`를 더해 **그림 명령이 컨트롤 순번을 바꾸는 최상위 문단의 칸 목록 지도를 버린다.** 이 문단은 늘 `Open`이거나 `New`라 버려도 병합에 영향이 없고, 되돌리기는 `JournalSnapshot`(M3a: 칸 목록 지도까지 담음)이 되살린다.

### 잠금

1. 위 1의 질문을 M3a `lock_queries`에 그림 명령 갈래로 더한다. 실패하면 지금처럼 `part_locked(section, 원본 최상위 번호)`.
2. `SetPicture`·`DeletePicture`도 같은 질문(그 그림이 사는 단위가 통째로 열려 있어야 한다).
3. **hwp 지우기의 번호 밀림**: hwp에서 지울 그림의 `bin_data_id = n`일 때, 문서 어디서든(본문·칸·머리말·바탕쪽·도형 채우기) `n`보다 큰 번호를 가리키는 그림·채우기가 있는 최상위 문단 가운데 열림(위 1)이 아닌 것이 하나라도 있으면, 또는 DocInfo(테두리 채우기·그림 글머리표)가 `n`보다 큰 번호를 가리키면 `PART_LOCKED`(그 문단 번호). 같은 바이트의 다른 그림이 `n`을 함께 쓰면(참조가 남아 정리되지 않으면) 막지 않는다. hwpx는 R1 항목 id를 바이트로 다시 짝지으므로(`Fixer`) 이 검사가 없다.

### 그림 표 (`engine/picture_store.rs`)

- 이름 = 바이트 SHA-256의 16진 64글자. 같은 바이트는 같은 항목(`Arc<[u8]>` 하나).
- 올릴 때 `sniff`: 20MB 넘음 → `PICTURE_TOO_LARGE`. `image::guess_format`이 Png·Jpeg·Gif·Bmp가 아니면 → `PICTURE_FORMAT`. 머리에서 픽셀 크기를 못 읽거나 0, 한 변이 30,000px 넘으면 → `PICTURE_FORMAT`. rhwp에 주는 확장자는 형식에서 정한다(`png`, `jpg`, `gif`, `bmp`).
- 사는 동안: 되돌리기 기록(되돌릴 것·다시 할 것)의 `InsertPicture`가 가리키는 이름은 늘 둔다. 그 밖은 가장 최근에 올린 8개까지(`PICTURE_STORE_SPARE`). 고르는 때는 올릴 때와 기록이 바뀐 뒤.
- 문서를 닫으면 엔진과 함께 버린다(그림 표는 `DocEngine` 안에 있다).
- 보기 전용 문서는 올리기부터 `NOT_EDITABLE`.

### 명령 실행 (`engine/picture.rs`)

- **넣기** `InsertPicture{at, name, width, height, placement}`: `at`은 글 자리(본문 또는 칸). 크기가 `None`이면 기본 크기: 원래 크기(픽셀 × 75 HU), 놓일 자리의 너비보다 크면 비율을 지켜 그 너비로 줄인다(키우지 않는다). 놓일 자리 너비: 본문은 그 문단이 놓인 쪽의 단 너비(`get_page_info_native`의 `columns[단].width` px × 75), 칸은 모형 칸 너비 − 왼쪽·오른쪽 안 여백. 본문은 `insert_picture_native(.., &[], .., None, None)`, 칸은 `insert_picture_in_cell_native(.., 칸 길, .., None, None)`. 그 뒤 배치를 입힌다(배치 표). 결과 `controlIdx`로 `PicRef`를 만든다.
- **바꾸기** `SetPicture{target, width, height, natural, dx, dy, placement}`: 크기(둘 다 주거나 `natural`), 옮기기(`dx`·`dy` HU, 지금 오프셋에 더함 — 떠 있는 그림만, 글자처럼이면 무시), 배치를 **한 번의 속성 JSON**으로 입힌다. 본문은 `set_picture_properties_native`, 칸은 `set_cell_picture_properties_by_path_native`. `natural`은 넣기의 기본 크기 규칙과 같다.
- **지우기** `DeletePicture{target}`: 본문 `delete_picture_control_native`, 칸 `delete_cell_picture_control_by_path_native`.
- 셋 다 실행 전 `target`이 그림을 가리키는지 본다(아니면 `BAD_POSITION`). 지도는 `touch` + `forget_cell_lists`.
- **되돌리기**:

| 명령 | 역연산(`Undo`) | 되돌리기 실행 | 다시 하기 |
|---|---|---|---|
| `InsertPicture` | `PicRemove { target }` | 지우기(본문·칸 함수) | 앞 명령 다시 실행(이름이 그림 표에 있다) |
| `DeletePicture` | `Fragment { section, frag }`(최상위 문단 하나를 `capture_delete_range_native(s, p, p)`로 지우기 **전에** 잡음) | 지금 있는 조각 복원 길(같은 자리·같은 속성·같은 바이트: 모형의 `bin_data_content`는 내보낼 때만 정리되므로 살아 있다) | 앞 명령 다시 실행 |
| `SetPicture`, 배치가 바뀜 | `Fragment`(위와 같이 잡음) | 조각 복원(줄 배치까지 돌아온다) | 앞 명령 다시 실행 |
| `SetPicture`, 크기·자리만 | `PicTransform { id }`(`capture_picture_transform_native`) | `swap_picture_transform_native` | 앞 명령 다시 실행(새로 잡음). 기록에서 빠질 때 `discard_picture_transform_native` |

  위 표의 "조각"과 "swap" 갈래는 T3 Step 1의 길 찾기 시험이 통과해야 쓴다. 조각 길이 칸 그림 지우기에서 안 되면 대신 "지운 그림을 같은 바이트로 다시 넣고 속성을 다시 입히는" `PicReinsert { at, name, props }`로 간다(그림 표에 바이트를 남긴다).
- **그려 보기**: `InsertPicture`가 기록된 뒤, 그 그림이 놓인 쪽을 찾는다(앵커 문단의 쪽부터 3쪽까지 쪽 개체 목록에서 같은 `PicRef`). 그 쪽을 `render_svg`로 그려 `RenderFailed`면 방금 묶음을 되돌리고 다시 하기 목록에서도 뺀 뒤 `PICTURE_UNRENDERABLE`. 못 찾으면 앵커 쪽과 다음 쪽을 그려 본다.

### 배치 표

| `Placement` | 넣을 때·바꿀 때 rhwp 속성 JSON | 읽을 때(모형 → `Placement`) |
|---|---|---|
| `Inline`(글자처럼) | `{"treatAsChar":true}` | `treat_as_char == true` |
| `Wrap`(둘러싸기) | `{"treatAsChar":false,"textWrap":"Square"}` + 글자처럼에서 바꿀 때만 지금 쪽 위 자리를 오프셋으로(본문: `"vertRelTo":"Paper","horzRelTo":"Paper","vertOffset","horzOffset"` = 쪽 개체 목록 네모 x·y px × 75. 칸: 기준은 그대로, 오프셋 0) | `Square`·`Tight`·`Through`·`TopAndBottom` |
| `Front`(글 위에) | `{"treatAsChar":false,"textWrap":"InFrontOfText"}` + 위와 같은 오프셋 규칙 | `InFrontOfText` |
| (목록에 없음) | — | `BehindText`(글 뒤): 고를 수 없다 |

칸 안 그림을 글자처럼 두는 것은 rhwp 칸 setter가 줄 옮김을 하지 않으므로(위 "확인한 사실") T3 Step 1이 확인한다. 안 되면 칸 안 기본 배치를 `Wrap`(rhwp 칸 넣기 그대로, 문단 기준 오프셋 0)으로 두고 측정 문서 한계에 적는다.

### 단위

- 쪽 좌표는 px@96dpi(쪽 왼쪽 위 0,0), rhwp 크기·오프셋은 HWPUNIT(1/7200인치). **1px = 75HU**(`HU_PER_PX`). 화면이 HU를 만들 때는 `Math.round(px * 75)`.
- 가장 작은 그림: 화면에서 8px(`PICTURE_MIN_PX`) = 600HU. 핵심부도 600HU 미만 크기를 `BAD_POSITION`.

## 저장 모형

- **hwp**: 지금 병합이 받는다(조사 P3, R1에만 있는 `/BinData/*`를 더함, hwp.rs `merge`의 `added`). 지운 뒤 O에 남는 묶음 스트림(레코드 없는 고아)은 그대로 둔다(한컴 확인 항목). 번호 밀림은 "잠금" 3이 고칠 때 막는다.
- **hwpx** (T5, `Fixer`를 넓힌다):
  1. `item_for(v)`: 지금처럼 같은 바이트의 O 항목이 있으면 그 id. 없으면 **새 항목**: id는 `v`가 O에 없으면 `v`, 있으면 O에 없는 `bitgeulN`(N은 1부터). 경로는 R1 경로의 파일 이름이 O zip에 없으면 그 경로, 있으면 `BinData/bitgeulN.<R1 확장자>`. 같은 병합 안에서 같은 바이트의 새 항목은 하나만 만든다(바이트 해시로 다시 짝짓기).
  2. `write_zip`이 O 항목을 다 옮긴 뒤 새 항목을 R1 항목의 압축 방식 그대로(바이트는 R1에서 읽은 것) 덧붙인다.
  3. `content.hpf`: O 글 그대로에 `</…:manifest>` 바로 앞에 새 항목마다 한 줄을 끼운다. 줄은 O 매니페스트의 접두어와 줄 앞 공백(첫 `item` 앞 공백, 없으면 빈 글)을 따라 `<{p}:item id="{id}" href="{href}" media-type="{R1 항목의 media-type}" isEmbeded="1"/>`. 다른 바이트는 그대로다(T5 시험이 끼운 줄 밖 바이트를 견준다). 매니페스트를 못 찾거나 접두어를 모르면 `Unsupported`.
  4. `header.xml`이 달라지면 지금처럼 `HeaderChanged`. `META-INF/manifest.xml`은 건드리지 않는다(한컴 확인 항목).
  5. 새 항목이 생기면 `MergeReport.added_items`에 이름을 적는다. `dropped_streams`에는 넣지 않는다.
- **검증** (T6): 저장 스냅숏에 지금 모형의 그림 지문 열(`picture_walk`: `text_walk`와 같은 순서로 본문·표 칸(재귀) 문단의 `Control::Picture`마다 참조 바이트의 SHA-256)을 담고, 저장본을 다시 열어 같은 열인지 본다. 다르면 `VerifyFailure::Pictures { index }` → `VerifyFailed`.

## 화면 모형

- **넣는 길 셋**:
  1. 앱 끌어 놓기: Rust가 놓은 경로를 확장자로 가른다 — `png jpg jpeg gif bmp webp heic heif avif svg tif tiff`(대소문자 무시)는 그림 묶음, 나머지는 지금처럼 문서로 연다. 그림 묶음은 Rust가 `dropId`로 60초 들고(최대 8묶음) `bitgeul://pictures-dropped {dropId, x, y, count}`(창 논리 px)를 보낸다. 화면은 지금 문서가 없으면 `그림을 넣을 문서를 먼저 열어 주세요.`, 보기 전용이면 보기 전용 알림. 아니면 놓은 점에서 `doc_hit`으로 글 자리를 구하고 `pictures_from_drop {docId, dropId}`로 올린 뒤 차례로 넣는다.
  2. 웹 끌어 놓기(개발 길): 종이 위 HTML5 `drop`의 `File`들. 이름·`type`으로 그림 후보만 골라 바이트를 `pic_put`으로 올린다(형식 판단은 핵심부).
  3. 붙여 넣기: 클립보드에 글(`text/plain`이 비지 않음)이 있으면 지금처럼 글. 없고 그림 파일 항목이 있으면 그 바이트를 올려 커서 자리에 넣는다.
  4. `/그림`: 앱은 Rust 파일 고르기(`picture_dialog`, 필터 png·jpg·jpeg·gif·bmp, 여러 개), 브라우저는 숨긴 `<input type=file multiple accept=...>`. 커서 자리에 차례로 넣는다.
- 여러 개는 같은 `at`에 차례로 넣는다(rhwp는 같은 글 자리의 컨트롤 뒤에 끼운다 → 놓은 차례가 유지된다). 그림마다 `doc_edit` 한 번 = 되돌리기 한 번. 하나라도 실패하면 거기서 멈추고 알린다(앞의 것은 남는다).
- 넣은 뒤: 마지막 그림이 골라진 채(`EditResult.picture`).
- **고르기** (`PictureSession`, 탭마다): 보이는 쪽 ±1쪽의 그림 목록을 `doc_pictures`로 묻고, 편집 세션 수정 번호가 바뀌면 다시 묻는다. 종이를 누르면 먼저 그 점을 덮는 그림(z 큰 것, 같으면 목록 뒤 것)을 찾고 있으면 고른다(글 자리로 가지 않는다). 편집 가능 문서에서만.
- **골라진 그림**: 테(2px, `--pic-edge`)와 손잡이 8개(10px 네모, `--pic-handle`). 모서리는 비율 유지, 변은 한쪽만, 가장 작게 8px. 떠 있는 그림은 몸통을 끌어 옮긴다(쪽 네모 안으로 자름). 글자처럼 둔 그림은 몸통을 끌어도 움직이지 않고, 위·왼쪽 손잡이도 크기만 바꾼다(오른쪽 아래 기준).
- 끄는 동안 덧그림 층이 미리 보여 주고(반투명 네모), 놓을 때 `SetPicture` 하나. 끌기 시작 때의 편집 세션 수정 번호와 놓을 때가 다르거나 세션이 조용하지 않으면 보내지 않고 목록을 다시 묻는다.
- 글쇠(그림이 골라졌을 때 편집면이 받음): Delete·Backspace = 지우기, Esc = 고르기 풀고 커서를 그림의 글 자리(`PicItem.anchor`)로, Tab = 맥락 도구로 초점, 글자를 치면 고르기를 풀고 그 글은 지금처럼 커서 자리로 간다.
- **잠긴 그림**: 점선 테 + 자물쇠(SVG, 찾기의 잠긴 곳과 같은 모양), 손잡이·도구 없음, 고를 때 한 번 `PART_LOCKED` 알림.
- **맥락 도구** (`ContextTool`): 골라진 네모 위(자리가 없으면 아래)에 뜨는 띠 하나. 틀(`chrome/ContextTool.svelte`, `chrome/contextTool.ts`: 자리 잡기, 돌아다니는 tabindex, ←/→·Home/End, Enter·Space 누름, Esc 나옴, `role="toolbar"`·`aria-label`, 눌림은 `aria-pressed`, 테마 토큰)과 그림용 내용(`picture/pictureTools.ts`: 항목 다섯 `글자처럼`·`둘러싸기`·`글 위에`·`원래 크기`·`지우기`, 지금 배치는 눌림)을 나눈다. 나중에 표·글자 도구는 내용만 새로 만든다.

## 명령 규약 (같이 일하는 작업자는 이 절만 보고 맞춘다)

### 명령 표

| 이름 | 길 | 인자 | 결과 | 오류 code |
|---|---|---|---|---|
| `pic_put` | `dispatch`(Tauri·개발 서버) | `{ docId, dataB64 }` | `PicInfo` | `UNKNOWN_DOC`, `NOT_READY`, `NOT_EDITABLE`, `BAD_ARGS`(base64 깨짐), `PICTURE_FORMAT`, `PICTURE_TOO_LARGE`, `ENGINE_PANIC` |
| `doc_pictures` | `dispatch` | `{ docId, pages: number[] }`(0~8개) | `PagePictures` | `UNKNOWN_DOC`, `NOT_READY`, `BAD_ARGS`(9개 이상), `ENGINE_PANIC`. 없는 쪽은 빈 목록 |
| `doc_edit` | `dispatch` | M2 그대로 + 그림 명령 셋(혼자) | `EditResult`(+`picture`) | M2 그대로 + `PICTURE_UNRENDERABLE`. 그림 표에 없는 이름 `BAD_ARGS` |
| `picture_dialog` | Tauri 전용 명령 | `{ docId }` | `PicPutResult` | `UNKNOWN_DOC`, `NOT_EDITABLE`, `ENGINE_GONE` |
| `pictures_from_drop` | Tauri 전용 명령 | `{ docId, dropId }` | `PicPutResult`(없는·지난 `dropId`면 빈 것) | 위와 같다 |
| 이벤트 `bitgeul://pictures-dropped` | Rust → 화면 | `{ dropId: number, x: number, y: number, count: number }` | — | — |

새 오류 코드 셋: `PICTURE_FORMAT`, `PICTURE_TOO_LARGE`, `PICTURE_UNRENDERABLE`(`ErrorCode::ALL` 27개, 계약 파일 갱신). 개발 서버 요청 몸 상한을 32MiB로 올린다.

### Rust 타입 (`crates/bitgeul-core/src/protocol.rs`, camelCase)

```rust
pub const PICTURE_MAX_BYTES: usize = 20 * 1024 * 1024;
pub const PICTURE_MAX_SIDE_PX: u32 = 30_000;
pub const PICTURE_STORE_SPARE: usize = 8;
pub const PICTURES_PAGES_MAX: usize = 8;
pub const HU_PER_PX: u32 = 75;
pub const PICTURE_MIN_HU: u32 = 600; // 8px

/// 그림 표의 이름(바이트 SHA-256 16진 64글자).
pub type PicName = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PicFormat { Png, Jpeg, Gif, Bmp }

pub struct PicInfo { pub name: PicName, pub format: PicFormat, pub width_px: u32, pub height_px: u32, pub bytes: u64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Placement { Inline, Wrap, Front }

/// 그림 하나의 자리: 최상위 문단(`para`), 칸 길(`cell`, 본문이면 빈 것), 가장 안쪽 문단의 컨트롤 순번.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicRef { pub section: u32, pub para: u32, pub cell: Vec<CellStep>, pub control: u32 }

// EditCmd에 셋을 더한다
/// `at` 글 자리에 그림 표의 `name`을 넣는다. 크기(HU)가 None이면 기본 크기.
#[serde(rename_all = "camelCase")]
InsertPicture { at: TextPos, name: PicName, width: Option<u32>, height: Option<u32>, placement: Placement },
/// 크기(width·height 둘 다 또는 natural), 옮기기(dx·dy HU, 떠 있는 그림만), 배치를 한 번에.
#[serde(rename_all = "camelCase")]
SetPicture { target: PicRef, width: Option<u32>, height: Option<u32>, natural: bool, dx: i32, dy: i32, placement: Option<Placement> },
#[serde(rename_all = "camelCase")]
DeletePicture { target: PicRef },

// EditResult에 하나를 더한다(그림 명령이면 그 그림, 지우기·글 명령이면 None; JSON은 늘 키가 있고 null일 수 있다)
pub picture: Option<PicRef>,

pub struct PicPutArgs { pub doc_id: DocId, pub data_b64: String }                  // Deserialize
pub struct PicturesArgs { pub doc_id: DocId, pub pages: Vec<u32> }                  // Deserialize
pub struct PicItem {
    pub at: PicRef,
    /// 그림 컨트롤의 글 자리(Esc 뒤 커서).
    pub anchor: TextPos,
    pub page: u32, pub x: f32, pub y: f32, pub width: f32, pub height: f32,        // 쪽 px
    pub placement: Placement,
    pub z: i32,
    /// 원래 픽셀 크기(못 읽으면 None).
    pub natural: Option<[u32; 2]>,
    /// 고칠 수 없음(보기 전용 문서, 또는 "잠금" 1의 질문이 잠김).
    pub locked: bool,
}
pub struct PagePics { pub page: u32, pub pictures: Vec<PicItem> }
pub struct PagePictures { pub doc_id: DocId, pub revision: u64, pub pages: Vec<PagePics> }
pub struct PicPutFailure { pub name: String, pub code: ErrorCode }                  // name: 파일 이름(경로 아님)
pub struct PicPutResult { pub put: Vec<PicInfo>, pub failed: Vec<PicPutFailure> }

// 오류 문구(CmdError::new)
ErrorCode::PictureFormat => "이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.",
ErrorCode::PictureTooLarge => "그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.",
ErrorCode::PictureUnrenderable => "이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.",
```

엔진·관리자 쪽(T2~T4가 만든다):

```rust
// engine
pub(crate) enum Undo { /* M2·M3b 것 + */ PicRemove { target: PicRef }, PicTransform { id: u32 } }
impl DocEngine {
    pub fn put_picture(&mut self, bytes: Vec<u8>) -> Result<PicInfo, EngineError>;
    pub fn pictures(&mut self, pages: &[u32]) -> Result<PagePictures, EngineError>;
    #[cfg(feature = "testkit")] pub fn picture_store_names_for_test(&self) -> Vec<PicName>;
}
pub fn sniff(bytes: &[u8]) -> Result<(PicFormat, u32, u32), ErrorCode>;   // engine::picture_store
impl EditJournal { pub(crate) fn forget_cell_lists(&mut self, section: u32, para: u32); }
// session
impl DocManager {
    pub fn put_picture_bytes(&self, id: &str, bytes: Vec<u8>) -> Result<PicInfo, ErrorCode>;
    pub fn put_picture_path(&self, id: &str, path: &Path) -> Result<PicInfo, ErrorCode>; // Tauri 전용 길이 부른다
    pub fn pictures(&self, id: &str, pages: Vec<u32>) -> Result<PagePictures, ErrorCode>;
}
// fsio
pub fn read_picture(path: &Path) -> Result<Vec<u8>, ErrorCode>; // 보통 파일, 20MB 넘으면 PictureTooLarge
// preserve
pub fn picture_walk(core: &DocumentCore) -> Vec<[u8; 32]>;
pub enum VerifyFailure { /* + */ Pictures { index: usize } }
pub struct MergeReport { /* + */ pub added_items: Vec<String> }
pub struct SaveSnapshot { /* + */ pub pictures: Vec<[u8; 32]> }
```

### TypeScript 타입 (`ui/src/lib/protocol.ts`, Rust와 한 글자도 다르지 않게)

```ts
export const PICTURE_MAX_BYTES = 20 * 1024 * 1024;
export const PICTURES_PAGES_MAX = 8;
export const HU_PER_PX = 75;
export const PICTURE_MIN_PX = 8;
export type PicFormat = 'png' | 'jpeg' | 'gif' | 'bmp';
export type Placement = 'inline' | 'wrap' | 'front';
export interface PicInfo { name: string; format: PicFormat; widthPx: number; heightPx: number; bytes: number }
export interface PicRef { section: number; para: number; cell: CellStep[]; control: number }
export type EditCmd = /* M2·M3b 것 */
  | { kind: 'InsertPicture'; at: TextPos; name: string; width: number | null; height: number | null; placement: Placement }
  | { kind: 'SetPicture'; target: PicRef; width: number | null; height: number | null; natural: boolean; dx: number; dy: number; placement: Placement | null }
  | { kind: 'DeletePicture'; target: PicRef };
export interface EditResult { /* M2 것 + */ picture: PicRef | null }
export interface PicItem { at: PicRef; anchor: TextPos; page: number; x: number; y: number; width: number; height: number;
  placement: Placement; z: number; natural: [number, number] | null; locked: boolean }
export interface PagePictures { docId: DocId; revision: number; pages: { page: number; pictures: PicItem[] }[] }
export interface PicPutResult { put: PicInfo[]; failed: { name: string; code: ErrorCode }[] }
export interface Backend { /* M3b 것 + */
  picPut(docId: DocId, bytes: Uint8Array): Promise<PicInfo>;        // base64로 바꿔 pic_put
  docPictures(docId: DocId, pages: number[]): Promise<PagePictures>;
}
export interface AppBackend { /* + */
  pictureDialog(docId: DocId): Promise<PicPutResult>;   // 브라우저는 { put: [], failed: [] } (화면이 input 길을 쓴다)
  picturesFromDrop(docId: DocId, dropId: number): Promise<PicPutResult>;
}
// 가드: isPicInfo, isPagePictures, isPicPutResult. isEditCmd·isEditResult가 새 모양을 받는다.
```

대표 JSON(`tests/contract/`에 `pic_info.json`, `page_pictures.json`, `pic_put_result.json` 새로, `edit_cmds.json`·`edit_result.json`·`error_codes.json` 갱신):

```json
{"kind":"SetPicture","target":{"section":0,"para":3,"cell":[],"control":0},"width":9000,"height":6750,"natural":false,"dx":750,"dy":-1500,"placement":null}
{"docId":"d1","revision":4,"pages":[{"page":0,"pictures":[{"at":{"section":0,"para":3,"cell":[],"control":0},
 "anchor":{"section":0,"para":3,"offset":2,"cell":[]},"page":0,"x":100,"y":200,"width":160,"height":120,
 "placement":"wrap","z":1,"natural":[640,480],"locked":false}]}]}
```

### 글귀 (화면부 `ui/src/lib/picture/pictureText.ts`, 핵심부 문구는 위 `CmdError`와 글자 그대로)

| 쓰는 곳 | 글 |
|---|---|
| 형식 안 됨(핵심부 `PICTURE_FORMAT`, 화면이 미리 거를 때도 같은 글) | `이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.` |
| 너무 큼(`PICTURE_TOO_LARGE`) | `그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.` |
| 그릴 수 없음(`PICTURE_UNRENDERABLE`) | `이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.` |
| 잠긴 자리·잠긴 그림 | 기존 `PART_LOCKED` 문구 그대로 |
| 문서 없음 | `그림을 넣을 문서를 먼저 열어 주세요.` |
| 여러 개 가운데 일부만 | `그림 {k}개를 넣었습니다. {n}개는 넣지 못했습니다.` + 첫 실패 문구 |
| 모르는 명령 | `아직 없는 명령입니다: /{이름}` |
| 맥락 도구 이름 | `그림 도구` |
| 맥락 도구 항목 | `글자처럼`, `둘러싸기`, `글 위에`, `원래 크기`, `지우기` |
| 그림을 골랐을 때 읽어 주기(aria-live) | `그림을 골랐습니다. Tab으로 그림 도구, Delete로 지우기, Esc로 돌아가기.` |
| 잠긴 그림을 골랐을 때 읽어 주기 | `잠긴 그림입니다. 고칠 수 없습니다.` |
| 손잡이 이름(aria-label) | `크기 조절: 왼쪽 위` 등 여덟(`왼쪽 위`, `위`, `오른쪽 위`, `오른쪽`, `오른쪽 아래`, `아래`, `왼쪽 아래`, `왼쪽`) |
| 명령 안내(막대 placeholder 갱신) | `명령을 적으세요 (/그림 /인쇄 /pdf /쪽 /원문)` |

## 파일 구조

```
crates/bitgeul-core/
  Cargo.toml                    image·base64 의존, [[test]] picture_store·picture_edit·picture_pages·hwpx_picture_save·picture_verify·picture_gate, [[example]] m3c_hancom (T1·T7·T14)
  src/protocol.rs               타입·오류 코드·문구 (T1)
  src/engine/picture_store.rs   그림 표, sniff (T2)
  src/engine/picture.rs         그림 명령 검사·실행·역연산·그려 보기·번호 밀림 검사 (T1 자리, T3)
  src/engine/pictures.rs        쪽 그림 목록 (T4)
  src/engine/{mod,edit,history,journal}.rs   그림 명령 갈래, Undo 둘, 기록의 그림 이름, forget_cell_lists (T1 자리, T3)
  src/engine/save.rs            SaveSnapshot.pictures (T6)
  src/fsio.rs                   read_picture (T2)
  src/session/{mod,worker}.rs   PutPicture·Pictures 일 (T2·T4)
  src/commands.rs               pic_put, doc_pictures (T2·T4)
  src/preserve/hwpx.rs          새 항목·content.hpf 한 줄 (T5)
  src/preserve/{mod,verify}.rs  added_items, picture_walk, VerifyFailure::Pictures (T5·T6)
  src/session/save.rs           그림 검증 부르기 (T6)
  src/testkit.rs                그림 시험 문서·PNG/JPEG/GIF/BMP 만들기 (T2), 꾸러미용 (T14)
  tests/{picture_store,picture_edit,picture_pages,hwpx_picture_save,picture_verify}.rs, tests/picture_gate.rs(#[ignore]) , tests/contract/*.json
  examples/m3c_hancom.rs (T14)
crates/bitgeul-devserver/src/main.rs   MAX_BODY 32MiB (T2)
src-tauri/src/{lib.rs,open.rs,pictures.rs}   끌어 놓기 가르기, picture_dialog, pictures_from_drop (T9)
ui/src/lib/
  protocol.ts(+test) backend.ts backend.fake.ts(자리)            (T1)
  backend.fake.ts(+test)                                           가짜 그림 모형 (T8)
  native.ts(+test)                                                 onPicturesDropped (T9)
  picture/pictureText.ts(+test) picture/insert.ts(+test) picture/bytes.ts(+test) chrome/commands.ts(+test) edit/clipboard.ts(+test)   (T10)
  picture/pictureSession.svelte.ts(+test) picture/PictureOverlay.svelte(+test) picture/handles.ts(+test) theme/theme.ts(+test)   (T11)
  chrome/ContextTool.svelte(+test) chrome/contextTool.ts(+test) picture/pictureTools.ts(+test)   (T12)
  view/DocView.svelte edit/EditSurface.svelte edit/editor.svelte.ts(+test) chrome/inputMode.ts App.svelte   (T13)
ui/e2e/picture.spec.ts ui/e2e/fixtures.ts  docs/dev/M3-측정.md  README.md  docs/기술문서.md   (T7·T14)
```

## 작업 묶음과 순서

| 줄기 | 순서 (권장 모델) | 같이 돌릴 수 있는 것 |
|---|---|---|
| 처음 | T1 규약·뼈대 (sonnet) | 혼자 |
| 핵심부 A (명령) | T2 그림 표·올리기 (sonnet) → T3 그림 명령·되돌리기·잠금·그려 보기 (opus) | T5·T6·화면부 전부와 같이 |
| 핵심부 B (목록) | T4 쪽 그림 목록 (sonnet) | T2 뒤. T3과 같이(T4는 새 파일 `pictures.rs`와 session에, T3은 engine 나머지에) |
| 핵심부 C (저장) | T5 hwpx 저장 넓히기 (opus) ∥ T6 검증에 그림 해시 (sonnet) | T1 뒤 아무 때나. 서로 같이 |
| 관문 | T7 표본 관문·측정 (opus) | T3·T5·T6 뒤 |
| 화면부 A (넣는 길) | T9 Tauri 껍데기 (sonnet) ∥ T10 화면 넣는 길 (sonnet) | T9는 T2 뒤, T10은 T8 뒤 |
| 화면부 B (고르기) | T8 가짜 그림 모형 (sonnet) → T11 고르기 덧그림·손잡이·끌기 (opus) | T10·T12와 같이 |
| 화면부 C (맥락 도구) | T12 맥락 도구 틀과 그림 도구 (sonnet) | T1 뒤 아무 때나 |
| 잇기 | T13 화면 잇기 (opus) | T9·T10·T11·T12 뒤 |
| 마지막 | T14 e2e·한컴 꾸러미·문서 (opus) | T3·T4·T5·T6·T13 뒤 |

| 작업 | 먼저 끝나야 하는 것 | 만지는 파일이 겹치는 작업 |
|---|---|---|
| T1 | M3a 끝 | 거의 모두(자리를 만든다) |
| T2 | T1 | T4(session·commands), T9(DocManager를 부름) |
| T3 | T2 | T4(engine/mod.rs 모듈 한 줄), T6(engine/save.rs는 아님) |
| T4 | T2 | T3 |
| T5 | T1 | T6(preserve/mod.rs) |
| T6 | T1 | T5 |
| T7 | T3, T5, T6 | — |
| T8 | T1 | — |
| T9 | T2 | — |
| T10 | T8 | T13(App.svelte는 T13) |
| T11 | T8 | T13 |
| T12 | T1 | — |
| T13 | T9, T10, T11, T12 | — |
| T14 | T3, T4, T5, T6, T13 | — |

---

### Task 1: 규약 타입·계약 파일·컴파일 자리

M3a 뒤의 모양을 다시 읽고 맞출 것(`engine/mod.rs`의 `lock_queries`·`touched_paras` 자리, `testkit.rs`).

**Files:**
- Modify: `crates/bitgeul-core/src/protocol.rs`(규약 타입 전부, 오류 코드 셋과 `ALL`·`ordinal`·문구), `crates/bitgeul-core/Cargo.toml`(`image`·`base64`, `[[test]]` `picture_store`·`picture_edit`·`picture_pages`·`hwpx_picture_save`·`picture_verify` 모두 `required-features = ["testkit"]`)
- Create: 위 시험 파일 다섯(`//! T?가 채운다.` 한 줄), `tests/contract/pic_info.json`, `page_pictures.json`, `pic_put_result.json`
- Modify: `tests/contract.rs`, `tests/contract/{edit_cmds,edit_result,error_codes}.json`
- Modify(컴파일 자리만): `src/engine/edit.rs`(`positions`·`start_pos`·`is_noop`·`precheck`에 그림 갈래 — `precheck`는 그림 명령이면 `Err(bad_position())`, `positions`는 `InsertPicture`의 `at`, 나머지는 `PicRef`를 품은 문단 `TextPos{offset:0}`), `src/engine/picture.rs`(빈 모듈), `src/engine/mod.rs`(`lock_queries`에 그림 갈래 `(top, Need::Whole)`, `EditResult.picture: None`), `src/engine/cell.rs`(`exec` match에 그림 갈래 `Err(bad_position())`)
- Modify: `ui/src/lib/protocol.ts`, `ui/src/lib/protocol.test.ts`, `ui/src/lib/backend.ts`(`picPut`은 `Uint8Array` → base64 → `pic_put`, `docPictures`, `pictureDialog`·`picturesFromDrop`은 Tauri면 `invoke`, 아니면 빈 결과), `ui/src/lib/backend.fake.ts`(새 메서드는 `BackendError('NOT_READY')` — T8이 채운다)

**Interfaces:**
- Produces: "명령 규약"의 Rust·TS 타입 전부, 오류 코드 셋과 문구, 가드 `isPicInfo`·`isPagePictures`·`isPicPutResult`, `Backend.picPut/docPictures`, `AppBackend.pictureDialog/picturesFromDrop`.

- [ ] **Step 1: 시험 먼저**
```rust
// tests/contract.rs
#[test] fn picture_cmds_roundtrip() {
    let cmds: Vec<EditCmd> = serde_json::from_value(json_file("edit_cmds.json")).unwrap();
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::InsertPicture { width: None, placement: Placement::Inline, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::SetPicture { dx: 750, dy: -1500, natural: false, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::DeletePicture { .. })));
    assert_eq!(serde_json::to_value(&cmds).unwrap(), json_file("edit_cmds.json"));
}
#[test] fn page_pictures_matches_json() { /* placement == Wrap, natural == Some([640,480]), 다시 쓰면 같은 JSON */ }
#[test] fn edit_result_has_picture_key() { /* edit_result.json에 "picture": null 과 PicRef 하나 */ }
#[test] fn error_codes_include_pictures() {
    assert_eq!(ErrorCode::ALL.len(), 27);
    assert_eq!(CmdError::new(ErrorCode::PictureTooLarge).message, "그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.");
}
#[test] fn pic_put_args_shape() { assert!(serde_json::from_str::<PicPutArgs>(r#"{"docId":"d1"}"#).is_err()); }
```
```ts
// protocol.test.ts
test('picture contract files pass guards', () => {
  expect(isPagePictures(pagePicturesJson)).toBe(true);
  expect(isPicPutResult(picPutResultJson)).toBe(true);
  expect(isEditCmd({ kind: 'SetPicture', target: R, width: null, height: null, natural: false, dx: 0, dy: 0 })).toBe(false); // placement 없음
  expect(isEditResult({ ...editResultJson, picture: undefined })).toBe(false);
});
test('picPut sends base64', async () => { /* 가짜 call을 끼워 [0x89,0x50] → dataB64 "iVA=" */ });
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test contract`, `pnpm -C ui test protocol` → 실패 확인.
- [ ] **Step 3: 구현.** 타입·가드·계약 파일·컴파일 자리. 그림 명령은 아직 `BAD_POSITION`으로 거절된다(동작은 그대로). `cargo tree -p bitgeul-core -e normal | grep -E "^.*(image|base64) "`로 판이 rhwp 것과 같은지, `git diff Cargo.lock`이 `bitgeul-core` 의존 줄뿐인지 확인한다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `규약: 그림 명령·쪽 그림 목록·그림 오류 코드`

---

### Task 2: 그림 표와 올리기 (`pic_put`, 경로 읽기)

**Files:**
- Create: `src/engine/picture_store.rs`
- Modify: `src/engine/mod.rs`(필드 `pictures: PictureStore`, `put_picture`, 시험 고리), `src/engine/history.rs`(`UndoStack::picture_names() -> impl Iterator<Item=&PicName>`), `src/fsio.rs`(`read_picture`), `src/session/{mod,worker}.rs`(`Job::PutPicture { bytes, reply }`, `put_picture_bytes`·`put_picture_path` — 경로 읽기는 부른 스레드에서 하고 바이트만 작업 스레드로), `src/commands.rs`(`pic_put`: base64 풀기 실패 `BAD_ARGS`), `src/testkit.rs`(`png_bytes(w,h)`, `jpeg_bytes(w,h, gray: bool, noise: bool)`, `gif_bytes`, `bmp_bytes`, `webp_header_bytes` — `image` 인코더로 만든다. 저장소에 그림 파일을 두지 않는다), `crates/bitgeul-devserver/src/main.rs`(`MAX_BODY = 32 * 1024 * 1024`)
- Test: `tests/picture_store.rs`, `picture_store.rs` 안 `#[cfg(test)]`, devserver 시험 하나

**Interfaces:**
- Consumes: T1 타입, `image::{guess_format, ImageFormat, ImageReader}`, `base64::engine::general_purpose::STANDARD`.
- Produces: "그림 표" 규칙, `sniff`, `DocEngine::put_picture`, `DocManager::put_picture_bytes/put_picture_path`, `fsio::read_picture`, `PictureStore::{put, get(&str) -> Option<&PicEntry>, retain(used)}`, `PicEntry { info, bytes: Arc<[u8]>, ext: &'static str }`.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn sniff_reads_header_only() {
    assert_eq!(sniff(&png_bytes(640, 480)).unwrap(), (PicFormat::Png, 640, 480));
    assert_eq!(sniff(&jpeg_bytes(40, 30, false, false)).unwrap().0, PicFormat::Jpeg);
    assert_eq!(sniff(&gif_bytes(3, 2)).unwrap(), (PicFormat::Gif, 3, 2));
    assert_eq!(sniff(&bmp_bytes(5, 4)).unwrap(), (PicFormat::Bmp, 5, 4));
}
#[test] fn sniff_rejects() {
    assert_eq!(sniff(&webp_header_bytes()).unwrap_err(), ErrorCode::PictureFormat);
    assert_eq!(sniff(b"not a picture").unwrap_err(), ErrorCode::PictureFormat);
    assert_eq!(sniff(&png_bytes(640, 480)[..20]).unwrap_err(), ErrorCode::PictureFormat, "잘린 머리");
    assert_eq!(sniff(&vec![0u8; PICTURE_MAX_BYTES + 1]).unwrap_err(), ErrorCode::PictureTooLarge);
    // IHDR 폭을 40000으로 고친 PNG → PictureFormat
}
#[test] fn put_same_bytes_twice_same_name() { /* 두 번 put → 같은 name, 표 크기 1 */ }
#[test] fn store_keeps_spare_and_history_names() {
    // 10개 put → 이름 8개만 남음. (T3 뒤 이 시험에 넣기 1번을 더해 기록이 가리키는 것은 9번째 이후에도 남음을 본다 — T3이 고친다)
}
#[test] fn view_only_put_is_not_editable() { /* refuse_fixture → NOT_EDITABLE */ }
// tests/picture_store.rs (DocManager)
#[test] fn put_by_bytes_and_path() {
    // dispatch pic_put {dataB64} → PicInfo.widthPx 640. 임시 폴더의 x.jpg(내용 PNG) → put_picture_path → format Png.
    // 폴더 경로 → UnsupportedFormat, 없는 파일 → NotFound, 21MB 파일 → PictureTooLarge.
}
#[test] fn pic_put_bad_base64_is_bad_args() {}
#[test] fn two_docs_same_picture_independent() { /* 문서 둘에 같은 바이트 → 같은 name, 각자 표에 있다 */ }
#[test] fn close_drops_store() { /* 닫은 문서에 pic_put → UNKNOWN_DOC */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test picture_store` → 실패 확인.
- [ ] **Step 3: 구현.** `fsio::read_picture`는 `read_document`와 같은 길(정규화, 보통 파일, 연 손잡이에서 다시 크기 확인)에 한도만 `PICTURE_MAX_BYTES`.
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy 통과.
- [ ] **Step 5: 커밋** `핵심부: 그림 표와 그림 올리기`

---

### Task 3: 그림 명령 — 넣기·바꾸기·지우기, 되돌리기, 잠금, 그려 보기

M3a 뒤의 모양을 다시 읽고 맞출 것(`engine/mod.rs`의 `apply`·`lock_queries`·`check_locks`·`pos_locked`, `engine/journal.rs`의 `JournalSnapshot`·칸 목록 지도, `engine/cell.rs`의 `exec`).

**Files:**
- Modify: `src/engine/picture.rs`, `src/engine/edit.rs`(`precheck`: 그림 명령은 혼자, 크기 ≥ `PICTURE_MIN_HU`, `natural`과 크기 함께 금지. `exec`·`exec_undo`·`discard_undo`·`undo_pos`·`AppliedView` 갈래), `src/engine/history.rs`(`PicTransform`을 `Fragment`처럼 버림, `drop_redo_top`), `src/engine/journal.rs`(`forget_cell_lists`), `src/engine/mod.rs`(`exec_one`의 그림 갈래, `lock_queries` 그림 갈래의 번호 밀림 검사, `apply` 뒤 그려 보기, `EditResult.picture`), `src/engine/picture_store.rs`(기록 이름 고르기를 `apply`·`undo`·`redo` 뒤에), `src/testkit.rs`(`picture_fixture(hwpx: bool)`: `object_fixture(Picture)` + 칸 그림 + 쪽 끝 문단이 있는 문서, `locked_picture_fixture(hwpx: bool)`: 잠긴 단위 안 그림과 열린 단위 그림, 서로 다른 묶음 번호)
- Test: `tests/picture_edit.rs`

**Interfaces:**
- Consumes: T2 그림 표, M3a `lock_queries`·`Need`·`unit_open`·`origin`·`JournalSnapshot`, rhwp `insert_picture_native`·`insert_picture_in_cell_native`·`set_picture_properties_native`·`set_cell_picture_properties_by_path_native`·`get_picture_properties_native`·`get_cell_picture_properties_by_path_native`·`delete_picture_control_native`·`delete_cell_picture_control_by_path_native`·`capture_delete_range_native`·`restore_delete_fragment_native`·`capture/swap/discard_picture_transform_native`·`get_page_control_layout_native`·`get_page_info_native`.
- Produces: "명령 실행"·"되돌리기"·"배치 표"·"잠금"·"그려 보기" 규칙. `EditResult.picture`. 번호 밀림 검사 `fn delete_renumber_blocker(core, base, journal, target) -> Option<u32 /*원본 최상위 문단*/>`.

- [ ] **Step 1: 길 찾기 시험 먼저**(rhwp가 되는지 본다. 실패하면 "되돌리기" 표의 대안으로 바꾸고 이 Task 안에서 끝낸다)
```rust
#[test] fn probe_fragment_restores_deleted_body_picture() {
    // 문단 p의 그림 하나: capture(p,p) → delete → restore → 컨트롤 수·bin_data_id·common(크기·오프셋·배치)이 지우기 전과 같고,
    // export_hwp 바이트를 다시 열어 그림 바이트 해시도 같다.
}
#[test] fn probe_fragment_restores_deleted_cell_picture() { /* cell_object_fixture 칸 1 그림, 품은 최상위 문단 1을 잡음 */ }
#[test] fn probe_fragment_restores_placement_change() { /* 글자처럼 → 둘러싸기 → 복원: 문단 line_segs까지 같다 */ }
#[test] fn probe_swap_restores_size_and_offset() { /* 조사 P5 값: 12000x9000@1000/1000 → 6000x4500@9000/4000 → swap → swap */ }
#[test] fn probe_cell_picture_inline_lays_out() {
    // 칸 안에 넣고 {"treatAsChar":true}: 쪽 개체 목록의 네모가 칸 안이고 칸 글 줄과 겹치지 않는다. 실패면 칸 기본을 Wrap으로.
}
```
- [ ] **Step 2: 동작 시험**
```rust
#[test] fn insert_inline_in_body_selects_picture() {
    let r = e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
    let at = r.picture.unwrap();
    assert_eq!((at.para, at.control, at.cell.len()), (5, 0, 0));
    assert_eq!(props(&e, &at).treat_as_char, true);
    assert_eq!(props(&e, &at).width, 640 * 75); // 단 너비보다 작다
}
#[test] fn default_size_shrinks_to_column_and_cell_width() {
    // 4000px 폭 PNG: 본문 → width == 단 너비 HU, height는 비율. 칸 0 → width == 칸 너비 − 안 여백. 키우지 않는다(40px은 40*75).
}
#[test] fn insert_in_cell_goes_into_cell_paragraph() { /* at.cell == [st(0,1,0)], 표를 품은 문단의 컨트롤 수는 그대로 */ }
#[test] fn set_picture_size_move_placement_in_one_command() {
    // 둘러싸기 그림: SetPicture{width,height,dx:750,dy:-750} → 크기·오프셋 반영, 되돌리기 한 번에 원래대로, 다시 하기 한 번에 다시.
    // 글자처럼 그림에 dx는 무시. Inline → Front → Inline 되돌리기·다시 하기가 줄 배치까지 맞다.
}
#[test] fn natural_size_command() { /* 줄인 그림에 natural → 넣기 기본 크기 규칙과 같은 값 */ }
#[test] fn delete_and_undo_restores_same_place_props_bytes() { /* 본문·칸. 되돌린 뒤 PicRef·속성·바이트 해시가 같다 */ }
#[test] fn insert_undo_leaves_document_unchanged() { /* 넣기 → 되돌리기 → export 바이트 = 넣기 전 export 바이트, 그림 표는 이름을 아직 둔다(다시 할 것) */ }
#[test] fn insert_same_picture_twice() { /* 같은 name 두 번 → 문서 그림 둘, 되돌리기 두 번 */ }
#[test] fn picture_cmd_must_be_alone() { /* [InsertText, InsertPicture] → BadPosition, 문서 그대로 */ }
#[test] fn unknown_name_is_bad_args() {}
#[test] fn set_picture_on_non_picture_is_bad_position() { /* 표를 가리키는 PicRef, 범위 밖 control */ }
#[test] fn too_small_is_bad_position() { /* width 599 */ }
#[test] fn split_and_join_after_insert_then_undo_all() {
    // 넣기 → 그림 앞에서 나누기 → 합치기 → 되돌리기 세 번 → 처음 문서. 지도도 처음(journal 비교).
}
#[test] fn delete_text_range_over_inserted_picture() { /* 그림을 품은 범위 지우기는 M2 개체 지키기 규칙대로(지움·되돌림) */ }
#[test] fn tall_picture_at_page_end_adds_page() { /* 쪽 끝 문단에 높이 큰 그림 → page_count +1, 되돌리기 → 그대로 */ }
#[test] fn unrenderable_insert_is_rolled_back() {
    // set_svg_cap_for_test(작게) 뒤 넣기 → PictureUnrenderable, 그림 수 그대로, undo()는 None(기록 없음), redo()도 None.
}
#[test] fn picture_lock_equals_unit_open() {
    // locked_picture_fixture: 단위마다 lock_queries(그림 명령)의 잠김 == !base.unit_open(s, o). 새 문단(나눈 뒤)은 열림.
}
#[test] fn locked_unit_refuses_picture_ops() { /* hwp·hwpx: 잠긴 단위 그림에 SetPicture·DeletePicture, 그 문단에 넣기 → PartLocked, revision 그대로 */ }
#[test] fn inner_unit_refuses_picture_ops() {
    // M3a inner 시험 문서 + set_capture_options_for_test(inner): Inner 단위의 열린 칸 문단에 넣기 → PartLocked(칸 글은 고칠 수 있어도).
}
#[test] fn delete_refused_when_renumber_hits_locked_unit() {
    // hwp: 번호 1 그림(열린 단위)을 지우려는데 번호 2 그림이 잠긴 단위에 있음 → PartLocked(그 문단 번호). 번호 2가 열린 단위면 됨.
    // 지운 뒤 export_for_save → merge → verify 통과(T6 뒤에는 그림 해시까지).
}
#[test] fn picture_in_open_unit_keeps_cell_edits_open() {
    // inner 켬 + 열린 단위의 표: 칸 나누기 → 표 앞에 그림 넣기 → 지우기 → 그 칸 글 넣기가 PartLocked가 아니다(forget_cell_lists). 되돌리기 끝까지 → 지도 처음.
}
```
- [ ] **Step 3:** `cargo test -p bitgeul-core --all-features --test picture_edit` → 실패 확인.
- [ ] **Step 4: 구현.** 그림 표의 이름 고르기는 기록이 바뀐 뒤 한 번. `SetPicture`가 바꿀 것이 없으면 할 일 없는 명령(`is_noop`). 그려 보기 쪽 찾기는 앵커 문단 쪽을 `find::PageIndex`로 구한다.
- [ ] **Step 5:** `cargo test --workspace --all-features`(특히 `edit_body`·`edit_cell`·`history`·`inner_edit`·`find`·`replace`), clippy 통과.
- [ ] **Step 6: 커밋** `핵심부: 그림 넣기·바꾸기·지우기와 되돌리기`

---

### Task 4: 쪽 그림 목록 (`doc_pictures`)

M3a 뒤의 모양을 다시 읽고 맞출 것(`engine/mod.rs` 모듈 목록과 `pos_locked`).

**Files:**
- Create: `src/engine/pictures.rs`
- Modify: `src/engine/mod.rs`(모듈 한 줄, `pictures`), `src/session/{mod,worker}.rs`(`Job::Pictures`), `src/commands.rs`(`doc_pictures`, 9쪽 이상 `BAD_ARGS`)
- Test: `tests/picture_pages.rs`

**Interfaces:**
- Consumes: rhwp `get_page_control_layout_native`, `get_picture_properties_native`·`get_cell_picture_properties_by_path_native`(배치·원래 크기), `Paragraph::control_text_positions`(앵커 offset), T3의 잠금 질문 함수(`picture_locked(base, &PicRef) -> bool`, T3이 `pub(crate)`로 낸다 — T3보다 먼저 끝나면 같은 이름 자리를 두고 T3이 채운다).
- Produces: `PagePictures`. 규칙: `type == "image"`이고 머리말·꼬리말·바탕쪽 표시가 없고 `secIdx`·`paraIdx`·`controlIdx`가 있고, 칸 길이 모두 표 칸으로 풀리며(글상자 길이면 뺌), 가리키는 컨트롤이 `Control::Picture`이고 `BehindText`가 아닌 것. 칸 길은 `cellPath`의 `controlIndex/cellIndex/cellParaIndex` → `CellStep{control, cell, para}`. `locked`는 보기 전용이면 참, 아니면 기준을 만들고(`ensure_base`, 못 만들면 보기 전용으로 바뀌고 모두 참) 잠금 질문.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn lists_body_and_cell_pictures_with_rects() {
    // picture_fixture: 쪽 0의 그림 수와 PicRef, 넣을 때 준 크기와 네모 px(HU/75, ±0.5), 칸 그림은 cell 길이 1.
}
#[test] fn placement_and_anchor() { /* 글자처럼·둘러싸기·글 위에 각각의 placement, anchor.offset = 컨트롤 글 자리 */ }
#[test] fn behind_text_and_header_pictures_are_not_listed() { /* SetPicture로 만들 수 없는 글 뒤는 rhwp 속성 JSON으로 직접 만든다 */ }
#[test] fn shape_and_textbox_pictures_are_not_listed() {}
#[test] fn locked_flags_follow_unit_lock() { /* locked_picture_fixture: 잠긴 단위 그림 locked, 열린 것 아님. 보기 전용 문서는 모두 locked */ }
#[test] fn out_of_range_page_is_empty_and_nine_pages_bad_args() {}
#[test] fn revision_matches_engine() {}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test picture_pages` → 실패 확인.
- [ ] **Step 3: 구현.** 쪽 하나에 그림 200개 넘으면 앞 200개(측정 문서에 적는다).
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy 통과. 쪽 목록 비용(조사 P2 문서 셋 첫 호출·다음 호출)을 재서 메모해 둔다(T7이 측정 문서에 옮긴다).
- [ ] **Step 5: 커밋** `핵심부: 쪽 그림 목록`

---

### Task 5: hwpx 저장 넓히기 — 새 그림 항목과 `content.hpf` 한 줄

M3a 뒤의 모양을 다시 읽고 맞출 것(`preserve/hwpx.rs`의 `Fixer`·`fix`·`item_for`·`merge`·`write_zip`, M3a가 보임을 `pub(super)`로 바꾼 것과 `inner_hwpx.rs`가 `Fixer`를 쓰는 길 — 단위 안 병합에서도 새 항목이 같은 길로 생긴다).

**Files:**
- Modify: `src/preserve/hwpx.rs`, `src/preserve/mod.rs`(`MergeReport.added_items`)
- Test: `tests/hwpx_picture_save.rs`(그림은 시험에서 rhwp로 직접 넣고 `EditJournal::touch` — T3을 기다리지 않는다), `hwpx.rs` 안 `#[cfg(test)]`(줄 끼우기 순수 함수)

**Interfaces:**
- Consumes: `Fixer`, `Package`, `write_zip`, `read_entry`.
- Produces: "저장 모형 — hwpx" 1~5. 순수 함수 `fn insert_manifest_items(hpf: &str, items: &[NewItem]) -> Result<String, PreserveError>`(`NewItem { id, href, media_type }`).

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn new_picture_in_hwpx_saves() {
    // testkit hwpx(그림 없음)에 PNG 넣기(본문 떠 있음, 글자처럼, 칸 안 셋 따로) → merge 받음 → 병합본을 다시 열어 그림 +1, 바이트 해시 = 넣은 PNG.
    // 출력 zip: O 항목은 순서·압축·바이트 그대로(raw 비교), 새 BinData 항목 하나가 끝에, content.hpf는 끼운 한 줄 밖 바이트가 O와 같다.
    assert_eq!(report.added_items.len(), 1);
}
#[test] fn picture_in_doc_that_has_pictures() { /* O에 image1이 있고 R1이 image1·image2로 다시 매김 → 새 id가 O id와 겹치지 않음(bitgeulN 또는 빈 id) */ }
#[test] fn same_bytes_as_original_reuses_item() { /* 조사 P3: 새 항목 없음, added_items 빔 */ }
#[test] fn two_new_pictures_same_bytes_add_one_item() {}
#[test] fn insert_undo_save_equals_original() { /* 넣고 지운 R1 → 병합본 == O 바이트 */ }
#[test] fn header_change_still_refused() { /* 머리 정보가 달라지는 고침 + 그림 → HeaderChanged */ }
#[test] fn manifest_line_follows_prefix_and_indent() {
    // insert_manifest_items: "<opf:manifest>\n  <opf:item …/>\n</opf:manifest>" → 새 줄이 "  <opf:item id=\"bitgeul1\" …/>\n"로 끝 태그 앞.
    // 접두어 없는 매니페스트, 한 줄짜리 매니페스트, 매니페스트 없음(Unsupported), id에 따옴표(Unsupported).
}
#[test] fn hwp_insert_still_saves() { /* 회귀: hwp 같은 시나리오는 지금처럼 받음 */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test hwpx_picture_save` → 실패 확인.
- [ ] **Step 3: 구현.** 새 항목 이름 고르기는 결정적(같은 입력이면 같은 출력). 새 항목은 병합 끝에 바이트 해시로 다시 확인한다(R1 경로를 다시 읽어 넣은 것과 같아야 함).
- [ ] **Step 4:** `cargo test --workspace --all-features`(특히 `hwpx_save`·`hwpx_fidelity`·`inner_hwpx`), clippy 통과.
- [ ] **Step 5: 커밋** `hwpx 저장: 새 그림 항목과 content.hpf 한 줄 더하기`

---

### Task 6: 저장 검증에 그림 해시

M3a 뒤의 모양을 다시 읽고 맞출 것(`preserve/verify.rs`의 `VerifyFailure`·`verify`, `session/save.rs`의 `save_one`에서 `verify_units` 다음 자리).

**Files:**
- Modify: `src/preserve/verify.rs`(`picture_walk`, `verify`가 기대 그림 열을 받음, `VerifyFailure::Pictures`), `src/preserve/mod.rs`(다시 내보내기), `src/engine/save.rs`(`SaveSnapshot.pictures`), `src/session/save.rs`(넘기기), `examples/`·`tests/`의 `verify` 부르는 곳(인자 하나 더)
- Test: `tests/picture_verify.rs`

**Interfaces:**
- Consumes: 모형 `bin_data_content`·`ImageAttr.bin_data_id`(rhwp `model::bin_data::content_index` pub(crate) model/bin_data.rs:389와 같은 규칙을 옮긴다), 도형 안 그림은 세지 않는다.
- Produces: `picture_walk`, `verify(preserved, r1, expected_text, expected_pictures)`.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn picture_walk_counts_body_and_cells_in_text_order() { /* picture_fixture: 본문 n개 + 칸 m개, 같은 바이트 둘은 같은 해시 둘 */ }
#[test] fn verify_catches_wrong_picture_bytes() {
    // 병합본의 BinData 하나를 다른 PNG로 바꾼 바이트 → VerifyFailure::Pictures{..}. 그림 하나 뺀 것 → Pictures.
}
#[test] fn save_session_reports_verify_failed_for_picture_mismatch() { /* 시험 고리로 병합본 그림을 바꿈 → SaveReason::VerifyFailed, 받은 파일 그대로 */ }
#[test] fn orphan_stream_in_original_is_not_counted() { /* hwp 지우기 뒤 고아 스트림: picture_walk는 참조된 것만 */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test picture_verify` → 실패 확인.
- [ ] **Step 3: 구현.** 기존 시험의 `verify` 부르는 곳은 `&[]`이 아니라 실제 열(`picture_walk(core)`)을 넘긴다.
- [ ] **Step 4:** `cargo test --workspace --all-features`(특히 `save_session`·`preserve`·`corpus_save` 컴파일), clippy 통과.
- [ ] **Step 5: 커밋** `저장 검증: 그림 수와 바이트 해시`

---

### Task 7: 표본 관문과 측정

**Files:**
- Create: `tests/picture_gate.rs`(`#[ignore]`), `Cargo.toml`(`[[test]] name = "picture_gate"`, testkit)
- Modify: `docs/dev/M3-측정.md`("그림 (M3c)" 절)

**Interfaces:**
- Consumes: 전부. 표본·조각·시간 한도는 `corpus_save.rs`와 같은 환경 변수(`BITGEUL_CORPUS_DIR`, `BITGEUL_CORPUS_SHARD`, `BITGEUL_CORPUS_DOC_SECS`). 도움 함수는 파일 안에 둔다.

- [ ] **Step 1: 관문 시험 쓰기** — 조사 P3 방식(확장자별 경로순, 10개마다 하나, 3MB 이하), 문서마다 별 스레드·시간 한도, **제품 길**(엔진 `apply`·`export_for_save`·`merge`·`verify_units`·`verify`).
  - Insert: 첫 열린 최상위 문단(그림 명령 잠금 질문이 열림, 구역 정의 문단은 건너뜀) 글 처음에 40×30 PNG 글자처럼. 저장 → 다시 열어 그림 +1, 새 그림 해시 = PNG.
  - Resize·Move: 열린 단위의 첫 떠 있는 그림을 절반 크기, dx·dy 750. 저장 → 다시 열어 그 그림 크기·오프셋.
  - Delete: 열린 단위의 첫 그림 지우기. 저장 → 다시 열어 그림 −1.
  - 찍는 것(번호와 숫자만): 형식별 시나리오별 시도 / 보기 전용 / 열린 문단 없음 / 고칠 때 막음(`PART_LOCKED`, 번호 밀림 따로) / 그릴 수 없음 / 통과 / `MergeFailed`(까닭별: `Unsupported`·`HeaderChanged`·`Locked`·`InnerConflict`·그 밖) / `VerifyFailed`(종류별) / 다시 연 그림 다름 / 패닉. 병합 시간 가운데 값.
  - **기준**(하나라도 어기면 실패): 다시 연 그림 다름 0, `VerifyFailed` 가운데 `Pictures` 0(병합이 잘못 받은 것), 패닉 0. hwp Insert 통과 ≥ 94/102(조사 값). hwpx는 재서 적고 막지 않는다.
- [ ] **Step 2: 조율자가 돌린다** — `cargo test --release -p bitgeul-core --all-features --test picture_gate -- --ignored --nocapture`(조각으로).
- [ ] **Step 3: 측정 문서** — `docs/dev/M3-측정.md`에 "그림 (M3c)" 절:

  | 형식 | 시나리오 | 시도 | 보기 전용 | 열린 문단 없음 | 고칠 때 막음 | 통과 | 병합 거절(까닭) | 검증 실패 | 병합 가운데 ms |
  |---|---|---|---|---|---|---|---|---|---|

  그리고 T4의 쪽 그림 목록 비용, 넣기→그려 보기 시간(testkit, 3MB 색 JPEG, 회색 잡음 JPEG 거절까지), 한계(칸 안 글자처럼 결과, 쪽당 200개, 한컴 확인 전 항목).
- [ ] **Step 4: 커밋** `그림: 표본 관문과 측정`

---

### Task 8: 가짜 백엔드의 그림 모형

**Files:**
- Modify: `ui/src/lib/backend.fake.ts`, `ui/src/lib/backend.fake.test.ts`

**Interfaces:**
- Consumes: T1 타입.
- Produces: 가짜 `picPut`(PNG IHDR·GIF·BMP 머리에서 크기, JPEG는 SOF0/SOF2에서, 그 밖 `PICTURE_FORMAT`, 20MB 넘음 `PICTURE_TOO_LARGE`), `docPictures`(쪽마다 그림: 가짜 문단 자리에서 네모를 계산, 잠긴 가짜 문단이면 `locked`), `doc_edit`의 그림 명령 셋(넣기는 가짜 문단에 그림, 기본 크기 = 원래 px를 종이 글 너비로 줄임, 되돌리기·다시 하기 포함, `EditResult.picture`), 시험 고리 `fake.failNextPicture(code)`.

- [ ] **Step 1: 시험 먼저**
```ts
test('picPut sniffs and names by content', async () => { /* 같은 바이트 두 번 → 같은 name, webp → PICTURE_FORMAT */ });
test('insert then docPictures lists it selected-ready', async () => { /* r.picture 와 목록의 at 이 같다 */ });
test('set and delete and undo', async () => {});
test('locked paragraph picture is locked and commands refuse', async () => {});
test('failNextPicture makes next insert reject with code', async () => {});
```
- [ ] **Step 2:** `pnpm -C ui test backend.fake` → 실패 확인. **Step 3: 구현.** **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 가짜 백엔드 그림 모형`

---

### Task 9: Tauri 껍데기 — 끌어 놓기 가르기와 파일 고르기

**Files:**
- Create: `src-tauri/src/pictures.rs`(`DropStore`, `is_picture_path`, `picture_dialog`, `pictures_from_drop`)
- Modify: `src-tauri/src/lib.rs`(`DragDrop::Drop`에서 가르기, 명령 둘 등록, `DropStore` 관리), `src-tauri/src/open.rs`(머리말 한 줄: 그림 경로는 pictures.rs), `ui/src/lib/native.ts`(+`native.test.ts`: `PICTURES_DROPPED`, `onPicturesDropped(cb)`)

**Interfaces:**
- Consumes: T2 `DocManager::put_picture_path`, `tauri_plugin_dialog`.
- Produces: "넣는 길" 1의 Rust 쪽. `fn is_picture_path(p: &Path) -> bool`(확장자 목록), `DropStore::{put(paths) -> u64, take(id) -> Option<Vec<PathBuf>>}`(60초, 8묶음, 가장 오래된 것부터 버림). 이벤트 좌표는 `position.to_logical(scale_factor)`. 결과의 `failed.name`은 파일 이름만.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn splits_pictures_from_documents() { /* ["a.hwp","b.PNG","c.webp","d.txt"] → 그림 [b, c], 문서 [a, d] */ }
#[test] fn drop_store_expires_and_caps() { /* 9번째 put → 첫 것 없음, 시각을 넘긴 take → None, take는 한 번만 */ }
#[test] fn pictures_from_drop_reads_through_core() {
    // Core에 testkit 문서를 열고, 임시 폴더 PNG·WebP를 put → take → put_picture_path: put 1, failed [{name:"c.webp", code:PictureFormat}]
}
```
```ts
test('onPicturesDropped is a no-op outside Tauri', () => {});
```
- [ ] **Step 2:** `cargo test -p bitgeul`, `pnpm -C ui test native` → 실패 확인. **Step 3: 구현.** **Step 4:** `cargo test --workspace --all-features`, clippy, `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `앱: 그림 끌어 놓기와 그림 고르기 창`

---

### Task 10: 화면 넣는 길 — 웹 끌어 놓기·붙여 넣기·`/그림`

**Files:**
- Create: `ui/src/lib/picture/pictureText.ts`(+test, 글귀 표), `ui/src/lib/picture/bytes.ts`(+test: `File`·`Blob` → `Uint8Array`, 그림 후보 거르기 `isPictureCandidate(name, type)`), `ui/src/lib/picture/insert.ts`(+test), `ui/src/lib/chrome/commands.ts`(+test)
- Modify: `ui/src/lib/edit/clipboard.ts`(+test: `clipboardPictures(e): File[]` — 글이 있으면 빈 배열)

**Interfaces:**
- Consumes: T8 가짜, `Backend.picPut`, `AppBackend.pictureDialog/picturesFromDrop`, `EditorSession.applyBatch`.
- Produces:
```ts
// picture/insert.ts
export interface InsertOutcome { inserted: PicRef[]; failed: { name: string; message: string }[] }
/** 올린 그림들을 at에 차례로 넣는다(그림마다 doc_edit 한 번). 하나가 실패하면 멈춘다. */
export async function insertPictures(ed: EditorSession, at: TextPos, infos: PicInfo[]): Promise<InsertOutcome>;
/** 파일들을 올리고 넣는다(웹 끌어 놓기·붙여 넣기·웹 /그림). */
export async function insertFiles(backend: Backend, ed: EditorSession, docId: DocId, at: TextPos, files: File[]): Promise<InsertOutcome>;
export function outcomeNotice(o: InsertOutcome): string | null; // 글귀 표
// chrome/commands.ts
export type BarCommand = { kind: 'picture' } | { kind: 'unknown'; name: string };
export function parseCommand(text: string): BarCommand;          // "그림" → picture
```
- [ ] **Step 1: 시험 먼저**
```ts
test('isPictureCandidate by name or type', () => { /* a.PNG, x(type image/jpeg) 예; a.hwp 아니오; a.webp 예(핵심부가 거절하도록) */ });
test('clipboard text wins over picture', () => {});
test('insertPictures keeps order and stops at first failure', async () => { /* 가짜 failNextPicture → inserted 1, failed 1 */ });
test('drop_rejects_by_content_not_extension', async () => { /* .png 이름의 WebP 바이트 → PICTURE_FORMAT 글귀 */ });
test('outcomeNotice texts', () => { /* 모두 됨 → null, 일부 → "그림 2개를 넣었습니다. 1개는 넣지 못했습니다. …" */ });
test('parseCommand', () => { expect(parseCommand('그림')).toEqual({ kind: 'picture' }); expect(parseCommand('표')).toEqual({ kind: 'unknown', name: '표' }); });
```
- [ ] **Step 2:** `pnpm -C ui test picture clipboard commands` → 실패 확인. **Step 3: 구현.** **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 그림 넣는 길(끌어 놓기·붙여 넣기·/그림)`

---

### Task 11: 고르기 덧그림·손잡이·끌기

**Files:**
- Create: `ui/src/lib/picture/pictureSession.svelte.ts`(+test), `ui/src/lib/picture/handles.ts`(+test), `ui/src/lib/picture/PictureOverlay.svelte`(+test)
- Modify: `ui/src/lib/theme/theme.ts`(+`theme.test.ts`: `--pic-edge`, `--pic-handle`, `--pic-handle-edge`, `--pic-preview`, `--pic-locked`), `ui/src/lib/edit/geometry.ts`(+test: `picBox(places, item)`)

**Interfaces:**
- Consumes: T8 가짜, `geometry.ts`, `EditorSession`(revision, `quiet`, `applyBatch`).
- Produces:
```ts
// picture/handles.ts
export type Handle = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';
/** 끌기 결과 네모(쪽 px). 모서리는 시작 비율 유지, 변은 한 축, 가장 작게 PICTURE_MIN_PX. inline이면 왼쪽 위 고정. */
export function resize(start: Rect, h: Handle, dx: number, dy: number, inline: boolean): Rect;
/** 몸통 끌기(떠 있는 그림만). 쪽 네모 안으로 자른다. */
export function move(start: Rect, dx: number, dy: number, page: { width: number; height: number }): Rect;
/** 시작·끝 네모 → SetPicture(바뀐 것만, HU 반올림). 바뀐 것이 없으면 null. */
export function toCommand(target: PicRef, start: Rect, end: Rect, inline: boolean): EditCmd | null;
// picture/pictureSession.svelte.ts
export class PictureSession {
  items: Map<number, PicItem[]>;  selected: PicItem | null;  drag: { kind: 'move' | Handle; rect: Rect } | null;
  constructor(backend: Backend, docId: DocId);
  want(pages: number[], revision: number): void;      // 보이는 쪽 ±1, 수정 번호가 바뀌면 다시
  pick(page: number, x: number, y: number): PicItem | null;  // z 큰 것, 같으면 뒤 것
  select(at: PicRef | null): void;                    // 목록이 다시 오면 같은 PicRef로 다시 잡음, 없으면 풀림
  beginDrag(kind, x, y, editorRevision: number): void; dragTo(x, y): void;
  endDrag(ed: EditorSession): Promise<void>;          // 수정 번호가 그대로이고 ed.quiet일 때만 보냄
  remove(ed: EditorSession): Promise<void>; setPlacement(ed, p: Placement): Promise<void>; natural(ed): Promise<void>;
}
```
  `PictureOverlay.svelte`: 골라진 그림의 테·손잡이 8개(`role="button"`, 이름표 글귀), 끄는 동안 미리 보기 네모, 잠긴 그림은 점선 테+자물쇠. 손잡이·몸통의 `pointerdown`은 편집면으로 올라가지 않게 요소에 직접 막는다(FindOverlay `guard`와 같은 방법). 움직임 줄이기에서도 미리 보기는 그대로(꾸밈 움직임 없음).

- [ ] **Step 1: 시험 먼저**
```ts
test('corner keeps ratio, edge one axis, min 8px', () => {});
test('inline resize anchors top-left even from nw handle', () => {});
test('move clamps to page', () => {});
test('toCommand rounds to HU and omits unchanged', () => { /* 끝 = 시작 → null; 이동만 → width/height null, dx/dy */ });
test('pick prefers higher z then later item', () => {});
test('reselects same PicRef after refresh, clears when gone', async () => {});
test('drag commit is dropped when revision moved', async () => { /* beginDrag(rev 3) → 가짜 편집으로 rev 4 → endDrag → doc_edit 안 보냄, want 다시 */ });
test('locked picture shows lock and no handles', () => { /* PictureOverlay 렌더: 손잡이 0, data-locked */ });
```
- [ ] **Step 2:** `pnpm -C ui test picture geometry theme` → 실패 확인. **Step 3: 구현.** **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 그림 고르기 덧그림과 손잡이`

---

### Task 12: 맥락 도구 틀과 그림 도구

**Files:**
- Create: `ui/src/lib/chrome/ContextTool.svelte`(+test), `ui/src/lib/chrome/contextTool.ts`(+test), `ui/src/lib/picture/pictureTools.ts`(+test)

**Interfaces:**
- Consumes: 테마 토큰(`--glass-pill`, `--stroke-*`, `--glass-shadow`, `--text`, `--accent`), 글귀 표.
- Produces:
```ts
// chrome/contextTool.ts (틀: 내용 모름)
export interface ToolItem { id: string; label: string; pressed?: boolean; disabled?: boolean; danger?: boolean }
/** 고른 네모(스크롤 내용 px) 위에 띠를 둔다. 위에 자리가 없으면 아래, 보이는 영역 안으로 가로 자름. */
export function placeTool(anchor: Rect, tool: { width: number; height: number }, view: Rect, gap?: number): { left: number; top: number; below: boolean };
export function nextIndex(items: ToolItem[], i: number, key: 'ArrowLeft' | 'ArrowRight' | 'Home' | 'End'): number; // 꺼진 항목 건너뜀, 끝에서 돌아감
// chrome/ContextTool.svelte props: { anchor: Rect; view: Rect; label: string; items: ToolItem[]; onpick(id): void; onexit(): void }
//   export function focusFirst(): void   (Tab으로 들어올 때)
// picture/pictureTools.ts (내용)
export function pictureTools(item: PicItem): ToolItem[]; // 다섯 항목, 지금 배치 pressed, 원래 크기는 natural 없으면 disabled, 지우기 danger
export function pictureAction(id: string): { placement: Placement } | { natural: true } | { remove: true };
```
- [ ] **Step 1: 시험 먼저**
```ts
test('placeTool above, flips below, clamps horizontally', () => {});
test('nextIndex skips disabled and wraps', () => {});
test('ContextTool keyboard: arrows move, Enter picks, Esc exits, one tab stop', async () => { /* role=toolbar, aria-label, aria-pressed */ });
test('pictureTools marks current placement and disables natural without size', () => {});
```
- [ ] **Step 2:** `pnpm -C ui test contextTool ContextTool pictureTools` → 실패 확인. **Step 3: 구현.** **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 맥락 도구 틀과 그림 도구`

---

### Task 13: 화면 잇기

**Files:**
- Modify: `ui/src/lib/view/DocView.svelte`(탭마다 `PictureSession`, `PictureOverlay`·`ContextTool` 놓기, 보이는 쪽 알려 주기, HTML5 `dragover`/`drop`, `export function dropAt(clientX, clientY)`·`insertAtCaret(files | infos)`), `ui/src/lib/edit/EditSurface.svelte`(+test: `onpick` 고리 — 누른 점이 그림이면 글 자리로 가지 않음, 그림이 골라졌을 때 Delete·Backspace·Esc·Tab, 글자를 치면 고르기 풀기, `onpaste`에서 그림 파일), `ui/src/lib/edit/editor.svelte.ts`(+test: `applyBatch` 결과의 `picture`를 돌려줌), `ui/src/lib/chrome/inputMode.ts`(placeholder 글귀), `ui/src/App.svelte`(명령 방식 Enter → `parseCommand` → `/그림`: 앱 `pictureDialog`, 브라우저 숨긴 input. `onPicturesDropped` 구독: 문서 없음·보기 전용 알림, 아니면 `docView.dropAt`. 알림은 `say`)

**Interfaces:**
- Consumes: T9 `onPicturesDropped`, T10 전부, T11 전부, T12 전부.
- Produces: "화면 모형" 전체 동작. 고른 그림이 있을 때 맥락 도구가 떠 있고, Tab 한 번에 도구 첫 항목, Esc로 그림 고르기로 돌아옴, Esc 한 번 더 = 고르기 풀기.

- [ ] **Step 1: 시험 먼저**(가짜 백엔드, Vitest + 테스트 라이브러리)
```ts
test('click on picture selects it without moving caret', async () => {});
test('Delete removes selected picture; undo brings it back selected-less', async () => {});
test('Esc puts caret at picture anchor', async () => {});
test('typing clears picture selection and types at caret', async () => {});
test('Tab enters tool, Enter on 둘러싸기 sends SetPicture placement wrap', async () => {});
test('paste with picture only inserts at caret and selects it', async () => {});
test('/그림 in browser opens hidden file input; unknown command shows notice', async () => {});
test('pictures dropped without doc shows notice', async () => { /* onPicturesDropped 흉내 */ });
test('view-only doc: drop shows not-editable notice and no upload', async () => {});
```
- [ ] **Step 2:** `pnpm -C ui test` → 실패 확인. **Step 3: 구현.** **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 그림 넣기·고르기·도구 잇기`

---

### Task 14: e2e, 한컴 확인 꾸러미, 문서

M3a 뒤의 모양을 다시 읽고 맞출 것(`testkit.rs`의 `write_e2e_fixtures` 목록, `examples/m3a_hancom.rs`의 틀).

**Files:**
- Create: `ui/e2e/picture.spec.ts`, `crates/bitgeul-core/examples/m3c_hancom.rs`(`[[example]]`, testkit)
- Modify: `crates/bitgeul-core/src/testkit.rs`(e2e 문서: `pictures.hwp`·`pictures.hwpx` — 본문 그림·칸 그림·잠긴 단위 그림, 그림 PNG·WebP 바이트 파일은 e2e가 실행 때 만든다), `ui/e2e/fixtures.ts`(드롭·붙여 넣기 도움 함수), `README.md`, `docs/기술문서.md`, `docs/dev/M3-측정.md`(꾸러미 안내 줄)

**Interfaces:**
- Consumes: 전부.

- [ ] **Step 1: e2e** — hwp·hwpx 둘 다(`for (const ext of ['hwp', 'hwpx'])`), 개발 서버 길.
```ts
test(`${ext}: drop png on paper inserts inline at drop point and selects it`, async ({ page }) => {
  // DataTransfer + File(png bytes)로 종이 위 drop → 손잡이 8개 보임, 알약 저장됨 → 다시 열면 그림 +1.
});
test(`${ext}: paste picture from clipboard`, async ({ page }) => { /* ClipboardEvent('paste', {clipboardData}) 파일만 */ });
test(`${ext}: /그림 opens file chooser`, async ({ page }) => { /* waitForEvent('filechooser') → setFiles */ });
test(`${ext}: resize with corner keeps ratio, move floating, placement buttons, delete, undo`, async ({ page }) => {});
test(`${ext}: page grows and shrinks with undo`, async ({ page }) => {});
test(`${ext}: locked picture shows lock, no handles, notice`, async ({ page }) => {});
test(`${ext}: webp is refused with notice and document unchanged`, async ({ page }) => {});
test(`${ext}: keyboard only — Tab to tool, arrows, Enter, Esc`, async ({ page }) => {});
```
- [ ] **Step 2: 한컴 확인 꾸러미** — `m3c_hancom <나갈 폴더>`: testkit 문서(그림 없는 것, 그림 있는 것)로 hwp·hwpx × {글자처럼, 둘러싸기, 글 위에, 표 칸 안, 크기 바꾼 것, 옮긴 것, 지운 것, 같은 그림 둘}을 제품 길(`apply` → `export_for_save` → `merge` → `verify`)로 만들어 쓰고, `한컴확인-안내.txt`에 파일마다 "볼 것"(같은 자리·같은 크기, 지운 것은 흔적 없음, 받은 문서의 나머지 서식 그대로, hwp 지운 파일의 고아 묶음 스트림이 한컴에서 문제를 내지 않는지, hwpx 새 항목이 `META-INF/manifest.xml` 없이 열리는지)을 적는다. 꾸러미는 조율자가 만들어 사용자에게 건넨다.
- [ ] **Step 3: 문서** — README "지금 되는 것"에 `- 그림 넣기: 종이에 끌어다 놓거나 붙여 넣거나 /그림으로 고릅니다. 그림을 눌러 손잡이로 크기를 맞추고, 끌어 옮기고, 곁에 뜨는 도구로 글자처럼·둘러싸기·글 위에를 고르거나 지웁니다. PNG·JPG·GIF·BMP, 20MB까지.` "아직 안 되는 것"에 `그림 자르기·돌리기·캡션, 그림 바꾸기, 도형·글상자 안 그림, 글 뒤 그림 고르기, 쪽을 넘겨 옮기기`. 기술문서 156행 절에 "hwpx에 새 그림을 넣으면 그 바이트 항목과 content.hpf 한 줄만 더하고 다른 항목은 그대로 옮긴다, 검증이 그림 바이트 해시를 본다" 한 문단, 41행 덧그림 층 설명에 "골라진 그림의 테·손잡이·끌기 미리 보기"를 더한다.
- [ ] **Step 4:** `pnpm -C ui e2e picture`, `cargo test --workspace --all-features`, clippy, `pnpm -C ui check && pnpm -C ui test` 통과(조율자가 돌린다).
- [ ] **Step 5: 커밋** `그림: e2e 장면, 한컴 확인 꾸러미, 안내 글`

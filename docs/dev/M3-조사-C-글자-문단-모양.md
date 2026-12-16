# 조사 C: 글자·문단 모양과 스타일

규칙: 표본 문서는 이름 없이 번호(확장자별 경로순)로만 쓴다. 숫자는 모두 이번에 잰 값이다(release). 짐작은 짐작이라고 적는다.

- 조사 코드: `docs/dev/probes/format_spike.rs`(참고용, 빌드에 넣지 않는다. 약 1640줄, `#![cfg(feature = "testkit")]`, 시험은 모두 `#[ignore]`). 돌리려면 `crates/bitgeul-core/tests/`에 복사한다. 묶어 세는 스크립트는 `docs/dev/probes/format_agg.py`. 제품 코드는 고치지 않았다. 본문의 `format_spike.rs:줄`은 이 파일의 줄이고, 제품 코드의 `파일:줄`은 조사 때의 main(`0914f70`) 기준이다. `rhwp/`는 `rhwp-0.9.2/src/`를 뜻한다.
- 표본: `BITGEUL_CORPUS_DIR`에서 10개마다 하나(`BITGEUL_SPIKE_STRIDE=10`). 느린 hwp #222, hwpx #791은 건너뛰었다. 문서마다 시간 제한을 두었다.
- 결과 원자료(tsv)는 저장소에 넣지 않았다. 다시 만들려면 아래 명령을 돌린다(`BITGEUL_SPIKE_OUT=<결과 폴더>`).

## 돌린 명령

모든 명령 앞에 `export CARGO_PROFILE_DEV_DEBUG=0 BITGEUL_CORPUS_DIR=… BITGEUL_SPIKE_OUT=<결과 폴더>`를 붙였다.

```
cargo test --release -j2 -p bitgeul-core --all-features --test format_spike -- --ignored --nocapture c1_testkit
cargo test ... c1_read_props
cargo test ... c1_find_big
BITGEUL_SPIKE_BIG=hwp:627,hwp:324,hwpx:0,hwpx:194 cargo test ... c1_cost
cargo test ... c2_undo
BITGEUL_SPIKE_STRIDE=10 cargo test ... c3_corpus_hwp c3_corpus_hwpx   (약 420초)
BITGEUL_SPIKE_IDX=370,390,180,690,950 cargo test ... c3_style_pages
python3 docs/dev/probes/format_agg.py <결과 폴더>/c3_hwp-all.tsv <결과 폴더>/c3_hwpx-all.tsv
```

## 다시 확인한 것 (조율자, 2026-12-16)

| 무엇 | 어떻게 | 결과 |
|---|---|---|
| C3 표본 결과 | 표본 절반 조각(`BITGEUL_CORPUS_SHARD=2/4`, 간격 10)을 따로 다시 돌려, 시간 열을 뺀 모든 열을 줄 단위로 견줌 | hwp 문서 26개·고침 144줄, hwpx 문서 28개·고침 189줄 — 다른 줄 0 |
| C2 되돌리기 | `c2_undo` 다시 실행 | 통과, 출력 같음 |
| 제품 코드 | 조사 가지의 main 대비 차이 | `tests/format_spike.rs` 하나뿐 |
| 저장을 막는 자리 | `preserve/hwpx.rs`의 `merge`에서 R1 `header.xml`이 기준의 것과 다르면 `HeaderChanged` | 코드에서 확인 |

---

## C1. rhwp에서 모양을 바꾸는 API

### 확인한 것

**본문 글자 모양** (`rhwp/document_core/commands/formatting.rs`)
- `apply_char_format_native(sec, para, start, end, json)` :1243. 범위는 문단 안 글자 위치(char offset)이고 끝은 포함하지 않는다. 내부에서 `apply_char_mods_to_paragraph` :2663을 부른다. 바뀐 값마다 `find_or_create_char_shape`(`rhwp/model/document.rs:782`)를 부른다. 이 함수는 값이 같은 모양이 있으면 그것을 다시 쓰고, 없으면 끝에 하나 붙이고 `raw_stream_dirty=true`로 둔다.
- `set_char_shape_id_native` :1324: id를 바로 지정한다.
- 줄을 다시 나눌지는 `char_shape_mods_affect_text_flow` :18이 정한다. 굵게·기울임·색은 다시 나누지 않는다. 크기·글꼴·장평·자간·상대크기는 다시 나눈다.
- JSON 키는 `parse_char_shape_mods`(`rhwp/document_core/helpers.rs:343`)에 있다.
  - `bold`, `italic`, `underline`, `strikethrough`
  - `fontSize`: HWPUNIT, 1/100pt. 10pt면 1000이다.
  - `fontId`, `fontName`
  - `textColor`: `"#rrggbb"`, 안에서 BGR로 바꾼다.
  - `shadeColor`, `underlineType`(Bottom/Top), `underlineColor`, `underlineShape`, `strikeShape`
  - `outlineType`, `shadowType`, `emboss`, `engrave`, `subscript`, `superscript`, `emphasisDot`, `kerning`
  - 7개 언어별 배열: `fontIds`, `ratios`(장평), `spacings`(자간), `relativeSizes`, `charOffsets`
- 없는 글꼴은 `fontName`으로 준다. 이 값은 `resolve_font_name_mods` :1207 → `find_or_register_font_ids`(`rhwp/document_core/html_import/inline_content.rs:478`)로 넘어간다. 언어 7칸에 글꼴을 하나씩 등록하고 `raw_stream_dirty`를 켠다. `find_or_create_font_id_native` :1093도 있다.

**본문 문단 모양**
- `apply_para_format_native(sec, para, json)` :1752와 `set_para_shape_id_native` :1902가 있다. 값이 같은 모양은 `find_or_create_para_shape`(`model/document.rs:826`)가 찾아서 다시 쓴다.
- JSON 키는 `parse_para_shape_mods`(`helpers.rs:620`)에 있다.
  - `alignment`: left, right, center, justify, distribute, split
  - `lineSpacing`, `lineSpacingType`: Percent, Fixed, SpaceOnly, Minimum
  - `indent`, `marginLeft`, `marginRight`, `spacingBefore`, `spacingAfter`: HWPUNIT
  - `headType`: None, Outline, Number, Bullet
  - `paraLevel`, `numberingId`, `widowOrphan`, `keepWithNext`, `keepLines`, `pageBreakBefore` 등
- 새 글머리표는 `create_bullet_native(json, image) -> u16`(`rhwp/document_core/commands/bullet_create.rs:51`)로 만든다.

**스타일**
- `apply_style_native(sec, para, style_id)` :2441. 스타일의 문단 모양은 `resolve_style_para_shape_id` :2278로 고른다. 끝에 `reflow_body_paragraph` :2354를 부르는데(:2487, :2524), 이 함수는 line_segs를 지운다. C3에서 이것이 쪽 수 문제를 일으켰다.
- 표 칸용으로 `apply_cell_style_native` :2535가 있다.
- 스타일 목록: wasm 쪽에만 `get_style_list`(`rhwp/wasm_api.rs:9164`)가 있다. 네이티브에서는 `doc_info.styles`의 `local_name`, `style_type`, `para_shape_id`, `char_shape_id`를 바로 읽어야 한다.

**표 칸**
- `apply_char_format_in_cell_native(sec, parent, control, cell, cell_para, start, end, json)` :1435
- `apply_char_format_in_cell_by_path` :1535, `get_cell_char_properties_at_by_path` :1611, `set_char_shape_id_in_cell_by_path` :1627
- `apply_para_format_in_cell_native` :1982, `set_cell_para_shape_id_native` :2131
- `rhwp/document_core/commands/paragraph_format_path.rs`: :32 읽기, :52 적용, :110 id 지정
- 칸에서 굵게와 가운데를 시험했다(testkit 표 칸 0, 문단 0). 둘 다 적용됐고 메모리 값도 맞았다. 저장 결과는 hwp 제품 ok에 값이 남았다. hwpx 제품은 HeaderChanged였고, 스파이크 규칙으로는 ok에 값이 남았다(`c2_undo.tsv` "칸" 줄).

**현재 값 읽기**
- `get_char_properties_at_native(sec, para, offset)` :275는 한 위치만 읽는다. 칸용은 :294다. 돌려주는 JSON(`build_char_properties_json` :433) 키는 fontFamily, fontSize(1000), bold, italic, underline, …, charShapeId, fontFamilies, ratios, spacings 등이다(`c1_read_props` 출력).
- `get_para_properties_at_native` :316(칸용 :412)은 `build_para_properties_json` :860을 쓴다. 값 예: alignment "justify", lineSpacing 160.0, lineSpacingType "Percent". marginLeft와 indent는 계산한 실수값이다. 원래 HWPUNIT 값은 `*Raw`, 화면 값은 `*Px`(hwpunit/2에서 계산)에 있다.
- 구간 글자 모양: `get_char_shape_runs_native`(`rhwp/document_core/commands/formatting_runs.rs:54`)가 `[{"startOffset","endOffset","charShapeId"}]`를 준다. 칸용은 :72다.
- 섞인 구간: rhwp에 "섞임"을 알려 주는 API는 없다. 구간 runs와 `doc_info.char_shapes`를 우리 쪽에서 비교해야 한다.

**testkit 항목별 결과** (`c1_testkit.tsv`, hwp/hwpx 각 1문서, 120쪽)

| 항목 | 적용·R1 값 | hwp 제품 저장 | hwp 머리 R0'→R1 | hwpx 제품 | hwpx 스파이크 |
|---|---|---|---|---|---|
| 굵게, 기울임, 밑줄, 크기, 색, 자간, 장평 | 모두 1 | ok, 값 남음 | +CHAR_SHAPE 1, 덧붙기만 | HeaderChanged | ok, 값 남음 (charPr+1) |
| 있는 글꼴 | 1 | ok | 같음 | ok | – |
| 없는 글꼴 | 1 | ok | +CHAR_SHAPE 1, +FACE_NAME 7 | HeaderChanged | ok (font#0..6 각 +1) |
| 가운데, 줄간격 %, 줄간격 고정, 왼·오른 여백, 첫줄 들여쓰기, 문단 위·아래 | 1 | ok | +PARA_SHAPE 1 | HeaderChanged | ok (paraPr+1) |
| 번호(headType) | 1 | ok | +PARA_SHAPE 1 | HeaderChanged | ok |
| 기존 글머리표 | na (testkit에 글머리표 0개) | – | – | – | – |
| 새 글머리표 (`create_bullet_native`) | 1 | ok | +BULLET 1, +PARA_SHAPE 1 | HeaderChanged | 거절: "표 밖 다름" (O에 bullets 묶음이 없음) |
| 스타일 | 1 | ok | 같음 | ok | – |

ID_MAPPINGS는 개수만 바뀌어 "−1 +1"로 잡힌다.

**비용** (`c1_cost.tsv`, release 빌드, 다른 작업과 기계를 함께 쓰는 상태)

| 문서 | 쪽 | 열기 | 한 문단 굵게 | 한 문단 크기 | 문서 전체 굵게 (문단 수) + 묶음 끝 |
|---|---|---|---|---|---|
| testkit hwp | 120 | 26ms | 21ms | 21ms | 1200문단 61ms + 19ms |
| testkit hwpx | 120 | 29ms | 23ms | 27ms | 73ms + 19ms |
| hwp #627 | 313 | 383ms | 208ms | 202ms | 2131문단 2607ms + 139ms |
| hwp #324 | 205 | 746ms | 5ms | – | 1072문단 1649ms + 245ms |
| hwpx #0 | 383 | 640ms | 40ms | 47ms | 1833문단 20838ms + 215ms |
| hwpx #194 | 140 | 237ms | 71ms | – | 813문단 1933ms + 98ms |

- `after_change`는 0~2ms였다. 쪽 수는 바뀌지 않았다.
- 큰 표본은 `c1_find_big`이 쪽 수로 골랐다.

### 짐작
- 문서 전체에 적용하는 비용은 문단마다 apply를 부르기 때문에 생긴다(문단 하나에 수 ms~11ms). hwpx #0이 20.8초나 걸린 까닭은 재보지 않았다. 문단마다 다시 나누거나 페이지를 다시 짜는 것 같다.
- 굵게를 해도 줄을 다시 나누지 않는다(:18). 그래서 굵은 글씨가 넓어져도 줄바꿈이 한컴과 어긋날 수 있다.

### 확인하지 못한 것
- 기존 글머리표 적용: testkit에 글머리표가 없었다.
- 칸 안 스타일 적용, 머리말·꼬리말·각주 안 적용.
- 문서 전체 적용에서 쪽 수 말고 다른 값이 바뀌는지.

---

## C2. 되돌리기 설계

### 확인한 것 (`c2_undo.tsv`, testkit hwp/hwpx)
- **저장한 것**: 문단 전체 runs(`get_char_shape_runs_native`), `para_shape_id`, `style_id`.
- **되돌리는 법**:
  - runs는 `set_char_shape_runs_native`(`formatting_runs.rs:86`)로 되돌린다. 우리 코드의 `Undo::Unreplace`가 이미 같은 짝을 쓴다(`engine/edit.rs:291`, :680-705).
  - 문단 모양은 `set_para_shape_id_native`로 되돌린다.
  - style_id를 바꾸는 네이티브 setter는 없다. 그래서 모델을 바로 고치고 구역 raw_stream=None으로 두었다.
- **결과**:
  - 굵게, 없는 글꼴, 가운데: 되돌린 뒤 단위가 R0'와 같았다(hwp, hwpx 모두). 다시하기(after-runs 재지정)도 됐다.
  - 스타일: 되돌린 뒤 단위가 줄배치(line seg)만 다르고, 그것을 빼면 같았다.
- **남는 모양**: 되돌려도 늘어난 모양이 문서에 남는다. 글자 모양 7→8, 문단 모양 20→21, 글꼴 2→3.
  - hwp: 저장은 받았다. 다만 저장본이 O와 다르다(docinfo_original=false, verify 통과).
  - hwpx: HeaderChanged로 막혔다.
  - 스타일처럼 새 모양이 없을 때는 hwpx 저장본이 O와 같았다.

### 짐작
- 되돌린 뒤 저장본을 O와 같게 하려면 두 길이 있다. 저장할 때 "덧붙었는데 아무도 쓰지 않는 꼬리 모양"을 잘라 내거나, 되돌리기가 모델의 모양 표 길이까지 되돌려야 한다. 표 길이를 되돌리면 다시하기에서 id가 어긋날 수 있다. 그래서 저장 때 잘라 내는 쪽이 안전해 보인다.

### 확인하지 못한 것
- 여러 문단에 걸친 묶음 되돌리기, 글 입력과 섞인 되돌리기.

---

## C3. 표본 대조 (가장 중요)

조건: 10개마다 하나(stride 10). 잠기지 않은 첫 본문 문단의 앞 최대 4글자를 고쳤다. 제품 `preserve::merge`와 `verify`를 쓰고, 저장본을 다시 열어 값을 확인했다.

### 확인한 것

**문서 수** (`c3_agg.txt`)

| 형식 | 전체 | 준비됨 | 기준없음 | 열린 문단 없음 | 시간 초과 |
|---|---|---|---|---|---|
| hwp | 106 | 78 | 6 | 22 | – |
| hwpx | 113 | 81 | 7 | 23 | 1 |

"열린 문단 없음"은 모두 최상위 글 문단이 0개였다. 글이 표나 개체 안에만 있는 문서다.

**hwp 제품 결과** (준비된 78개)

| 고침 | 받음 | 그 밖 |
|---|---|---|
| 굵게, 크기, 색, 없는 글꼴, 가운데, 줄간격 | 각 76 | Unsupported 1 (#510), Parse 1 (#1000, R1 DocInfo를 읽지 못함) |
| 있는 글꼴 | 74 | na 2 |
| 스타일 | 52 | verify:PageCount 13, na 11 |

- 받은 경우는 모두 저장본에 값이 남았다. 다른 단위(내용 기준)는 모두 1개였다.
- 바뀐 스트림은 Section0(또는 Section1)과 DocInfo뿐이었다. 크기와 있는 글꼴은 기존 모양을 다시 쓴 경우가 있어 Section만 바뀐 문서가 각각 10개, 25개다.
- R0'→R1 DocInfo는 덧붙기만이었다. 예외는 굵게 2건(#260, #650)으로 "덧붙기만=false"였는데, 저장과 verify는 통과했다.
- 저장본 DocInfo를 O와 비교하면:
  - 글자 고침: +CHAR_SHAPE 1~2, ID_MAPPINGS 교체
  - 없는 글꼴: +FACE_NAME 7
  - 있는 글꼴: 일부 언어 칸에 그 글꼴이 없으면 +FACE_NAME 1~6 (11건)
  - 문단 고침: +PARA_SHAPE 1
- hwp가 받는 까닭: `preserve/hwp.rs:309` `merge_docinfo`가 O·R0' 레코드 구조가 같은지 본다(:318-319, 다르면 HeaderChanged). 그다음 R0'↔R1 레코드를 맞춘다(:324). 맞은 것은 O 바이트, 안 맞은 것(덧붙은 것)은 R1 바이트를 쓴다. tag16은 늘 O를 쓴다. 그래서 덧붙은 CHAR_SHAPE/PARA_SHAPE/FACE_NAME/BULLET은 이미 받는다.
- 잠긴 문단 굵게: Locked 13, 잠긴 문단 없음 64, Unsupported 1. 근거는 `preserve/hwp.rs:271`, :286.

**hwpx 제품 결과** (준비된 81개)

| 고침 | ok | HeaderChanged | na |
|---|---|---|---|
| 굵게 | 12 | 69 | – |
| 크기 | 4 | 77 | – |
| 색 | 2 | 79 | – |
| 없는 글꼴 | 0 | 81 | – |
| 있는 글꼴 | 28 | 38 | 15 |
| 가운데 | 5 | 76 | – |
| 줄간격 | 0 | 81 | – |
| 스타일 | 66 | – | 15 |

- 막는 곳은 `preserve/hwpx.rs:1006-1007`이다. R1 header.xml이 R0' 머리(docinfo_r0)와 다르면 바로 HeaderChanged다. ok는 같은 모양이 이미 있어 머리가 바뀌지 않은 경우뿐이다.
- R0'→R1 header.xml 변화: 늘 "같음" 아니면 "끝에 덧붙기"였다. 예외는 새 글꼴 11건의 "표 구성 다름"(새 fontface)이다.
- O와 R0'의 id 목록은 이 표본에서 늘 같았다.

**스파이크: hwpx 덧붙기 규칙** (`format_spike.rs:742` `hx_augment`, :707 `fix_prefixes`, :792 `zip_replace_header`)
- 규칙:
  - O와 R0'의 표 키와 id 목록이 같아야 한다.
  - R1에서 덧붙은 요소만 O 머리의 같은 표 마지막 요소 뒤에 끼운다.
  - itemCnt와 fontCnt를 올린다.
  - 접두어는 O의 같은 URI 접두어로 바꾼다.
  - 이렇게 만든 O'를 docinfo_r0로 둔 복제 PreserveBase에 넣고 제품 merge/verify를 돌린다.
- 결과 (ok이고 다시 열어 값 남음):

| 고침 | 결과 |
|---|---|
| 굵게 | 69/69 |
| 크기 | 77/77 |
| 색 | 79/79 |
| 없는 글꼴 | 70/81 (11건은 "표 구성 다름"으로 거절) |
| 있는 글꼴 | 38/38 |
| 가운데 | 76/76 |
| 줄간격 | 81/81 |

- 바뀐 항목은 header.xml과 구역 하나뿐이었다. 내용이 다른 단위는 1개였다.
- 잠긴 문단 굵게: 스파이크로는 Locked 27(`preserve/hwpx.rs:1190`, :1220). 제품으로는 Locked 2, 나머지 HeaderChanged.
- 머리 참조 검사(`check_header_refs` :1089/:1295, `placed_by_id` :1276)는 덧붙인 id를 받아들였다.

**스타일이 쪽 수 검사에서 막힌 까닭** (`c3_style_pages.tsv`, #370, #390, #180, #690, #950)
- `apply_style_native`가 고친 문단 첫 줄의 vpos를 0으로 되돌리고 tag 31번 비트를 켠다. 예: (22282, 393216) → (0, 2147876864).
- 그 단위를 O에 붙이면 R1이나 O보다 1쪽 늘어난다.
- 같은 merge에서 `EditedLineSeg::Strip`을 쓰면 5/5 모두 쪽 수가 맞았다.

**rhwp가 새로 쓴 모양이 O의 기준 모양과 다른 점** (`format_spike.rs:986` `shape_diff`)
- hwp CHAR_SHAPE (굵게):
  - 66건은 46번 바이트(속성)만 달랐다. 5건은 [46, 48]이 달랐다.
  - 일부 레코드는 rhwp가 더 긴 형태로 쓴다. 68/70 → 74바이트, 54/42/46 → 58바이트.
- hwpx:
  - shadeColor "none" → "#FFFFFFFF": 약 76문서
  - underline/outline shape "3D" → NONE: 11문서
  - paraPr textDir LTR/AUTO 빠짐: 18문서
  - hp:switch/case 덩이 빠짐: 1문서
  - ns0 같은 다른 접두어를 쓰는 머리: 2문서 (접두어 바꾸기로 처리됨)

**rhwp가 번호를 다시 매기거나 합치는가**
- 새 모양은 늘 끝에 붙었다. 기존 id를 다시 매기지는 않았다. 근거는 `model/document.rs:782`/:826의 `push`와 덧붙기만 결과다.
- 값이 같은 모양은 다시 썼다(합치기). 다만 기존 표 안의 중복을 정리하지는 않았다.
- 비교는 raw_data를 뺀 PartialEq(`model/style.rs:276`, :423)로 한다. 그래서 O에서 raw만 다른 모양도 "같다"고 보고 다시 쓴다.

### 짐작
- 굵게 2건의 덧붙기만=false는 정렬 맞추기(`format_spike.rs:310`)에서 생긴 것 같다. 저장본 검사는 통과했다.
- hwpx 표현 차이(shadeColor 등)는 한컴이 열 수는 있겠지만, 겉모습이 O의 다른 글자와 달라질 수 있다(음영 흰색 등).

### 확인하지 못한 것
- 전체 표본(stride 1). 다른 작업과 기계를 함께 써서 너무 느렸고, stride 10만 돌렸다.
- 한컴에서 연 결과.
- hwpx 새 글머리표나 번호 묶음 덧붙이기.

---

## C4. 권하는 설계

### 확인한 것에 기댄 부분
1. **명령**
   - `EditCmd::FormatChars { start, end, set: CharProps }`: 바꿀 키만 담는 부분 값.
   - `FormatParas { paras, set: ParaProps }`
   - `ApplyStyle { paras, style_id }`
   - 각각 rhwp apply_* 함수에 JSON으로 넘긴다. 단위는 HWPUNIT, 색은 `#rrggbb`. 칸 경로는 by_path 함수를 쓴다.
2. **되돌리기**: `Undo::Restyle { para, runs, para_shape_id, style_id }`. 다시하기에는 바뀐 뒤 값을 함께 둔다. style_id setter가 없으니 엔진에서 모델을 바로 고친다.
3. **현재 값 묻기**: runs와 doc_info로 구간 값을 모은다. 섞였으면 null로 돌려준다. 문단 값은 `get_para_properties_at_native`의 `*Raw`를 쓴다. 스타일 목록은 `doc_info.styles`에서, 글꼴 목록은 `doc_info.font_faces`에서 읽는다.
4. **hwp 저장**: 지금 `merge_docinfo`를 그대로 쓴다. 다음을 더한다.
   - O와 비교한 덧붙기만 검사
   - 되돌린 뒤 아무도 쓰지 않는 꼬리 모양 잘라 내기
5. **hwpx 저장**: 스파이크 규칙을 제품으로 옮긴다.
   - O·R0' 표와 id가 같을 때만 쓴다.
   - 덧붙은 요소만 끼우고 개수를 올린다. 접두어를 맞춘다.
   - 새 묶음(bullets 등)과 fontface 구성 변화는 거절한다.
   - 더 나은 길: rhwp가 쓴 요소를 그대로 쓰지 말고, O의 기준 요소를 복사해 바뀐 속성만 고친다. 위 표현 차이를 피하기 위해서다.
6. **verify에 더할 것**
   - 다시 열어 고친 값이 맞는지
   - 머리/DocInfo가 O에 덧붙기만 했는지
   - 참조 id가 범위 안인지
7. **스타일 적용**: 고친 문단은 줄배치를 버리거나(Strip) 첫 줄 vpos를 지킨다. Strip으로 5/5 맞았다.
8. **막아 둘 것**
   - 잠긴 단위: 조사 A의 merge와 DocInfo 규칙이 나올 때까지
   - hwpx 새 글머리표·번호 묶음
   - fontface 구성 변화
   - 새 스타일 만들기

### 작업 조각 (짐작, 4개)
1. 엔진 명령, 되돌리기, 현재 값 묻기 (hwp는 저장이 이미 됨)
2. hwp 저장 조이기: 덧붙기만 검사, 꼬리 정리, verify 값 검사
3. 스타일 vpos/Strip 고치기
4. hwpx 머리 덧붙기 규칙 (O 요소 복사 방식 포함)

### 한컴에서 꼭 볼 것 (확인하지 못함)
- 덧붙은 CHAR_SHAPE/PARA_SHAPE/FACE_NAME/BULLET 레코드와 hwpx 덧붙은 요소가 열리는지
- shadeColor #FFFFFFFF가 화면에서 어떻게 보이는지
- 굵게 뒤 줄바꿈 차이
- 언어별 새 FACE_NAME 7개
- 쓰이지 않는 모양이 남은 파일
- rhwp가 더 길게 쓴 레코드

### 한컴 단축키 (모두 기억에 기댄 것, 확인하지 못함)

| 기능 | 단축키 |
|---|---|
| 글자 모양 | Alt+L |
| 문단 모양 | Alt+T |
| 굵게 | Ctrl+B (Alt+Shift+B) |
| 기울임 | Ctrl+I (Alt+Shift+I) |
| 밑줄 | Ctrl+U (Alt+Shift+U) |
| 크기 키우기 / 줄이기 | Alt+Shift+E / Alt+Shift+R |
| 정렬: 왼쪽, 가운데, 오른쪽 | Ctrl+Shift+L, C, R |
| 정렬: 양쪽, 배분, 나눔 | Ctrl+Shift+M, T, V |
| 줄간격 넓게 / 좁게 | Alt+Shift+Z / Alt+Shift+A |
| 자간 넓게 / 좁게 | Alt+Shift+W / Alt+Shift+N |
| 장평 | Alt+Shift+K / J (?) |
| 스타일 | F6 |
| 스타일 바로 적용 | Ctrl+1 … Ctrl+0 |
| 위첨자 / 아래첨자 | Alt+Shift+P / Alt+Shift+S |
| 보통 모양 | Alt+Shift+C |

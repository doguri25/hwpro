# 조사 B: 그림 넣기·옮기기, 찾기·바꾸기

규칙: 표본 문서는 이름 없이 번호(확장자별 경로순)로만 쓴다. 숫자는 모두 이번에 잰 값이다. 조사용 시험 코드는 `docs/dev/probes/m3_probe.rs` 에 참고용으로 둔다(빌드에 넣지 않는다. 돌리려면 `crates/bitgeul-core/tests/` 에 복사하고 `--features testkit --test m3_probe`).
rhwp 경로는 `rhwp-0.9.2/src/` 기준.

## P1. rhwp 그림 API (확인한 것)

| 일 | 함수 | 파일:줄 |
|---|---|---|
| 속성 읽기 | `get_picture_properties_native` | document_core/commands/object_ops/picture.rs:158 |
| 속성 쓰기(크기·위치·배치) | `set_picture_properties_native` (JSON 키: width, height, treatAsChar, vertRelTo, horzRelTo, vertAlign, horzAlign, textWrap, vertOffset, horzOffset, brightness, contrast 등) | picture.rs:509 (적용 본체 `apply_picture_props_inner` :993) |
| 넣기 | `insert_picture_native(section_idx, para_idx, char_offset, cell_path, image_data, width, height, natural_width_px, natural_height_px, extension, description, paper_offset_x_hu: Option<i32>, paper_offset_y_hu: Option<i32>)` | picture.rs:1667 |
| 칸 안에 넣기 | `insert_picture_in_cell_native` | picture.rs:1708 |
| 앵커 지정 넣기 | `insert_picture_native_anchored` | picture.rs:1748 |
| 옮기기(문단 간) | `relocate_floating_picture_native(src_section, src_para, src_cell_path, src_control, dst_section, dst_para, dst_char_offset, dst_cell_path, horz_offset, vert_offset)` | picture.rs:1313 |
| 지우기 | `delete_picture_control_native(section_idx, parent_para_idx, control_idx)` | picture.rs:1465 |
| 이미지 바꾸기 | `assign_picture_image_native` | picture.rs:1554 |
| 묶음 데이터 등록 | `register_embedded_bin_data` (pub(crate)) | picture.rs:1535 |
| 되돌리기용 변형 보관 | `capture_picture_transform_native` / `swap_picture_transform_native` / `discard_picture_transform_native` | commands/picture_transform_journal.rs:105 / :130 / :157 |

확인한 동작:
- 넣으면 항상 떠 있는 그림(treat_as_char=false, TextWrap::Square, 종이 기준 오프셋 HU). 글자처럼 두려면 뒤에 `set_picture_properties_native(.., {"treatAsChar":true})`를 한 번 더 부른다(시험에서 통과).
- 호출하는 쪽이 픽셀 크기(natural_width/height)를 줘야 한다. 공개된 이미지 헤더 읽개는 없다.
- 단위: px@96dpi, HWPUNIT=1/7200인치, 75HU=1px.
- 문단 안 컨트롤 번호: 글머리 문단이 아닌 문단에서 그림이 첫 컨트롤이면 control index 0.

## P2. 쪽 위의 개체 찾기 (확인한 것)

- 목록: `get_page_control_layout_native` (document_core/queries/rendering.rs:4291). `{"controls":[{type: image|table|equation|ole|shape|group, x,y,w,h, secIdx, paraIdx, controlIdx, wrap, plane, zOrder, stableIndex, cellPath...}]}`. 그림 항목 생성은 rendering.rs:4600 부근.
- 좌표 검증: 종이 오프셋 7500/15000HU, 크기 12000x9000HU로 넣으면 레이아웃에 x=100,y=200,w=160,h=120 (px=HU/75). 글자처럼 둔 그림은 x=139.3,y=196.3. 칸 안 그림은 cellPath가 붙는다.
- 좌표에서 개체 찾기(hit): `hit_test_native` (document_core/queries/cursor_rect.rs:1635)는 그림 위를 눌러도 가장 가까운 글자 위치만 준다(시험: 그림 위 클릭이 문단 6, 오프셋 7). `native_hit_test` (native_interaction.rs:197)도 같은 계열. 따라서 개체 집기는 control layout 목록에서 점이 사각형 안인지 직접 검사해야 한다.
- 비용(release, 처음 40쪽까지, 첫 호출 → 두 번째 호출 평균): hwp#325 1741us → 89us, hwp#20(18쪽, 수식 1535개) 14574us → 1460us, hwp#300 2105us → 159us, hwpx#1106 3203us → 237us, hwpx#86 3645us → 553us, hwpx#820 7781us → 838us.
- 본 개체 종류: image, table, equation, shape, group (ole은 코드에만).

## P3. 그림 넣고 저장 (가장 중요)

### 시험 방법
testkit hwp/hwpx에 넣기 → (가) rhwp 자체 저장 R1을 다시 열기 → (나) 우리 보존 병합(`EditJournal::touch`) → (다) 병합 결과를 다시 열어 그림 바이트 해시 비교.

### testkit 문서 결과

| 경우 | hwp 병합 | hwpx 병합 |
|---|---|---|
| 떠 있는 그림(새 바이트) | 받음 | 거절 `Unsupported` |
| 글자처럼 | 받음 | 거절 `Unsupported` |
| 표 칸 안 | 받음 | 거절 `Unsupported` |
| 같은 바이트 그림 두 개 | 받음 | 거절 `Unsupported` |
| 그림 있는 문서에 두 번째 | 받음 | 거절 `Unsupported` |
| 원본에 이미 있는 바이트와 같은 그림 | 받음 | 받음 (`BinData/image2.png` 버려지고 둘 다 O의 image1을 가리킴) |
| 옮기기·크기 바꾸기 | 받음 | 받음(header.xml 그대로) |
| 지우기 | 받음 | 받음 |
| 넣고 바로 지우기 | O와 동일(`docinfo_original: true`) | 동일 |

- hwp: 병합 1-2ms, `rewritten` 1-2. DocInfo에 BIN_DATA 레코드(tag 18)가 하나 늘고 ID_MAPPINGS[0]이 +1(예: 0,0,75 → 1,1,76 레코드). `/BinData/BIN000N.ext` 스트림이 추가된다. 다시 열어 해시 일치, `verify` 통과.
- hwpx: rhwp R1은 `BinData/imageN.png`를 추가하고 `content.hpf`에 `<opf:item id="imageN" href="BinData/imageN.png" media-type="image/png" isEmbeded="1"/>`를 넣는다(1521 → 1607B). `header.xml`은 그대로(42198B). 그래도 병합이 거절한다.
- 지우기(hwp): DocInfo의 BIN_DATA 레코드는 빠지지만 O의 스트림은 남는다(레코드 없는 고아 스트림). 한컴이 이를 어떻게 다루는지는 확인하지 못했다. 남은 그림의 `bin_data_id`는 R1에서 번호가 다시 매겨진다(rhwp `bin_data_prune.rs` 머리말).

### 거절 원인과 넓힐 규칙 (줄)
- `Fixer::item_for` (preserve/hwpx.rs:867-899): R1이 가리키는 묶음 항목을 "같은 바이트인 O 항목"으로만 바꾸고, 없으면 `PreserveError::Unsupported`(:871, :899). 새 바이트 그림이 이 길에서 막힌다.
- `write_zip` (hwpx.rs:1366-1391): O 항목 중 section XML만 바꾸고 나머지는 `raw_copy_file`. R1에만 있는 항목은 출력에 없다. `dropped_streams`(:1076)로 집계될 뿐이다.
- `content.hpf`는 건드리지 않는다.
- 넓히려면 세 가지가 필요하다: (a) R1에만 있는 `BinData/*` 항목을 출력 zip에 더하기, (b) `content.hpf`에 id가 겹치지 않는 `<opf:item>` 더하기, (c) `item_for`가 새 id를 그대로 쓰게 하기. (이 순서는 코드 읽기와 R1 구조에서 나온 것이고, 실제로 구현해 확인하지는 않았다.)
- hwp 쪽은 이미 R1에만 있는 `/BinData/*`를 더한다(preserve/hwp.rs:151-154, O에 같은 이름이 있으면 건너뜀).
- 실제 문서에서 `header.xml`이 달라지면 `HeaderChanged`(hwpx.rs:1006). 아래 표본에서 1건 나왔다.

### 실제 표본 (stride 10, 3MB 이하, 첫 잠기지 않은 문단에 40x30 PNG)
- hwp 102개: 받고 다시 열어 그림 +1 확인 94개, 보기 전용(기준본 없음) 7개, 거절 1개(확장자는 .hwp인데 내용이 hwpx인 파일, `Unsupported`).
- hwpx 109개: 받음 0개, `Unsupported` 101개, `HeaderChanged` 1개(#940), 보기 전용 7개.
- 한컴에서 같은 자리·같은 크기로 보이는지는 여기서 확인할 수 없다.

### hwp 가장자리
O에 고아 `/BinData/BIN0001.png`가 있으면 rhwp 자체 R1이 그 고아 바이트를 재사용해 해시가 달라진다. 병합 탓이 아니라 rhwp 동작이다. 실제 문서에 얼마나 흔한지는 재지 않았다.

## P4. 쪽 SVG 안의 그림 (확인한 것)

- 그림은 `<image ... href="data:image/...;base64,...">`로 SVG 안에 통째로 들어간다(쪽당 한 번).
- 64x48 PNG: SVG 44,905B → 55,992B.
- 색 있는 4000x3000 JPEG 3,071,572B: data URI 4,095,455B(약 4/3), SVG 4,140,461B. JPEG 바이트가 그대로 지나간다. 첫 렌더 약 124ms, 이후 10-13ms. `DocEngine::render_svg` 25-31ms. 넣기 0-2ms, R1 내보내기 55-67ms(3.05-3.08MB), R1 다시 열기 1-3ms.
- 120쪽 문서 60쪽 렌더는 그림 넣기 전후 모두 1ms. 그림 있는 0쪽은 데워진 뒤 15ms.
- 병합: 3MB JPEG hwp 3ms, hwpx는 14ms 만에 거절.
- 1600x1200 색 JPEG 142,093B: data:image/jpeg, SVG 234,473B, 15ms.
- 회색 JPEG는 PNG로 바뀐다(rhwp `image_resolver.rs`:608 분기, :1171 `grayscale_jpeg_bytes_to_png_bytes`). 4000x3000 회색 잡음 JPEG 2,687,971B → data:image/png 39,546,334B, SVG 39,591,340B. `DocEngine::render_svg`가 `RenderFailed`(한도 `MAX_PAGE_SVG_BYTES` 33,554,432B, engine/mod.rs). 첫 렌더 407-448ms. 1000x800 회색 3.86MB URI, 1600x1200 회색 6.98MB, 2000x1500 부드러운 회색 80,730B. 잡음 그림은 최악 사례이고, 실제 스캔본이 얼마나 부풀지는 확인하지 못했다.

## P5. 되돌리기 구조에서 빠진 것

확인한 것:
- `EditCmd`는 글 명령 4개뿐(protocol.rs:309-323), `Undo`(engine/edit.rs:26)와 `Applied`(:50)도 글 전용. `Group.items: Vec<Applied>`(history.rs:50-51), 조각 상한 `UNDO_MAX_FRAGMENTS`=32(:35). `apply`(engine/mod.rs:268)가 요청마다 `Group` 하나. `check_locks`(engine/mod.rs:475)도 글 명령 전용.
- 칸 안 편집(engine/cell.rs:10)은 `Control::Table`만. 글상자·캡션은 `BAD_POSITION`.
- rhwp의 변형 보관을 쓰면 크기·위치 바꾸기의 되돌리기·다시하기가 된다(시험: 12000x9000@1000/1000 → 6000x4500@9000/4000 → swap으로 복구 → swap으로 재적용).
- 넣기 후 지우기는 병합 결과가 O와 같아져 깨끗하다(R1이 고아 묶음 데이터를 정리).
- 문단 안 그림 넣기는 `EditJournal::touch`로 충분하다(단위 수가 안 변함). `ensure_base`를 편집 전에 불러야 R0'가 편집 전 상태로 잡힌다.

빠진 것(짐작 포함):
- 개체용 `EditCmd`/`Undo`/`Applied`, 개체 잠금 검사.
- 지우기 되돌리기는 그림 컨트롤 복원이 필요한데, 그림만 지운 경우 `capture_delete_range_native`가 되는지는 확인하지 못했다.
- 넣기 되돌리기·다시하기는 바이트를 보관해야 한다(짐작).
- `relocate`는 대상 경로가 바뀌므로 변형 보관 swap 대상이 무효가 된다(코드 읽기).

## F1. rhwp 찾기 API

- `search_text_native(query, from_sec, from_para, from_char, forward, case_sensitive, include_cells)` (document_core/queries/search_query.rs:359), `search_all_text_native(query, case_sensitive, include_cells)` (:450), `find_in_text` (:86), `find_matches_limited` (:91), `search_nested_controls` (:233, 표 칸과 도형 글상자만, 깊이 `MAX_NEST_DEPTH`=8 :15), `search_all` (:317).
- 적중 JSON의 charOffset은 `para.text`의 스칼라 글자 수이고 우리 `TextPos.offset`(protocol.rs:301 부근)과 같은 단위다. 깊이 1 칸은 `cellContext{parentPara, ctrlIdx, cellIdx, cellPara}`, 더 깊으면 `cellPath:[{controlIndex, cellIndex, cellParaIndex}...]`. 글상자는 cellIndex 0 표지.
- 시험(testkit 표 문서): "칸" 5건(깊이1 + 깊이2 1건). `include_cells=false`면 []. `search_text_native`는 깊이1만 센다(4건). 대소문자 무시 동작("hello"가 "Hello World"에 적중).
- 안 되는 것: 문단 경계 넘는 적중, 줄바꿈 포함, 공백 무시("빛글시험" → []). 머리말·각주·캡션·메모는 안 훑는다(코드 읽기).
- 글상자·수식 적중도 나오지만 우리 엔진은 편집할 수 없다.
- 차이: hwpx#1106 "다" rhwp 814 대 우리 걷기 808(6건 차이, 원인은 코드 읽고 한 짐작).

## F2. 우리 글 걷기와 부분 문자열 찾기 비용

testkit 120쪽(문단 1200, 12,240자): 걷기 10us, 우리 찾기 31-89us, rhwp 대소문자 구분 131-396us, 무시 464-663us.

표본(release, 우리 찾기 / rhwp 구분 / rhwp 무시):
- hwp#989 (315쪽, 53,385문단, 345,611자): 걷기 7.5ms, "다" 7.9ms / 13.0ms / 18.6ms
- hwp#529 (173쪽, 20,763문단): 걷기 2.4ms, 2.3 / 4.0 / 7.6ms
- hwp#325 (302쪽, 9,975문단): 걷기 0.8ms, 1.4 / 3.8 / 8.6ms
- hwpx#820 (32쪽, 10,567문단): 0.87 / 1.5 / 2.8ms
- hwpx#1106 (215쪽, 4,420문단): 0.71 / 2.3 / 5.8ms
- hwpx#86 (74쪽, 6,327문단): 0.71 / 1.1 / 2.1ms

곁다리: hwp#989 `DocEngine::open`은 10.4초(이번 질문 밖).

## F3. 찾은 범위의 사각형 비용 (`DocEngine::select`)

- testkit 120쪽 500건: hwp 175ms, hwpx 153ms(건당 약 0.33ms, 2차 167/150ms).
- 표본 500건 "다": hwp#529 1.59초(64쪽), hwp#325 1.29초 → 1.09초(88쪽), hwpx#1106 1.40초 → 1.04초(117쪽). 건당 약 2-3ms, 데우기 효과 아님. hwpx#820 30건 263ms, hwpx#86 202건 628ms.
- 완화책(보이는 쪽만 늦게 계산)은 짐작이며 재지 않았다.

## F4. 바꾸기

- rhwp: `replace_text_native(sec, para, char_offset, length, new_text)` (search_query.rs:496), `replace_one_native` (:520), `replace_all_native` (:557), `replace_nth_native` (:569). 안쪽은 `replace_text_inheriting_char_shapes` (model/paragraph.rs:3726): 새 글자의 i번째는 지운 글자 i번째의 글자모양, 꼬리는 마지막 지운 글자 모양을 따른다(한컴 2024 실측 규칙이라고 코드 주석에 있음).
- 모양 시험("가나다라마바" 앞 3글자 굵게, "다라"를 "XYZ"로): rhwp는 [0..3 굵게][3..16 보통], 우리 삭제+삽입은 XYZ 전부 굵게 [0..5]. 우리 InsertText 경로는 rhwp 규칙과 다르다. `ReplaceRange` 같은 명령을 만들면 글자모양 복원이 필요하다.
- 한 번에 묶기: `apply` 한 번에 1000명령(500 x {DeleteRange, InsertText}, 뒤에서부터) hwp 39ms / hwpx 61ms. 되돌리기 한 번에 전부 복구(hwp 92ms, hwpx 99ms), 다시하기 37/39ms. 두 번째 되돌리기는 아무 것도 안 함. 즉 `apply` 하나로 이미 한 번에 되돌려진다.
- 잠긴 단위: 명령 중 하나가 잠긴 문단이면 `PartLocked`("잠긴 문단: 구역 0 원본 문단 1"), 문서 그대로, 되돌릴 것 없음. UI가 적중을 미리 잠금으로 걸러야 한다.
- 표 칸 안 바꾸기: rhwp `replace_text_in_cell_native_deferred_pagination`는 IME 전용(1-8글자)(text_editing.rs:2150). 우리 칸 편집은 엔진/cell.rs 제약을 따른다.

## 구현할 때 걸릴 것

1. hwpx 새 그림 넣기는 지금 병합이 거절(표본 0/101, 1건은 `HeaderChanged`). 항목 추가 + `content.hpf` 항목 추가 + id 매핑이 필요하다.
2. 그림·도형 문단의 잠금 비율이 높다(docs/dev/M2-측정.md 295-303행 인용: hwp 757/5,346=14.2%, hwpx 2,702/3,265=82.8%). 특히 hwpx는 기존 그림 옮기기·지우기가 대부분 `PART_LOCKED`에 막힐 것이다(추정).
3. 회색 스캔 JPEG는 SVG에서 PNG로 부풀어 32MiB 한도를 넘을 수 있다(최악 잡음 사례 실측).
4. 우리 엔진의 클릭 처리는 글 위치만 준다. 개체 집기는 control layout 목록으로 해야 한다.
5. 개체용 명령·되돌리기 구조 신설 필요.
6. 바꾸기는 rhwp의 글자모양 규칙을 따르는 새 명령이 필요하다.
7. 글상자·수식 안 적중은 편집 불가.
8. 모두 찾기의 사각형 계산은 건당 2-3ms라 늦게 계산해야 한다.
9. hwp에서 그림을 지우면 O의 묶음 스트림이 고아로 남는다.
10. 호출하는 쪽이 그림 픽셀 크기를 알아야 한다.

## 확인하지 못한 것

- 한컴에서 병합 결과가 같은 자리·크기로 열리는지, hwp 고아 스트림을 한컴이 어떻게 다루는지.
- hwpx 병합을 넓힌 구현이 실제로 통과하는지(코드 읽기로 세 조건만 도출).
- 그림만 지우는 경우의 삭제 되돌리기.
- 실제 스캔본의 SVG 팽창 정도, 실제 문서에서 고아 BinData 흔한 정도.
- 모두 찾기 사각형 지연 계산의 효과.

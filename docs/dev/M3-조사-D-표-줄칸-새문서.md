# 조사 D: 표 줄·칸 고치기, 새 문서 만들기

규칙: 표본 문서는 이름 없이 번호(확장자별 경로순)로만 쓴다. 숫자는 모두 이번에 잰 값이다(release). **확인** = 코드 줄 근거나 돌린 측정이 있는 것, **짐작** = 근거 없이 추론한 것, **확인하지 못함** = 못 해 본 것.

- 조사 코드: `docs/dev/probes/table_spike.rs`(참고용, 빌드에 넣지 않는다. 약 1700줄, 시험은 모두 `#[ignore]`, feature `testkit`). 돌리려면 `crates/bitgeul-core/tests/`에 복사한다. 제품 코드는 고치지 않았다(아래 "임시로 고쳐 본 것" 참고). 제품 코드의 `파일:줄`은 조사 때의 main(`0914f70`) 기준이다.
- 표본: `BITGEUL_CORPUS_DIR`에서 10개마다 하나(`BITGEUL_SPIKE_STRIDE=10`), 느린 hwp #222·hwpx #791은 건너뜀(`BITGEUL_SPIKE_SKIP=222,791`). hwp 106개·hwpx 112개 가운데 "기준 만들기"에서 고칠 수 없는 문서(`NotEditable`) 7개씩을 뺀 hwp 99개·hwpx 105개다.
- 결과 원자료(tsv)는 저장소에 넣지 않았다. 다시 만들려면 맨 끝의 명령을 돌린다(`BITGEUL_SPIKE_OUT=<결과 폴더>`).

## 다시 확인한 것 (조율자, 2026-12-16)

| 무엇 | 어떻게 | 결과 |
|---|---|---|
| D2 표본 결과 | 같은 시험 실행 파일로 표본 절반 조각(`BITGEUL_CORPUS_SHARD=2/4`, 간격 10)을 따로 다시 돌려, 시간 열을 뺀 모든 열을 줄 단위로 견줌 | hwp 문서 53개·461줄, hwpx 문서 56개·464줄 — 다른 줄 0 |
| D1-4 칸 번호, D3 새 문서 끝까지 | `d1_cell_index`, `d3_manager`, `d1_hwpx_unsupported_why` 다시 실행 | 통과, 출력 같음 |
| 임시로 고쳐 본 제품 코드 | 조사 가지의 main 대비 차이 | `tests/table_spike.rs` 하나뿐(제품 코드 차이 없음) |

---

## 요약(먼저 읽을 것)

1. **hwp는 거의 다 된다.** 줄·칸 넣기/지우기, 칸 합치기/나누기, 열 너비·줄 높이, 새 표, 표 지우기를 고정 시험 문서와 표본에서 돌려 저장(보존 병합 → 검증) 길이 받아 주었고, 저장본을 다시 열면 표 모양(줄·칸·병합·글)이 메모리와 같았다(받은 경우 전부 `struct=O`). 거절은 표본 시험 시도 수백 건 중 `Locked` 2, `PageCount` 3, `Unsupported` 3, `HeaderChanged` 1건뿐이다(아래 D2).
2. **hwpx는 지금 제품으로는 줄·칸 넣기와 새 표가 전부 거절된다.** 원인은 `check_cross_refs`가 새 칸의 `linkListIDRef`·`linkListNextIDRef`를 "모르는 참조가 늘었다"고 보기 때문이다(`preserve/hwpx.rs:1343`). 이 둘만 세지 않게 임시로 고쳐 돌리면 줄·칸 넣기 57/57, 새 표 78/105가 받아들여지고 저장본 표 모양도 같았다. 남은 27건은 문서에 올-실선 테두리가 없어 rhwp가 DocInfo에 테두리를 새로 추가하는 경우라 `HeaderChanged`다(hwpx 병합은 header.xml이 R0'와 같아야 한다, `hwpx.rs:1007`). 칸 배경·테두리 바꾸기도 같은 이유로 hwpx에선 전부 `HeaderChanged`다.
3. **되돌리기(undo)**: 문단 수가 안 바뀌는 연산은 rhwp의 `capture_delete_range_native(sec,p,p)`+`restore_delete_fragment_native`로 R1 바이트까지 똑같이 되돌아온다(고정 시험 전부, 2×2부터 120줄 표까지, 0.4~9ms). 단, 이 방법은 DocInfo를 되돌리지 못해 칸 배경·테두리 바꾸기는 어긋난다. 새 표(문단 수가 바뀜)와 DocInfo가 느는 연산은 `save_snapshot_native`/`restore_snapshot_native`로 되돌아왔다(R1 같음, DocInfo 항목 수도 복원).
4. **새 문서**: 이미 거의 다 있다. `open_bytes(이름, rhwp 빈 문서 내보내기)`로 열면 저장 자리가 없는 문서(`NoLocation`)가 되고, "다른 곳에 저장"→이후 자동 저장까지 hwp·hwpx 모두 끝까지 돌았다(`d3_manager`). 제품에 없는 것은 "새 문서" 명령과 UI뿐이다.
5. **검증(verify)은 표 모양에 눈이 어둡다.** 칸 배경·열 너비·칸 합치기는 글과 쪽 수가 안 바뀌어서, 편집이 통째로 빠진 원본을 저장본으로 내밀어도 검증을 통과한다(아래 D2의 "blind"). 표 지도(줄·칸·병합·너비·높이·테두리 번호) 비교를 검증에 넣어야 한다.

---

## D1. rhwp의 표 구조 변경 (함수, 결과)

### D1-1. 함수 목록 (rhwp 0.9.2, `~/.cargo/registry/src/*/rhwp-0.9.2/src/`)

모두 `DocumentCore`의 `pub fn`이고 `Result<String, HwpError>`(JSON 문자열)를 돌려준다. 구역·문단·컨트롤 번호는 최상위 문단 기준. (**확인**: 줄 번호는 소스를 직접 읽음)

| 일 | 함수 (파일:줄) | 인자 |
|---|---|---|
| 줄 넣기 | `insert_table_row_native` (`document_core/commands/table_ops.rs:74`) | `(sec, para, ctrl, row_idx: u16, below: bool)` |
| 칸(열) 넣기 | `insert_table_column_native` (`table_ops.rs:105`) | `(sec, para, ctrl, col_idx: u16, right: bool)` |
| 줄 지우기 | `delete_table_row_native` (`table_ops.rs:136`) | `(sec, para, ctrl, row_idx)` |
| 열 지우기 | `delete_table_column_native` (`table_ops.rs:221`) | `(sec, para, ctrl, col_idx)` |
| 칸 합치기 | `merge_table_cells_native` (`table_ops.rs:638`) | `(sec, para, ctrl, start_row, start_col, end_row, end_col)` |
| 칸 나누기 | `split_table_cell_native` (`table_ops.rs:724`), `split_table_cell_into_native` (`:741`, 몇 줄·몇 칸으로) | `(sec, para, ctrl, row, col)` |
| 칸 속성(테두리·배경·여백 등) | `set_cell_properties_native` (`table_ops.rs:1361`) | `(sec, para, ctrl, cell_idx, json)` |
| 열 너비 | `set_table_column_widths_native` (`table_ops.rs:3028`) | `(sec, para, ctrl, Vec<u32>)` |
| 칸 너비·높이 가감 | `resize_table_cells_by_cell_path_native` (`table_ops.rs:2813`; 짝인 `resize_table_cells_native`는 `pub(crate)`라 못 씀) | `(sec, para, path, json "[{cellIdx,widthDelta,heightDelta}]")` |
| 표 속성 | `set_table_properties_native` (`table_ops.rs:3385`) | |
| 표 지우기 | `delete_table_control_native` (`table_ops.rs:4072`) | `(sec, para, ctrl)` |
| 새 표 | `create_table_native` (`document_core/commands/object_ops/table.rs:443`), 옵션판 `create_table_with_options_native`, `create_table_ex_native` | `(sec, para, char_offset, rows, cols)` |
| 칸 안 표(경로판) | `table_path_ops.rs`: `insert_table_row_by_path_native`(:564), `…column_by_path`(:593), `delete_*_by_path`(:622/:649), `merge_table_cells_by_path_native`(:677), `split_table_cell_by_path`(:734), `set_cell_properties_by_path_native`(:840) | `(sec, parent_para, &[(ctrl,cell,para),…], …)` |
| 묶음 | `begin_batch_native`/`end_batch_native` (`document.rs:4314/4322`) | 조판을 끝에 한 번만 |

내 시험(`apply`)은 각 호출을 묶음으로 감싸고 끝낸 뒤 제품의 `after_change`를 부른다.

### D1-2. 고정 시험 문서 결과 (`d1_fixture_ops`, release → `<결과 폴더>/v2/d1_fixture_ops.tsv`)

시험 문서: testkit 2×2(안에 1×1 표 하나), 4×3, 5×4(가로·세로 합친 칸 있음), 30×4, 120×3(쪽을 넘김), 각각 hwp·hwpx.

**hwp (전부 확인)**: 줄 위/아래, 열 왼쪽/오른쪽, 줄·열 지우기, 합치기, 나누기(합친 칸이 있는 표), 새 표, 표 지우기, 열 너비, 줄 높이, 칸 배경, 칸 테두리 모두 보존 병합이 받아 주었고(`받음`), R1·저장본을 다시 열면 표 지도(줄·칸·병합·칸 글 해시, 재귀)가 메모리와 같았다(`struct=O r1reopen=O`). 바이트 비교(`outside`)에서 달라진 단위는 고친 문단 하나뿐(`other1`)이고 나머지는 O 그대로(`same`). 새 표는 앞뒤 문단 몇 개의 줄 배치만 달라졌다(`lay`, 줄 배치 이식).

**hwpx (as-is 제품)**: 줄·열 넣기, 안쪽 표 줄 넣기, 칸 나누기, 새 표는 `거절:Unsupported`; 칸 배경·테두리는 `거절:HeaderChanged`; 줄·열 지우기, 합치기, 열 너비, 줄 높이, 표 지우기는 받음(`struct=O`).

**칸 합치기·열 너비 뒤 "강한 지도"가 메모리와 어긋난 것은 rhwp 메모리 값의 문제(확인)**: `d1_strong_diff`로 보니 `Table.common.height`(표 전체 높이)가 메모리에서는 낡은 값이고(합치기 5128, 열 너비 1128), R1을 내보내 다시 열면 다시 계산된 값(6728, 5128)이 된다. 칸 크기·테두리 번호는 같다. 즉 비교 기준은 메모리가 아니라 "R1을 다시 연 것"이어야 한다(제품 `verify`는 이미 R1을 다시 열어 비교하므로 문제 없다).

### D1-3. 새 줄·칸의 모양은 어디서 물려받나 (`d1_inherit`, 3×3, 칸마다 다른 테두리)

- **확인(코드)**: `Table::insert_row_inheriting`(`model/table.rs:1857`)·`insert_column_inheriting`(`:2039`)이 본보기 칸을 골라 `Cell::new_from_template`(`:521`)로 복사한다. 복사하는 것은 칸 여백, 세로 정렬, 테두리·배경 번호(`border_fill_id`), 첫 문단의 문단 모양·스타일·첫 글자 모양·첫 줄 레이아웃. 줄 넣기의 본보기는 새 줄 아래 칸, 없으면 위 칸이다. 합친 줄을 본보기로 하면 합친 새 줄이 생긴다(`:1902` 근처 주석).
- **확인(측정)**: 맨 아래 줄 아래에 넣으면 마지막 줄 칸을 복사(테두리 번호, 여백 510/510/141/141, 세로 가운데, 문단·글자 모양 같음). 맨 위 줄 위는 첫 줄, 열 오른쪽은 가장 오른쪽 열, 열 왼쪽은 가장 왼쪽 열을 복사. 새 칸의 글은 빈 문자열.
- **DocInfo**: 줄·열 넣기는 새 테두리·글자 모양을 만들지 않는다(테두리 6→6, `d1_inherit.txt`). 그래서 hwp·hwpx 모두 DocInfo(header.xml)가 R0'와 같다(`docinfo=false`). 칸 배경·테두리 바꾸기와 새 표(올-실선 테두리가 문서에 없을 때)만 `border_fills`가 는다(`mutate_table_structure`, `border_paint_structure.rs:972`는 "칠하기 준비" 경로에서 `border_fills`를 늘리고 `raw_stream_dirty`를 켠다, 코드 확인).
- 열 넣기는 **표 너비를 늘린다**(41952 → 55936, 본문 폭을 넘음). 줄 넣기는 표 높이가 는다(3846 → 5128). 열 폭을 맞춰 줄이는 일은 호출자 몫이다(짐작: 한글은 나머지 열을 줄이는 것으로 아는데 이는 확인하지 못함).

### D1-4. `TextPos.cell`의 칸 번호(`CellStep.cell`)는 어떻게 변하나 (`d1_cell_index`, 3×3, 칸 번호 = `Table::cells` 순서)

- 줄을 맨 아래 아래에 넣기: 옛 칸 0~8은 그대로, 새 칸 9~11이 끝에 붙는다.
- 줄을 맨 위 위에 넣기: 옛 i → i+3.
- 맨 아래 줄 지우기: 옛 6~8이 사라진다.
- 열을 맨 오른쪽에 넣기: 0→0, 1→1, 2→2, 3→4, 4→5, 5→6, 6→8, 7→9, 8→10(줄마다 하나씩 밀림).
- 열을 맨 왼쪽에 넣기: 0→1, 1→2, 2→3, 3→5, 4→6, 5→7, 6→9, 7→10, 8→11.
- 맨 오른쪽 열 지우기: 2·5·8이 사라지고 나머지는 앞으로 당겨진다.
- 합치기((0,0)+(0,1)): 칸 0과 1이 하나(글 "0.0/0.1"로 이어 붙음), 옛 2~8 → 1~7.
- 즉 칸 번호는 "줄 우선 순서의 일렬 번호"라 줄·열을 넣고 빼면 **뒤쪽 번호가 밀리거나 당겨진다**. 위치 대응은 (줄, 칸) 좌표 → 새 번호로 다시 풀어야 한다.
- **짐작(논리)**: 지금 되돌리기 쌓임은 직선(앞으로만 쌓고 뒤에서부터 풀음, `engine/history.rs`)이므로 구조 연산 이전에 기록된 글 편집의 위치(`TextPos.cell`)는, 그 구조 연산을 되돌린 뒤에야 쓰이므로 다시 맞는다. 번호를 다시 풀어야 하는 것은 살아 있는 커서·선택·화면이 들고 있는 위치뿐이다. 측정해 보지는 않았다.

### D1-5. 칸 안 표(경로판)·합친 칸·쪽 넘는 표

- **칸 안 표 (`d1_nested`)**: hwp에서 안쪽 표 줄 넣기(`insert_table_row_by_path_native`, 길 `[(0,0,1),(0,0,0)]`)는 2×1이 되고 병합 `Ok(kept 2, grafted 0, rewritten 1)`·검증 통과·표 지도 같음. 안쪽 표의 유일한 줄을 지우면 rhwp가 "최소 1행은 유지해야 합니다"로 거절. 안쪽 표를 가진 바깥 표의 줄 넣기도 hwp 받음. hwpx는 둘 다 `Unsupported`(linkList 원인, 아래).
- **합친 칸 표**: 줄·열 넣기·지우기·나누기·합치기가 hwp에서 전부 받음, 새 줄은 본보기 규칙을 따른다(합친 본보기면 합친 줄). 합친 칸을 가로지르는 줄 지우기 등 경계 조건은 따로 시험하지 않았다(**확인하지 못함**).
- **쪽 넘는 표(120×3)**: 모든 연산이 받음, 저장본 쪽 수 같음(`쪽수 2`). 쪽 넘김 머리줄 반복(제목 줄) 속성은 따로 보지 않았다(**확인하지 못함**).

### D1-6. 되돌리기에 무엇을 들고 있어야 하나 (`d1_undo_compare`, `d1_newtable_undo`)

방법 두 가지를 같은 시험 문서·같은 연산에서 견줬다(`<결과 폴더>/d1_undo_compare.tsv`, `d1_newtable_undo.log`).

| 방법 | 쓰는 함수(파일:줄) | 되돌릴 수 있는 것 | 한계 |
|---|---|---|---|
| 조각 | `capture_delete_range_native(sec,start,end)` (`delete_fragment.rs:83`) + `restore_delete_fragment_native(id)` (`:148`), `start==end`로 한 문단 | 문단 수가 같은 연산 전부: 줄·열 넣기/지우기, 합치기·나누기, 열 너비·줄 높이, 표 지우기. R1 바이트 같음(`R1같음=O`), 병합 결과도 같음 | 구역의 `raw_stream`을 통째로 복제해 두고 되돌린다(구역 크기에 비례). **DocInfo는 안 되돌린다**: 칸 배경·테두리는 항목 수가 4→4로 남아 R1 바이트가 달라진다(`R1같음=X`). 문단 수가 바뀌는 연산(새 표)은 전제(문단 수 = 이전 − (end−start))가 깨진다 |
| 통째 사본 | `save_snapshot_native()`(`document.rs:4347`) / `restore_snapshot_native(id)`(`:4386`, 최대 100개) | 위 전부 + 칸 배경·테두리(DocInfo 항목 4→3 복원, `R1같음=O`) + 새 표(문단 3→5→3, 테두리 수 복원, R1 같음, hwp·hwpx 모두) | 문서 전체 사본이라 크기에 비례. 측정한 문서에선 만들기 0.0~0.1ms, 되돌리기 0.5~11.6ms. 실제 큰 문서의 메모리 증가는 **측정하지 못함**(고정 시험에서 `rss+0KB`) |

- **확인(요구된 시험)**: "줄 넣기 → 되돌리기 → R1이 편집 전 R1과 같은가"는 hwp·hwpx 모든 고정 시험 문서에서 `R1같음=O`(조각, 사본 둘 다), 병합 결과 바이트도 편집 전 것과 같았다.
- **표본에서도** 조각 되돌리기가 줄 넣기·줄 지우기·합치기에서 `undo=O`(hwp 128건, hwpx 125건)였고, 칸 배경만 `X`(DocInfo)였다. 시간은 중앙값 hwp 6ms, hwpx 3ms, 최대 3.8~4.3초(아래 비용 절에서 설명).
- **무엇을 들고 있어야 하나**: (가) 문단 수가 안 바뀌고 DocInfo가 안 느는 연산은 조각(고친 문단 하나의 복제). (나) DocInfo가 느는 연산(칸 배경·테두리·새 표)과 문단 수가 바뀌는 연산은 통째 사본, 또는 조각 + `border_fills` 길이 기록 후 잘라내기(이 방법은 **시험하지 않음**, 짐작).
- 다시 하기(redo)는 시험하지 않았다(**확인하지 못함**). 현재 제품 `Undo` 열거(`engine/edit.rs:26` 근처)에 `Fragment`가 이미 있다.

### D1-7. 30줄 이상 표의 비용 (`d1_cost`, release, 열 4개 줄 수만 바꿈, ms)

| 형식 | 줄 | 열기 | 기준 만들기 | 줄 넣기(묶음 포함) | 뒤처리 | 내보내기 | 병합 | 검증 | 쪽수 |
|---|---|---|---|---|---|---|---|---|---|
| hwp | 30 | 4 | 1 | 3 | 0 | 1 | 0 | 6 | 1 |
| hwp | 120 | 15 | 2 | 11 | 0 | 1 | 1 | 22 | 2 |
| hwp | 300 | 35 | 3 | 30 | 0 | 3 | 2 | 55 | 2 |
| hwpx | 30 | 9 | 16 | 3 | 0 | 2 | 8 | (0) | 1 |
| hwpx | 120 | 32 | 54 | 24 | 0 | 8 | 23 | (0) | 2 |
| hwpx | 300 | 89 | 150 | 63 | 1 | 21 | 54 | (0) | 2 |

(hwpx 검증 열의 0은 이 시험이 측정하지 않은 값이므로 믿지 않는다.) 줄 넣기는 줄 수에 거의 선형이다. 조각 되돌리기는 30×4에서 2.8ms, 120×3에서 8.7ms(`d1_undo_compare`).

**표본(release, 줄 넣기)**: 줄 수 10 미만 53건 중앙값 4.5ms, 10~29줄 4건 5.3ms, 30~99줄 2건 18.9ms, 100줄 이상 1건 16ms. 다만 **최대값은 2~5.7초**로 표 크기와 무관하다(2×5 표가 2.4초, 구역 원시 스트림은 최대 650KB). 문서마다 첫 변경의 문서 전체 재조판 비용이 지배한다(짐작: 묶음 끝의 `recompose_section`·`paginate_if_needed`). 따라서 "표가 크다"보다 "문서가 크다"가 느림의 원인이다. 뒤처리(`after_change`)는 표본 최대 21ms.

---

## D2. 구조 변경과 저장

### D2-1. 방법

`d2_corpus_hwp`/`d2_corpus_hwpx`(release, `BITGEUL_SPIKE_STRIDE=10`, 문서당 180초 제한, 느린 문서 건너뜀). 문서마다 **열린(잠기지 않은) 단위의 첫 최상위 표**를 골라 (가) 맨 아래 줄 아래에 줄 넣기 (나) 맨 아래 줄 지우기 (다) 맨 오른쪽 열 넣기 (라) 이웃한 두 칸 합치기 (마) 첫 열린 문단(글 없는 문단이 있으면 그것)에 새 표 2×2 (바) 표 지우기, 그리고 칸 배경 바꾸기·열 너비 바꾸기를 따로 더했다. 연산마다 새로 문서를 열고, 제품 `preserve::merge` → `preserve::verify`, 저장본을 다시 열어 표 지도 비교, O와의 단위별 바이트 비교(`outside`)를 했다. 편집 지도(`EditJournal`)는 시험이 직접 만들었다(고친 문단은 `touch`, 늘어난 문단은 `split`, 줄어든 문단은 `remove`). 즉 이것은 "엔진의 `apply`가 표 연산을 아는 상태"의 시험이지 지금 제품이 이 연산을 지원한다는 뜻은 아니다.

### D2-2. 결과표 (문서 수: hwp 99, hwpx 105. `<결과 폴더>/v2/*.tsv`, hwpx 완화판은 `<결과 폴더>/linklist/`)

`받음` = 병합과 검증을 통과해 저장본이 만들어짐. `건너뜀` = 그 문서에 그 연산을 할 자리가 없음(열린 표 없음 hwp 38/hwpx 48; 줄이 하나라 줄 지우기 불가 hwp 24/hwpx 24; 이웃 칸이 없어 합치기 불가 hwp 31/hwpx 22; 열이 하나라 너비 못 바꿈 hwp 28/hwpx 22).

**hwp (제품 그대로)**

| 연산 | 받음 | 거절 |
|---|---|---|
| (가) 줄 넣기 | 60 | `Unsupported` 1 |
| (나) 줄 지우기 | 37 | 0 |
| (다) 열 넣기 | 59 | `검증거절:PageCount` 1, `Unsupported` 1 |
| (라) 칸 합치기 | 30 | 0 |
| (마) 새 표 | 96 | `검증거절:PageCount` 2, `Unsupported` 1 |
| (바) 표 지우기 | 59 | `Locked` 2 |
| 칸 배경 | 60 | `HeaderChanged` 1 |
| 열 너비 | 33 | 0 |

**hwpx (제품 그대로 / linkList 완화판)**

| 연산 | 제품 그대로 | linkList 세지 않게 임시 변경 |
|---|---|---|
| (가) 줄 넣기 | 받음 0, `Unsupported` 57 | 받음 57 |
| (나) 줄 지우기 | 받음 33 | 받음 33 |
| (다) 열 넣기 | 받음 0, `Unsupported` 57 | 받음 57 |
| (라) 칸 합치기 | 받음 35 | 받음 35 |
| (마) 새 표 | 받음 0, `Unsupported` 78, `HeaderChanged` 27 | 받음 78, `HeaderChanged` 27 |
| (바) 표 지우기 | 받음 57 | 받음 57 |
| 칸 배경 | `HeaderChanged` 57 | `HeaderChanged` 57 |
| 열 너비 | 받음 35 | 받음 35 |

### D2-3. 받은 경우의 점검

- **다시 연 표 모양**: 받은 hwp·hwpx 전부 `struct=O`(저장본을 다시 연 표 지도 = 메모리) 그리고 `shape=O`(줄·칸 수·칸 글 보존이 기대대로). 새 줄·칸은 빈 칸이다.
- **O와 바이트가 다른 곳**: 받은 경우 거의 전부 "고친 문단 하나"만 다르다(`other1`). 예외: 표 지우기 hwp 받은 6건과 `Locked` 2건은 고친 문단 말고도 다른 문단이 바뀐다(`other>=2`). 원인은 확인하지 못했다. 짐작: rhwp가 표를 지울 때 다른 문단의 값(예: 표 번호·인스턴스 번호)을 다시 쓰는 것. 근거: `d2_debug_deltable`에서 R0'와 R1을 비교하니 문서 한 개는 문단 12곳 이상, 다른 하나는 4곳(0, 88, 193, 202, 이 중 193이 잠긴 단위)이 달라졌고, 잠긴 단위가 낀 경우가 `Locked` 거절(`preserve/hwp.rs:271·286`)이다. **즉 열린 표를 지워도 다른 잠긴 문단이 바뀌면 저장이 거절된다.**
- **DocInfo가 바뀌었나** (출력 DocInfo가 O와 바이트가 다름): hwp에서 줄·열 넣기·합치기·열 너비는 0건. 칸 배경 60/60, 새 표 30/96, 표 지우기 10/59, 줄 지우기 2/37이 바뀌었다(rhwp 메모리의 `border_fills` 증가 또는 정리, 표 지우기·줄 지우기에서 바뀌는 까닭은 **확인하지 못함**). hwp 병합은 R0'↔R1 레코드 정렬로 새 레코드를 받아들인다(`preserve/hwp.rs:309` `merge_docinfo`, 정렬 실패 시 `HeaderChanged` `:319/:324`). hwpx는 header.xml이 R0'와 같지 않으면 거절이라(`hwpx.rs:1007`) 새 표 27/105와 칸 배경 57/57이 막힌다.
- **검증 거절 3건**(hwp): 열 넣기 1(문서 430번), 새 표 2(430, 780번) 모두 `PageCount`. 열 넣기는 표가 본문 폭을 넘고, 새 표는 앞뒤 문단 줄 배치가 바뀌므로 R1과 저장본의 쪽 수가 달라지는 것으로 **짐작**한다. 원인 분석은 하지 않았다.

### D2-4. "표 구조를 바꿀 수 있는 표 / 전체 표" 다시 세기

내 표본(간격 10, 표 개수 기준, 최상위 표만):
- hwp: 99개 문서에서 표 1,079개 중 열린 단위의 표 924개(85.6%), 잠긴 단위 155개(14.4%).
- hwpx: 105개 문서에서 표 886개 중 727개(82.1%), 잠긴 159개(17.9%).
- 조사 A는 단위 수 기준으로 hwp 11.5%·hwpx 22.5%가 잠겼다고 했다(인용). 내 값과 차이는 센 대상(표 개수 대 표를 가진 문단 단위)과 표본(간격 10 대 전부)이 달라서다. **같은 방법으로 센 값이 아니므로 직접 비교는 하지 말 것.**
- 새 표(마)는 표 없는 문서에서도 시도할 수 있어서 hwp 99개 중 99, hwpx 105개 중 105 문서에서 시도했다.

### D2-5. 검증(verify)이 지금 보는 것과 더해야 할 것

- **지금 (확인)**: `preserve/verify.rs`의 `text_walk`(`:36`)가 최상위 문단 글과 표 칸 문단 글을 문서 순서로 이어 비교하고, 쪽 수를 저장본과 R1 다시 열기 사이에서 비교한다(`verify`, `:65`). 표 지도는 안 본다.
- **눈 어두운 정도 (`blind` 측정, 표본)**: "원본 O를 저장본으로 내밀어도 검증이 통과하는가". O 통과 = 못 봄.
  - hwp: 칸 배경 60/60, 열 너비 32/33, 칸 합치기 23/30은 O가 통과(못 봄). 줄·열 넣기와 줄 지우기는 O가 거절(`X`)돼서 봄. 이유는 새 줄·칸이 빈 문단을 더해 `text_walk` 항목 수가 달라지는 것(짐작, 항목 수가 바뀐다는 사실만 측정).
  - hwpx도 같은 모양(칸 배경 57/57, 열 너비 34/35, 칸 합치기 27/35 못 봄).
  - 새 표·표 지우기는 측정하지 않았다.
- **더할 것**: 표 지도 비교 — 저장본을 다시 열어 각 표의 줄·칸 수, 칸별 (줄, 칸, 줄합침, 칸합침, 너비, 높이, 테두리 번호), 칸 글을 R1을 다시 연 것과 견주기. 내 `census_strong`이 그 구현이고 받은 모든 경우를 통과했으며(비교 기준이 R1 다시 열기일 때, D1-2 참고), 앞 줄의 못 보는 연산에서 편집이 빠지면 잡힌다. 쪽 수 비교는 구조 연산에서 3/300건쯤 오탐 가능(위)이라, 구조 연산이 낀 저장은 쪽 수 허용 범위를 둘지 정해야 한다(**확인하지 못함**).

### D2-6. 임시로 고쳐 본 것 (커밋하지 않음, 되돌림)

`preserve/hwpx.rs:1343`의 `cross_refs` 조건 `a.ends_with("IDRef") && !known`에 `&& a != "linkListIDRef" && a != "linkListNextIDRef"`를 더해 hwpx 완화판 시험 파일을 만들고(`<결과 폴더>/table_spike_linklist`), 곧바로 `git checkout`으로 되돌렸다. 지금 작업 트리에서 제품 파일은 그대로다(`git status`는 `tests/table_spike.rs`만 새 파일). **이 완화가 옳은지는 확인하지 못했다**: 새 칸의 `subList`가 `linkListIDRef="0"`을 쓰는데(`check_cross_refs`가 센 값이 12→15처럼 는다, `d1_hwpx_unsupported_why`) 한글이 이 참조를 어떻게 읽는지 모른다.

---

## D3. 새 문서 만들기

### D3-1. 빈 문서 만들기 (확인)

- `DocumentCore::new_empty()` (`document_core/mod.rs:666`) + `create_blank_document_native()` (`document_core/commands/document.rs:2853`). 후자는 `include_bytes!("../../../saved/blank2010.hwp")`(13,824바이트, 한글이 만든 파일)를 파싱해 문서를 채운다. 제품 `testkit::build`(`testkit.rs:12`)가 같은 호출을 쓴다. `native_host::NativeHost::new_blank()`도 같다.
- 내보내기: hwp `export_hwp_native`(`document.rs:2995`) 12,800바이트(템플릿과 **바이트가 다르다**, rhwp가 다시 직렬화), hwpx `export_hwpx_native`(`:3635`) 7,509바이트.
- 저장·다시 열기·글 넣기(`d3_blank`, `<결과 폴더>/d3_blank.txt`): hwp·hwpx 모두 내보내 → 다시 열면 같은 모양이고, 글 넣고 저장 → 다시 열기 → 한 번 더 넣고 저장 → 다시 열기까지 글이 맞다("둘째 새 문서 첫 글").

### D3-2. 빈 문서의 내용 (확인, 열어서 읽은 값)

- 구역 1, 문단 1(빈), 쪽 1.
- 용지 59528×84186 HWPUNIT(= 210×297mm, A4 세로). 여백 왼쪽·오른쪽 8504(30mm), 위 5668(20mm), 아래 4252(15mm), 머리말·꼬리말 4252(15mm), 제본 0, 속성 0.
- 글꼴: 7개 언어 모두 2개씩, 앞 둘이 "함초롬돋움", "함초롬바탕".
- 글자 모양 7, 문단 모양 20, 테두리·배경 2(올-실선 없음), 탭 3, 번호 1, 글머리표 0, 스타일 22(바탕글, 본문, 개요 1~10, 쪽 번호, 머리말, 각주, 미주, 메모, 차례 제목, 차례 1~3, 캡션).
- hwp 내보내기 → 다시 열기, hwpx 내보내기 → 다시 열기도 위 수치가 같다.
- **한글의 기본 새 문서와 같은가: 확인하지 못함.** (짐작: 템플릿이 한글 2010이 만든 빈 문서 파일이라 비슷할 것이다.)

### D3-3. 원본 O가 없는 문서를 저장 길이 어떻게 다루나

저장 길(`session/save.rs`)은 O(`snap.base.orig`)가 없으면 못 돌지만, 새 문서도 "빈 문서를 내보낸 바이트"를 O로 삼으면 그대로 돈다. **측정(`d3_blank`, `d3_manager`)**:

- 길 A: O = rhwp 빈 문서 내보내기(hwp 12,800 / hwpx 7,509). 글 넣기: hwp·hwpx 병합 성공(`kept=0 rewritten=1`, DocInfo 원본 그대로), 검증 통과(쪽 1/1), 다시 연 글 맞음. 새 표(2×2) 넣기: hwp 병합 성공(DocInfo가 O와 다름, 받아들임), **hwpx는 `HeaderChanged`로 거절**(빈 문서 테두리 2개가 올-실선이 아니라 rhwp가 테두리를 추가).
- 길 B: O = 템플릿 원본 바이트(13,824). hwp에서 글 넣기·새 표 모두 길 A와 같다. 차이: O가 한글이 만든 파일이다.
- **`DocManager`로 끝까지 (`d3_manager`)**: `open_bytes("새 문서.hwp", blank)`(`session/mod.rs:196`) → 열림 → 글 넣기 → 자동 저장 시도는 `NeedsLocation(NoLocation)`(`session/save.rs:565-566`, `:703-709`) → `save_as`(`session/mod.rs:404`)로 저장 성공 → 저장본을 다시 열면 글 맞음, 쪽 1 → 같은 문서를 또 고치면 이제 자리가 있어 `Saved` 자동 저장 → 다시 열면 "둘째 새 문서 첫 글". hwp·hwpx 모두 같다. 이 길은 `tests/save_session.rs:300`의 기존 시험과 같은 흐름이다.
- `ArchiveInfo`·`orig_sha256`(`session/save.rs:757-765`)은 `snap.base.orig`의 해시를 쓰므로 빈 문서 바이트가 "받은 원본"으로 보관된다(`original_kept=true`, 측정). 그러면 "받은 원본으로 되돌리기"(`session/mod.rs:469` `revert_original`)가 빈 문서로 되돌린다.
- **제품에서 경로를 전제하는 곳**: `commands.rs:147`의 `doc_open_path`만 열기 명령이다(개발 서버). `src-tauri/src/open.rs:33-38`은 `open_path`만 부른다. `open_bytes`는 "시험·개발용"이라 적혀 있다(`session/mod.rs:196` 주석). "새 문서" 명령은 없다. 저장 자리 없음은 이미 일급이다: `SaveReason::NoLocation`(`protocol.rs:501`, 문구 `:537` "저장할 곳이 정해지지 않은 문서입니다"), `save_as_hint`(`session/mod.rs:443`)는 자리가 없으면 폴더 `None`을 돌려준다.

### D3-4. 최소 변경 길 2~3가지

1. **길 1(권장): 빈 문서 내보내기를 `open_bytes`로** (새 명령 `doc_new` 하나 + 이름 "새 문서.hwp" 같은 것). 병합·검증·지문 코드는 그대로. 장점: 가장 작고 측정에서 끝까지 돌았다. 단점: 빈 문서 바이트가 "받은 원본"으로 보관되고 되돌리기가 빈 문서로 가는 의미 어긋남, 저장 자리 없는 첫 저장은 항상 "다른 곳에 저장" 대화 상자를 거쳐야 한다. 완화: 저장 상태 `is_new` 표시를 두어 보관·되돌리기를 건너뛰기(`save.rs:757-765`과 `mod.rs:469` 수정 필요, 짐작: 작은 변경).
2. **길 2: 한글이 만든 템플릿 바이트를 O로** (`blank2010.hwp`를 우리 쪽에 복사). 장점: O가 한글 산물이라 병합 결과가 "한글 파일 + 고친 문단"이 된다. 단점: 템플릿은 rhwp 크레이트 안의 비공개 상수라 복사해야 하고 사용 허락(라이선스)은 **확인하지 못함**. hwpx에는 한글이 만든 템플릿이 없다. 길 1과 효과 차이는 글 한 문단이 rhwp 직렬화로 다시 쓰이는 것뿐이라 이득이 작다(짐작).
3. **길 3: 첫 저장은 R1을 그대로 쓰고 그 파일을 O로 삼기** (병합·검증 건너뜀). 장점: 가짜 원본이 보관에 안 남는다. 단점: `save_one`에 병합 없는 분기를 새로 넣어야 하고(검증이 없는 저장 길이 생김), 측정상 길 1에서도 병합 결과가 R1과 거의 같아서 얻는 것이 적다(짐작). 비권장.

---

## D4. 권장 설계

### D4-1. 표 구조 변경 명령 모양

- 편집 명령(`EditCmd`, `protocol.rs:311`)에 표 연산 묶음을 더한다: `TableInsertRow{table, at_row, below}`, `TableDeleteRow`, `TableInsertCol`, `TableDeleteCol`, `TableMerge{r0,c0,r1,c1}`, `TableSplit{row,col}`, `TableSetColWidths{widths}`, `TableResizeCells{[(cell, dw, dh)]}`, `TableDelete`, `TableCreate{at, rows, cols}`. `table`은 `{section, para, control, path: Vec<CellStep>}`. 최상위 표는 `path` 비움, 칸 안 표는 rhwp의 `*_by_path` 함수(D1-1)로 보낸다. 줄·칸 번호는 칸 일렬 번호가 아니라 (줄, 칸) 좌표로 받는다(D1-4 때문).
- 엔진은 연산 전에 `pos_locked`로 잠긴 단위인지 보고(이미 있는 것), 잠겼으면 거절한다. 칸 안 표는 바깥 최상위 문단 단위로 잠금을 본다(내 시험은 최상위 표만 다룬 것).
- 연산은 `begin_batch_native`/`end_batch_native`로 감싸고 `after_change`를 부른다(내 `apply`와 같다).

### D4-2. 편집 지도(journal)

연산이 고치는 최상위 문단 하나를 `touch`, 새 표가 문단을 늘리면 `split`(문단 수 차이만큼), 문단이 줄면 `remove`. 측정에서 새 표는 문단 +2(예: 3→5)까지 늘 수 있고(`d1_newtable_undo`), 표 지우기는 문단 수가 안 변했다(표본 문서 둘의 `d2_debug_deltable`). 문단 수는 연산 전후에 직접 세어 지도를 맞춘다.

### D4-3. 되돌리기

D1-6 표대로: (가) 문단 수·DocInfo가 안 바뀌는 연산은 `Undo::Fragment`(고친 문단 하나 복제). (나) DocInfo가 느는 연산과 새 표는 통째 사본(`save_snapshot_native`). 되돌린 뒤 글 편집 기록의 위치 규칙은 D1-4 짐작 참고. 다시 하기와 큰 문서의 메모리는 **확인하지 못함**.

### D4-4. 저장 규칙

- 연산이 낀 저장은 병합 `Locked`·`Unsupported`·`HeaderChanged`·검증 실패를 그대로 사용자에게 올리는 현재 방침을 유지(받은 파일은 그대로).
- **연산 시점에 미리 막기**: 표 지우기(와 새 표)는 열린 표여도 다른 잠긴 문단을 바꿀 수 있다(D2-3). 연산 직후 R1과 R0'의 단위 차이를 보고 잠긴 단위가 끼면 그 자리에서 거절(또는 되돌림)해야 사용자가 한참 편집한 뒤에야 저장이 거절되는 일이 없다. 단위 차이 계산은 내보내기 1~3ms(고정 시험)에 단위 해시이므로 가볍다고 **짐작**한다.
- hwpx: (가) `check_cross_refs`에서 `linkListIDRef`·`linkListNextIDRef`를 새 `subList`에 한해 허용하는 규칙(완화판 측정으로 줄·칸 넣기·새 표·칸 나누기가 모두 받아들여지고 표 모양이 같았음), (나) 새 표·칸 배경은 rhwp가 테두리를 새로 만들 때 `HeaderChanged`이므로, 선택지는 (1) 올-실선 테두리가 이미 있는 문서에서만 새 표를 허용(표본의 hwpx 105개 중 78개) 또는 (2) header.xml에 항목을 덧붙이는 병합을 만든다(hwp의 `merge_docinfo`와 같은 일). 칸 배경·테두리 바꾸기는 (2) 없이는 hwpx에서 막는 것이 안전.
- hwp는 `merge_docinfo`가 새 DocInfo 레코드를 받아들이므로 추가 작업이 없다(측정: 새 표 30건, 칸 배경 60건 통과).

### D4-5. 검증에 더할 것

D2-5 그대로: 표 지도(줄·칸·병합·너비·높이·칸 테두리 번호·칸 글)를 저장본 다시 열기와 R1 다시 열기 사이에서 견준다. 표 수도 견준다. 구조 연산이 낀 저장은 쪽 수 오탐(3/300) 처리 방침을 정한다.

### D4-6. 계속 잠가 둘 것

- 잠긴 단위(조사 A: 단위의 11.5%/22.5%, 내 표본: 표의 14.4%/17.9%)의 모든 표 연산.
- hwpx 칸 배경·테두리 바꾸기(header.xml 병합이 생기기 전까지).
- 칸 안 표의 줄·칸 연산은 hwp에서만 시험했다(hwpx는 완화판 없이는 거절). 안쪽 표의 마지막 줄 지우기는 rhwp가 거절한다.
- 열을 넣어 표가 본문 폭을 넘는 경우는 편집은 되지만 너비 조정이 호출자 몫이라, UI가 열 폭을 맞추기 전에는 열 넣기를 막는 것을 권한다(짐작).

### D4-7. 구현 덩어리 수와 순서 (제안)

1. 검증에 표 지도 비교 추가(양식 hwp·hwpx 공통, 이후 모든 덩어리의 안전망).
2. 엔진 표 연산 명령 + 편집 지도 + 조각 되돌리기: 줄·열 넣기/지우기, 합치기·나누기, 열 너비·줄 높이. hwp만 먼저 연다.
3. hwpx 풀기: `linkList` 규칙 + hwpx 시험(줄·칸 넣기, 칸 나누기).
4. 새 표·표 지우기: 문단 수가 바뀌는 연산, 통째 사본 되돌리기, "다른 잠긴 문단을 바꾸나" 미리 검사, hwpx 테두리 정책.
5. 칸 배경·테두리(DocInfo 증가): hwp 먼저, hwpx는 header.xml 덧붙임 병합과 함께.
6. 칸 안 표 경로판(`*_by_path`).
7. 새 문서 명령(`doc_new`, 길 1 + 새 문서 표시로 보관·되돌리기 건너뜀)과 UI. (이 덩어리는 표 연산과 독립이라 아무 때나 가능)

### D4-8. 한글(Hancom Hangul)에서 확인해야 할 것 (여기 환경에 없어 **확인하지 못함**)

- 각 연산으로 만든 hwp·hwpx 저장본이 한글에서 경고 없이 열리고 표가 같게 보이는가(줄·열 넣기의 새 칸 모양, 합친 칸, 열 너비, 쪽 넘는 표).
- hwpx의 새 `subList`의 `linkListIDRef="0"`·`linkListNextIDRef="0"`이 한글에서 문제가 없는가(`hwpx.rs:1343` 완화의 근거).
- 열을 넣은 뒤 표가 본문 폭을 넘을 때 한글이 어떻게 그리나.
- 새 표의 기본 모양(여백 510/510/141/141, 세로 가운데, 올-실선 테두리)이 한글의 새 표와 같은가.
- 빈 문서(A4, 여백 30/30/20/15/15/15mm, 함초롬바탕)가 한글의 기본 새 문서와 같은가. rhwp가 내보낸 빈 hwp·hwpx가 한글에서 열리는가.
- 표 지우기가 다른 문단의 값을 바꾸는 이유(D2-3)와 그 결과가 한글에서 문제가 없는가.
- 표 지우기·줄 지우기 뒤 DocInfo가 O와 달라지는 까닭(D2-3).

---

## 확인한 것 / 짐작 / 확인하지 못한 것 (모아 보기)

**확인한 것**: D1-1 함수 목록과 줄 번호, D1-2·3·4·5·6·7의 측정 결과, D2의 모든 표(`<결과 폴더>/v2`, `<결과 폴더>/linklist`), 칸 합치기·열 너비 뒤 메모리 `common.height`가 낡음, hwpx 줄·열 넣기 거절의 원인(`linkList*IDRef`), `HeaderChanged`의 원인(테두리 증가), 빈 문서의 내용·내보내기·다시 열기, `DocManager`로 새 문서 끝까지(`NoLocation` → 다른 곳에 저장 → 자동 저장), 길 A·B 병합 결과.

**짐작**: 위 본문에서 "짐작"이라 적은 곳(되돌리기 위치 규칙, 문서 크기가 비용을 정함, 쪽 수 오탐 원인, 표 지우기가 다른 문단을 바꾸는 이유, 새 문서 길 2·3의 이득, 연산 시점 검사의 비용).

**확인하지 못한 것**: 한글에서의 모든 확인(D4-8), 다시 하기, 큰 문서의 통째 사본 메모리, 합친 칸을 가로지르는 줄 지우기, 쪽 넘김 머리줄 속성, 칸 안 표의 hwpx 연산(완화판 포함), 새 표·표 지우기의 `blind`, 표 지우기가 DocInfo를 바꾸는 까닭, 새 문서 길 2의 템플릿 사용 허락, `d1_cost` hwpx 검증 시간.

---

## 재현과 원자료

- 시험 파일 `docs/dev/probes/table_spike.rs`(`crates/bitgeul-core/tests/`에 복사)의 시험: `d1_fixture_ops`, `d1_hwpx_unsupported_why`, `d1_inherit`, `d1_cell_index`, `d1_nested`, `d1_undo_compare`, `d1_cost`, `d1_strong_diff`, `d1_newtable_undo`, `d2_corpus_hwp`, `d2_corpus_hwpx`, `d2_debug_deltable`, `d3_blank`, `d3_manager`. 실행: `export CARGO_TARGET_DIR=$W/target-own CARGO_PROFILE_DEV_DEBUG=0; BITGEUL_SPIKE_OUT=<폴더> BITGEUL_CORPUS_DIR=… cargo test -p bitgeul-core -j2 --features testkit --release --test table_spike -- --ignored --nocapture <시험 이름>`. 표본 시험은 `BITGEUL_SPIKE_SKIP=222,791 BITGEUL_SPIKE_STRIDE=10`을 줬다.
- 원자료(`<결과 폴더>/`): `v2/d2_corpus_hwp.tsv`, `v2/d2_corpus_hwpx.tsv`(제품 그대로 최종), `linklist/d2_corpus_hwpx.tsv`(임시 완화판), `d2_corpus_hwp.tsv`·`d2_corpus_hwpx.tsv`(첫 실행, 표지우기 지도 버그 있는 이전판이라 참고만), `v2/d1_fixture_ops.tsv`, `d1_fixture_ops.tsv`(debug), `d1_hwpx_patched_linklist.tsv`, `d1_inherit.txt`, `d1_cell_index.txt`, `d1_nested.txt`, `d1_undo_compare.tsv`, `d1_cost.tsv`, `d1_strong_diff.log`, `d1_newtable_undo.log`, `d2_debug_deltable.log`, `d3_blank.txt`, `d3_manager.txt`, 시험 실행 파일(`table_spike_asis`, `table_spike_asis2`, `table_spike_linklist`).
- 시험 코드 안의 한계: 표본 시험의 편집 지도는 시험이 직접 만들었다. 표본의 hwp 첫 실행은 표 지우기에서 줄어든 문단을 지도에 반영하지 않아 `v2`로 다시 돌렸다(`v2`가 최종). 표 연산의 표본은 문서마다 "첫 열린 최상위 표" 하나라서 칸 안 표·합친 칸 표는 표본에서 비중이 작다(고정 시험으로 보충).

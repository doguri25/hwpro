# M2 조사: 편집 API와 원본 보존 저장 시제품

제품 코드가 아니다. M2 계획을 세우기 전에 rhwp 0.9.2로 직접 돌려 본 실험이고, 결과는 `docs/dev/M2-조사.md`에 정리했다.
작업공간(`Cargo.toml`의 `exclude = ["spikes"]`)에 끼지 않는 독립 프로젝트다.

| 파일 | 하는 일 |
| --- | --- |
| `src/preserve.rs` | HWP 원본 보존 저장 시제품(문단 단위로 원본 바이트를 살리고 고친 문단만 갈아 끼움, DocInfo 3방향 병합) |
| `src/bin/m2a.rs` | 문서 하나에 편집 시나리오(넣기·지우기·나누기·합치기·표 칸·굵게)를 돌려 보존 성질을 잰다 |
| `src/bin/m2b.rs` | 위치 단위, 되돌리기 비용, 조합 입력 비용 확인 |
| `src/bin/m2c.rs` | 편집 지연(넣고 커서 쪽 다시 그리기) 재기 |
| `src/bin/m2d.rs` | HWPX: 맨 위 문단 3방향 + zip 항목 그대로 복사 |
| `src/bin/m2e.rs` | 한컴 한글에서 열어 볼 시험 파일 A~F 만들기: `m2e <문서.hwp> <폴더>` |
| `src/bin/m2s.rs` | 스트림 이름과 크기 보기 |
| `run.py`, `agg_a.py`, `agg_c.py`, `pick.py` | 표본 폴더 전체에 돌리고 모으는 보조 스크립트 |

표본 문서는 저장소에 없다. 바깥 폴더의 문서를 인자로 준다.

```bash
cargo build --release
```

```bash
./target/release/m2e <문서.hwp> <결과 폴더>
```

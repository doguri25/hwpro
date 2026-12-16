//! 한컴 한글 확인 꾸러미: 받은 hwp 하나로 보존 저장 선택지 여섯 파일과 `읽어 보기.txt`를 만든다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m2_hancom -- <in.hwp> <out_dir>`
//!
//! 제품 코드(`DocEngine` + `preserve::merge`)로 만든다(조사 2.4, 스파이크 m2e와 같은 고를 문단 규칙):
//! - A `A_ins_rhwp.hwp`     rhwp 저장 그대로(R1, `/RhwpLineSegTags` 포함)
//! - B `B_ins_keep.hwp`     보존 저장(기본), 고친 문단 줄 배치 = rhwp 계산값
//! - C `C_ins_noseg.hwp`    B에서 고친 문단의 PARA_LINE_SEG를 빼고 줄 수 0
//! - D `D_ins_nobit31.hwp`  B에서 고친 문단 줄 배치의 bit 31을 지움
//! - E `E_split_stale.hwp`  문단 나누기, 손대지 않은 문단은 원본 줄 배치(`KeepOriginal`)
//! - F `F_split_graft.hwp`  문단 나누기, 손대지 않은 문단은 줄 배치만 rhwp 갱신값(`Graft`, 기본)
//!
//! 고칠 문단: 첫 문단이 아니고 글이 6자 이상인 문단들의 가운데, 글자 자리는 문단 길이의 절반.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, EditedLineSeg, LayoutPolicy, PreserveOptions};
use bitgeul_core::protocol::{EditCmd, TextPos};

struct Made {
    name: &'static str,
    what: &'static str,
    bytes: Vec<u8>,
    /// 편집 직후 메모리 쪽 수.
    pages_edit: u32,
    /// 검증(보존본 = R1 다시 열기 쪽 수, 문단 글 같음). A는 R1 자신이라 다시 열기만 본다.
    verified: Result<(), String>,
}

fn run(input: &Path, out_dir: &Path) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|e| format!("읽기: {e}"))?;
    let probe = DocEngine::open(&bytes).map_err(|e| format!("열기: {:?} {}", e.code, e.detail))?;
    if !probe.editability().editable {
        return Err(format!("고칠 수 없는 문서: {:?}", probe.editability().reason));
    }
    let mut cands = Vec::new();
    for (s, sec) in probe.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push((s as u32, p as u32, (n / 2) as u32, para.text.chars().take(12).collect::<String>()));
            }
        }
    }
    let Some((sec, para, offset, head)) = cands.get(cands.len() / 2).cloned() else {
        return Err("고칠 문단(첫 문단이 아니고 6자 이상)이 없음".into());
    };
    let pages_orig = probe.page_count();
    drop(probe);
    let at = TextPos { section: sec, para, offset, cell: Vec::new() };

    let mut made: Vec<Made> = Vec::new();
    // 넣기: A·B·C·D
    {
        let mut e = DocEngine::open(&bytes).map_err(|e| format!("열기: {:?}", e.code))?;
        e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0)
            .map_err(|e| format!("넣기: {:?} {}", e.code, e.detail))?;
        let pages_edit = e.page_count();
        let snap = e.export_for_save().map_err(|e| format!("내보내기: {:?} {}", e.code, e.detail))?;
        let reopen = DocEngine::open(&snap.r1).map(|d| d.page_count());
        made.push(Made {
            name: "A_ins_rhwp.hwp",
            what: "rhwp 저장 그대로(R1)",
            bytes: snap.r1.clone(),
            pages_edit,
            verified: match reopen {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("다시 열기 {:?}", e.code)),
            },
        });
        let variants = [
            ("B_ins_keep.hwp", "보존 저장(기본)", EditedLineSeg::Keep),
            ("C_ins_noseg.hwp", "보존 저장, 고친 문단 줄 배치 뺌", EditedLineSeg::Strip),
            ("D_ins_nobit31.hwp", "보존 저장, 고친 문단 줄 배치 bit 31 지움", EditedLineSeg::ClearBit31),
        ];
        for (name, what, seg) in variants {
            let opt = PreserveOptions { edited_lineseg: seg, ..PreserveOptions::default() };
            let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &opt).map_err(|e| format!("{name}: {e}"))?;
            let verified = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map(drop).map_err(|f| format!("{f:?}"));
            made.push(Made { name, what, bytes: out, pages_edit, verified });
        }
    }
    // 나누기: E·F
    {
        let mut e = DocEngine::open(&bytes).map_err(|e| format!("열기: {:?}", e.code))?;
        e.apply(&[EditCmd::SplitParagraph { at: at.clone() }], 0)
            .map_err(|e| format!("나누기: {:?} {}", e.code, e.detail))?;
        let pages_edit = e.page_count();
        let snap = e.export_for_save().map_err(|e| format!("내보내기: {:?} {}", e.code, e.detail))?;
        let variants = [
            ("E_split_stale.hwp", "문단 나누기, 뒤 문단 줄 배치는 원본", LayoutPolicy::KeepOriginal),
            ("F_split_graft.hwp", "문단 나누기, 뒤 문단 줄 배치만 rhwp 갱신값", LayoutPolicy::Graft),
        ];
        for (name, what, layout) in variants {
            let opt = PreserveOptions { layout, ..PreserveOptions::default() };
            let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &opt).map_err(|e| format!("{name}: {e}"))?;
            let verified = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map(drop).map_err(|f| format!("{f:?}"));
            made.push(Made { name, what, bytes: out, pages_edit, verified });
        }
    }

    std::fs::create_dir_all(out_dir).map_err(|e| format!("폴더 만들기: {e}"))?;
    let mut rows = String::new();
    for m in &made {
        std::fs::write(out_dir.join(m.name), &m.bytes).map_err(|e| format!("{} 쓰기: {e}", m.name))?;
        let reopen = DocEngine::open(&m.bytes).map(|d| d.page_count());
        let line = format!(
            "{:<20} {:<40} 편집 직후 {}쪽, rhwp 다시 열기 {}, 검증 {}",
            m.name,
            m.what,
            m.pages_edit,
            match &reopen {
                Ok(p) => format!("{p}쪽"),
                Err(e) => format!("실패({:?})", e.code),
            },
            match &m.verified {
                Ok(()) => "통과".to_string(),
                Err(f) => format!("실패({f})"),
            }
        );
        println!("{line}");
        let _ = writeln!(rows, "  {line}");
    }

    let readme = format!(
        "빛글 보존 저장 — 한컴 한글 확인 꾸러미\n\
         \n\
         원본: {input_name} ({pages_orig}쪽)\n\
         고친 자리: 구역 {sec}, 문단 {para}(0부터 셈), 글자 {offset}번째 자리.\n\
         그 문단은 \"{head}…\"로 시작합니다.\n\
         A~D는 그 자리에 \"가\" 한 글자를 넣었고, E·F는 그 자리에서 문단을 나눴습니다.\n\
         \n\
         파일\n{rows}\n\
         한컴 한글에서 볼 것 4가지\n\
         1. 여섯 파일이 모두 오류·손상 경고 없이 열리는가. 열리지 않거나 \"복구\"를 묻는 파일이 있으면 그 이름을 적어 주세요.\n\
         2. 고친 문단(A~D)이 원본과 같은 글꼴·줄 간격으로 보이고, 글자가 겹치거나 줄이 잘못 나뉘지 않는가.\n   \
         A(rhwp 그대로)와 B·C·D 가운데 어느 것이 원본과 가장 같아 보이는지 적어 주세요.\n\
         3. 나눈 문단 뒤의 문단들(E·F)이 제자리에 있는가. 겹치거나 빈 줄이 생기거나 쪽이 이상하게 넘어가지 않는가.\n   \
         E와 F가 다르게 보이면 어느 쪽이 맞는지 적어 주세요.\n\
         4. 쪽 수가 원본({pages_orig}쪽)이나 위 \"편집 직후\" 쪽 수와 같은가. 다른 파일은 이름과 한글이 보여 준 쪽 수를 적어 주세요.\n\
         \n\
         고치지 않은 다른 문단·표·그림·머리말이 원본과 달라 보이면 그것도 알려 주세요(보존 저장은 그것들을 원본 바이트 그대로 둡니다).\n",
        input_name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    );
    std::fs::write(out_dir.join("읽어 보기.txt"), readme).map_err(|e| format!("읽어 보기 쓰기: {e}"))?;
    println!("{}에 여섯 파일과 읽어 보기.txt를 썼습니다.", out_dir.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 3 {
        eprintln!("사용법: m2_hancom <in.hwp> <out_dir>");
        return ExitCode::from(2);
    }
    match run(Path::new(&args[1]), Path::new(&args[2])) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("꾸러미를 만들지 못했습니다: {e}");
            ExitCode::FAILURE
        }
    }
}

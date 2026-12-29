#![cfg(feature = "testkit")]
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, save, section_xml, Place, NOW};
#[test]
fn why() {
    let place = Place::Body;
    for (paras, cmd) in [
        (&["{D{M나}}라", "딴 문단"][..], EditCmd::JoinWithPrevious { at: place.at(1, 0) }),
        (&["{S{D하카차가}}", "딴 문단"][..], EditCmd::SplitParagraph { at: place.at(0, 0) }),
        (&["", "아마카{M{D타카}}가자바", "딴 문단"][..], EditCmd::SplitParagraph { at: place.at(1, 0) }),
    ] {
        let bytes = build(place, true, paras);
        let mut e = DocEngine::open(&bytes).unwrap();
        let was = format!("{:#?}", e.core_for_test().document().sections[0].paragraphs[..paras.len()].to_vec());
        e.apply(&[cmd], NOW).unwrap();
        e.undo(NOW).unwrap();
        let now = format!("{:#?}", e.core_for_test().document().sections[0].paragraphs[..paras.len()].to_vec());
        let (a, b): (Vec<_>, Vec<_>) = (was.lines().collect(), now.lines().collect());
        eprintln!("== {paras:?} {} {}", a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(&b).enumerate() { if x != y { eprintln!("{i}: {x} | {y}"); } }
        let x = section_xml(&save(&mut e).unwrap());
        let o = section_xml(&bytes);
        let k = o.bytes().zip(x.bytes()).position(|(a, b)| a != b);
        if let Some(k) = k { eprintln!("O {}\nN {}", o[..].chars().skip(o[..k.saturating_sub(60)].chars().count()).take(300).collect::<String>(), x.chars().skip(o[..k.saturating_sub(60)].chars().count()).take(300).collect::<String>()); }
    }
}

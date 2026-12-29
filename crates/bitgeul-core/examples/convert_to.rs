//! 문서를 다른 형식으로 바꿔 본다: `convert_to <문서> <나갈 파일(.md)>`. 달라지는 것을 적고 그림은 옆 폴더에 둔다.
use bitgeul_core::convert;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &args[..] else { panic!("쓰는 법: convert_to <문서> <나갈 파일>") };
    let made = {
        let bytes = std::fs::read(from).unwrap();
        if to.ends_with(".odt") { convert::to_odt(&bytes) } else { convert::to_markdown(&bytes) }.unwrap()
    };
    std::fs::write(to, &made.bytes).unwrap();
    println!("{:#?}\n그림 {}", made.notes, made.pictures.len());
}

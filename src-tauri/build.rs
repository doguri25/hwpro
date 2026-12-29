fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        link_clang_runtime();
    }
    tauri_build::build()
}

/// whisper의 Metal 코드가 쓰는 `@available`은 `__isPlatformVersionAtLeast`를 부른다. rustc는 그 함수가 든 clang의 실행 도움 라이브러리를 잇지
/// 않고 표준 라이브러리의 것으로 대신하는데, 배포판의 `lto = "fat"`은 C에서만 부르는 그것을 지워 링크가 깨진다. 그래서 clang의 것을 잇는다.
/// 이미 있는 이름이면 링커가 여기서 꺼내 오지 않는다.
fn link_clang_runtime() {
    let out = std::process::Command::new("clang").arg("--print-runtime-dir").output();
    let dir = out.ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8(o.stdout).ok());
    let lib = dir.map(|d| std::path::Path::new(d.trim()).join("libclang_rt.osx.a")).filter(|p| p.is_file());
    match lib {
        Some(p) => println!("cargo:rustc-link-arg-bins={}", p.display()),
        None => println!("cargo:warning=clang의 libclang_rt.osx.a를 찾지 못했습니다. 배포판 링크가 깨질 수 있습니다."),
    }
}

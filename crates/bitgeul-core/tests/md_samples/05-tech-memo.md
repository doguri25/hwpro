# 빌드 메모

설치 순서는 아래와 같다.

```sh
cargo build --release
./target/release/app --help
```

설정 파일 예시:

```toml
[server]
port = 8080
```

빌드가 끝나면 시험을 돌린다.

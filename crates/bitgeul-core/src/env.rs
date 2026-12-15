//! 환경 변수 위생. 조판이 사용자 환경에 따라 달라지지 않게 `RHWP_*`를 지운다.

/// 이름이 `RHWP_`로 시작하는 환경 변수를 모두 지운다. 스레드를 만들기 전에 한 번 부른다.
pub fn scrub_rhwp_env() {
    // 지우는 동안 목록이 바뀌지 않게 이름을 먼저 모은다. 유니코드가 아닌 이름도 다룬다.
    let names: Vec<std::ffi::OsString> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.as_encoded_bytes().starts_with(b"RHWP_"))
        .collect();
    for name in names {
        std::env::remove_var(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_removes_only_rhwp_vars() {
        std::env::set_var("RHWP_BITGEUL_TEST_X", "1");
        std::env::set_var("RHWP_BITGEUL_TEST_Y", "2");
        std::env::set_var("BITGEUL_ENV_TEST_KEEP", "3");
        scrub_rhwp_env();
        assert!(std::env::var_os("RHWP_BITGEUL_TEST_X").is_none());
        assert!(std::env::var_os("RHWP_BITGEUL_TEST_Y").is_none());
        assert_eq!(std::env::var("BITGEUL_ENV_TEST_KEEP").unwrap(), "3");
        assert!(std::env::var_os("PATH").is_some());
    }
}

#!/usr/bin/env bash
# deb 묶음에 SHA256SUMS를 만들고, GPG 비밀 키가 있으면 분리 서명(SHA256SUMS.asc)도 만든다.
#
# 쓰는 법: scripts/sign-deb.sh <deb가 있는 폴더>
#          scripts/sign-deb.sh --self-test
# 환경 변수(모두 선택): GPG_PRIVATE_KEY(armor 형식 비밀 키), GPG_PASSPHRASE(키에 암호가 있을 때)
# 비밀 값은 환경 변수로만 받고, 출력하지 않으며, 명령 인자로 넘기지 않는다.
set -euo pipefail

TMP_DIRS=()
cleanup() {
  local d
  # 자가 시험이 만든 키링 폴더마다 gpg-agent를 먼저 끈다(실패해도 넘어간다)
  for d in "${TMP_DIRS[@]+"${TMP_DIRS[@]}"}"; do
    [ -d "$d" ] || continue
    local k
    for k in "$d"/key-*; do
      [ -d "$k" ] && { gpgconf --homedir "$k" --kill gpg-agent >/dev/null 2>&1 || true; }
    done
  done
  for d in "${TMP_DIRS[@]+"${TMP_DIRS[@]}"}"; do
    [ -n "$d" ] && [ -d "$d" ] && rm -rf -- "$d"
  done
}
trap cleanup EXIT

sign_dir() {
  local dir=$1
  [ -d "$dir" ] || { echo "폴더가 없습니다: $dir" >&2; return 1; }
  (
    cd "$dir"
    shopt -s nullglob
    local debs=(*.deb)
    if [ "${#debs[@]}" -eq 0 ]; then
      echo "deb 파일이 없습니다: $dir" >&2
      exit 1
    fi
    # 글롭은 정렬되어 나오지만 로캘에 기대지 않도록 한 번 더 고정 정렬한다
    mapfile -t debs < <(printf '%s\n' "${debs[@]}" | LC_ALL=C sort)
    rm -f -- SHA256SUMS SHA256SUMS.asc
    sha256sum -- "${debs[@]}" > SHA256SUMS
    echo "SHA256SUMS를 만들었습니다 (${#debs[@]}개)."

    if [ -z "${GPG_PRIVATE_KEY:-}" ]; then
      echo "GPG 키가 없어 서명하지 않았습니다."
      exit 0
    fi

    local home
    home=$(mktemp -d)
    chmod 700 "$home"
    # 서브셸 안이라 바깥 trap이 듣지 않는다: 임시 키링은 여기서 끝날 때 지운다
    # gpg-agent가 키링 폴더에 남지 않도록 먼저 끈다(실패해도 넘어간다)
    trap 'gpgconf --homedir "$home" --kill gpg-agent >/dev/null 2>&1 || true; rm -rf -- "$home"' EXIT
    export GNUPGHOME=$home
    printf '%s\n' "$GPG_PRIVATE_KEY" | gpg --batch --quiet --import 2>/dev/null
    local args=(--batch --yes --pinentry-mode loopback --detach-sign --armor --output SHA256SUMS.asc)
    if [ -n "${GPG_PASSPHRASE:-}" ]; then
      # 암호는 파일 설명자(프로세스 치환)로만 넘긴다
      gpg "${args[@]}" --passphrase-fd 3 SHA256SUMS 3< <(printf '%s' "$GPG_PASSPHRASE")
    else
      gpg "${args[@]}" --passphrase '' SHA256SUMS
    fi
    echo "SHA256SUMS.asc를 만들었습니다 (GPG 분리 서명)."
  )
}

make_key() { # make_key <홈> <암호(빈 문자열이면 없음)>
  local home=$1 pass=$2
  mkdir -p "$home"; chmod 700 "$home"
  GNUPGHOME=$home gpg --batch --quiet --pinentry-mode loopback --passphrase "$pass" \
    --quick-generate-key "시험 <test@example.invalid>" ed25519 sign never 2>/dev/null
}

self_test() {
  local root
  root=$(mktemp -d)
  TMP_DIRS+=("$root")
  local self
  self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
  local fail=0

  mkdir -p "$root/a" "$root/b" "$root/c" "$root/empty"
  local d
  for d in a b c; do
    printf 'one' > "$root/$d/b-one.deb"; printf 'two' > "$root/$d/a-two.deb"
  done

  # ① 키 없이: SHA256SUMS만, 검사 통과, 차례 고정, 경로 없음
  env -u GPG_PRIVATE_KEY -u GPG_PASSPHRASE "$self" "$root/a" > "$root/a.out"
  [ ! -e "$root/a/SHA256SUMS.asc" ] || { echo "실패①: 키 없이 .asc가 생김"; fail=1; }
  (cd "$root/a" && sha256sum -c SHA256SUMS >/dev/null) || { echo "실패①: sha256sum -c"; fail=1; }
  [ "$(cut -d' ' -f3- "$root/a/SHA256SUMS" | tr '\n' ,)" = "a-two.deb,b-one.deb," ] \
    || { echo "실패①: 이름·차례"; fail=1; }
  grep -q "GPG 키가 없어 서명하지 않았습니다" "$root/a.out" || { echo "실패①: 안내 문구"; fail=1; }

  # ② 키가 있으면(암호 있는 것, 없는 것): .asc가 나오고 gpg --verify 통과
  local mode pass dir
  for mode in nopass withpass; do
    if [ "$mode" = nopass ]; then pass=''; dir=b; else pass='시험-암호'; dir=c; fi
    make_key "$root/key-$mode" "$pass"
    local priv
    priv=$(GNUPGHOME=$root/key-$mode gpg --batch --pinentry-mode loopback --passphrase "$pass" \
      --armor --export-secret-keys 2>/dev/null)
    GPG_PRIVATE_KEY=$priv GPG_PASSPHRASE=$pass "$self" "$root/$dir" > "$root/$dir.out"
    [ -s "$root/$dir/SHA256SUMS.asc" ] || { echo "실패②($mode): .asc 없음"; fail=1; continue; }
    GNUPGHOME=$root/key-$mode gpg --batch --verify "$root/$dir/SHA256SUMS.asc" "$root/$dir/SHA256SUMS" 2>/dev/null \
      || { echo "실패②($mode): gpg --verify"; fail=1; }
    # 서명한 뒤 SHA256SUMS를 바꾸면 검증이 깨져야 한다
    printf 'x' >> "$root/$dir/SHA256SUMS"
    if GNUPGHOME=$root/key-$mode gpg --batch --verify "$root/$dir/SHA256SUMS.asc" "$root/$dir/SHA256SUMS" 2>/dev/null; then
      echo "실패②($mode): 변조를 못 잡음"; fail=1
    fi
    # 임시 키링이 안 남았는지(출력에 비밀 값이 없는지)
    if grep -qF -- "$pass" "$root/$dir.out" && [ -n "$pass" ]; then echo "실패②($mode): 출력에 암호"; fail=1; fi
    if grep -q "BEGIN PGP" "$root/$dir.out"; then echo "실패②($mode): 출력에 키"; fail=1; fi
  done

  # ③ deb가 없으면 1
  local rc=0
  "$self" "$root/empty" >/dev/null 2>&1 || rc=$?
  [ "$rc" -eq 1 ] || { echo "실패③: 종료 코드 $rc"; fail=1; }

  if [ "$fail" -eq 0 ]; then echo "self-test 통과"; else echo "self-test 실패" >&2; return 1; fi
}

case "${1:-}" in
  --self-test) self_test ;;
  ""|-h|--help) echo "쓰는 법: $0 <deb가 있는 폴더> | --self-test" >&2; [ -n "${1:-}" ] || exit 2 ;;
  *) sign_dir "$1" ;;
esac

#!/usr/bin/env bash
# 서명 방법마다 새 판이 옛 판의 열쇠를 묻지 않고 읽는지 본다. GitHub의 맥에서만(열쇠고리를 새로 만든다). 인증서는 그 자리에서 만들고 버린다.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; w="$(mktemp -d)"; cd "$w"; sw_vers | sed -n 2p
security create-keychain -p p k.keychain; security unlock-keychain -p p k.keychain; security set-keychain-settings k.keychain
security list-keychains -d user -s k.keychain; security default-keychain -d user -s k.keychain
/usr/bin/openssl version
printf '[req]\ndistinguished_name=d\nx509_extensions=e\nprompt=no\n[d]\nCN=bitgeul check\n[e]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n' > c.cnf
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 3650 -config c.cnf 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey k.pem -in c.pem -out c.p12 -passout pass:x
security import c.p12 -k k.keychain -P x -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k p k.keychain >/dev/null
echo "보통 찾기:"; security find-identity -v -p codesigning k.keychain; echo "믿지 않는 것까지:"; security find-identity -p codesigning k.keychain
sha="$(security find-identity -p codesigning k.keychain | grep -o '[0-9A-F]\{40\}' | head -1)"
for how in adhoc self; do
  for n in 1 2; do
    clang -fobjc-arc -DVERSION=$n -framework Foundation -framework Security "$here/kc.m" -o $how$n
    if [ $how = adhoc ]; then id=-; else id="$sha"; fi
    codesign --force -i kr.bitgeul.check --options runtime --sign "$id" $how$n; codesign -d -r- $how$n 2>&1 | tail -1
  done
  ./${how}1 put s-$how; ./${how}1 get s-$how; ./${how}2 get s-$how
  security dump-keychain -a k.keychain 2>/dev/null | grep -A60 "s-$how" | grep -E "partition|description|cdhash|requirement|authorizations" | head -12
done
echo "--- 넘겨주기"; ./adhoc1 put s-hand; ./adhoc1 give s-hand ./adhoc2; ./adhoc2 get s-hand; ./adhoc1 get s-hand

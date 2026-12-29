#!/usr/bin/env python3
"""문서 글꼴을 만든다. 빌드 때마다 돌리지 않는다. 바탕·굴림·돋움·궁서·고운바탕·고운돋움은 한글 부분집합 woff2로 바꾸고,
나눔고딕·나눔명조는 예약 글꼴 이름이 있어 저자가 낸 TTF를 한 바이트도 바꾸지 않고 그대로 옮긴다.
결과 파일은 저장소에 들어 있다(ui/src/assets/docfonts/). 원본이나 범위를 바꿀 때만 다시 돌린다.

실행(ui 폴더 밖 어디서나. 믿을 수 없는 내려받은 파일이 있는 폴더에서 돌리지 않는다):
    python3 -I -m venv V && V/bin/pip install fonttools==4.69.1 brotli==1.2.1
    V/bin/python -I ui/scripts/gen-docfonts.py [--src 원본TTF가_있는_폴더] [--out 내보낼_폴더]

--src 가 없으면 아래 주소에서 받는다(내려받는 곳은 임시 폴더). 받은 파일의 SHA-256이 아래 값과 다르면 멈춘다.
이 스크립트는 문서 글꼴을 만들 때만 인터넷을 쓴다. 앱은 실행 중 인터넷을 쓰지 않는다.

도구 버전: Python 3.12~3.13, fonttools 4.69.1, brotli 1.2.1 (fonttools의 woff2 출력에 필요).

다시 돌렸을 때: 같은 원본·같은 도구 버전이면 바이트까지 같은 파일이 나온다(head.modified에 지금 시각을 넣지 않도록
TTFont를 recalcTimestamp=False로 연다. 이것을 빼면 매번 달라진다. 두 번 돌려 sha256이 같음을 확인했다).
fonttools나 brotli 버전이 다르면 압축 결과나 표 순서가 달라져 바이트가 달라질 수 있다. 글자 내용(cmap)은
같으며, 이 스크립트가 끝에 출력하는 검사(한글 음절 11,172자, 기본 라틴 95자)로 확인한다.
"""
import argparse
import hashlib
import os
import shutil
import sys
import tempfile
import urllib.request

from fontTools import version as FT_VERSION
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

RAW = 'https://raw.githubusercontent.com/google/fonts/main/ofl'

# 원본(구글 폰트 저장소 ofl/<폴더>/) — 내보낼 이름: (폴더, 파일, SHA-256). 바탕·굴림·돋움은 2026-12-15, 나머지는 2026-12-29에 받은 것.
SOURCES = {
    'Batang-hangul-400': ('batang', 'Batang-Regular.ttf', '0929031e799b2feadda22208c58f503515e6f8fa2eaba75acd2e6847d73fc54b'),
    'Gulim-hangul-400': ('gulim', 'Gulim-Regular.ttf', 'a435857b8ffe2102f8faa7cf098d0d48b1d01d951c1c8326770848203bb7b5c2'),
    'Dotum-hangul-400': ('dotum', 'Dotum-Regular.ttf', '12f749ac462e547e3f4073227bb3b2b4c116062fc7546fbdadaa04e5e9f88b12'),
    'Gungsuh-hangul-400': ('gungsuh', 'Gungsuh-Regular.ttf', 'e0887c3b3a92f0ebc604cbd5e94ad6d0dad4ed3ffa624f6bae9a95f2d4d06735'),
    'GowunBatang-hangul-400': ('gowunbatang', 'GowunBatang-Regular.ttf', '466c593e7147412e748af4856d5ad14709b5a860bdf62b9c2546f2c5874e9849'),
    'GowunBatang-hangul-700': ('gowunbatang', 'GowunBatang-Bold.ttf', 'dbfcaa646e5831e7478524924f02906f550285a5050699b4e38c9950b3ec4b94'),
    'GowunDodum-hangul-400': ('gowundodum', 'GowunDodum-Regular.ttf', 'a6e457933227483a11758fd0947bc74422a106d46f0bf057fdaa5af94a30067d'),
}

# 이름 표에 덧붙이는 글꼴 이름. 원본에는 영어 이름뿐인데 문서에는 한글 이름이 적힌다. 화면은 @font-face가 이름을 정하지만 PDF는
# 글꼴 파일 안의 이름으로 찾는다(crates/bitgeul-core/src/docfonts.rs). 모두 예약 글꼴 이름이 없는 글꼴이다.
NAMES = {
    'Batang-hangul-400': ['바탕'],
    'Gulim-hangul-400': ['굴림', '굴림체', 'GulimChe'],
    'Dotum-hangul-400': ['돋움'],
    'Gungsuh-hangul-400': ['궁서'],
    'GowunBatang-hangul-400': ['고운바탕'],
    'GowunBatang-hangul-700': ['고운바탕'],
    'GowunDodum-hangul-400': ['고운돋움'],
}
# 덧붙이는 차례대로 쓰는 자리: (플랫폼, 부호화, 언어). 첫 자리가 윈도우 한국어, 나머지는 언어가 없는 유니코드 자리다.
NAME_SLOTS = [(3, 1, 0x412), (0, 3, 0), (0, 4, 0)]

# 바꾸지 않고 그대로 옮기는 것. 저작권 줄에 예약 글꼴 이름(Nanum…)이 있어 부분집합이나 형식 바꾸기를 하지 않는다.
# 앱 묶음이 실행 파일에 담을 때 무손실로 눌러 담으므로 크기는 woff2의 1.3배쯤이다.
COPIES = {
    'NanumGothic-Regular.ttf': ('nanumgothic', 'NanumGothic-Regular.ttf', '76f45ef4a6bcff344c837c95a7dcc26e017e38b5846d5ae0cdcb5b86be2e2d31'),
    'NanumGothic-Bold.ttf': ('nanumgothic', 'NanumGothic-Bold.ttf', 'f96298f9fb18e364d2370f4c3ce948ac67a2b61af992d7234bc15c42b033c674'),
    'NanumMyeongjo-Regular.ttf': ('nanummyeongjo', 'NanumMyeongjo-Regular.ttf', '7ed9e8653a8ed04285d51dc343ffea6eb3d9c73afc27383ea8929ee4ffd03205'),
    'NanumMyeongjo-Bold.ttf': ('nanummyeongjo', 'NanumMyeongjo-Bold.ttf', 'bc9ed8e60d93fe6db054b8fb988481b625f2eef8cb2317ad0e9834681b8fe3f3'),
}

# 남기는 유니코드 범위(한자 제외). docs/dev/글꼴-조사.md 6절과 같다.
RANGES = [
    (0x0020, 0x007E),  # 기본 라틴
    (0x00A0, 0x00FF),  # 라틴 1 보충
    (0x1100, 0x11FF),  # 한글 자모
    (0x2000, 0x27BF),  # 일반 문장 부호 ~ 딩뱃
    (0x2E80, 0x2FFF),  # CJK 부수
    (0x3000, 0x303F),  # CJK 기호와 문장 부호
    (0x3130, 0x318F),  # 호환용 한글 자모
    (0x3200, 0x33FF),  # 둘러싼 CJK 글자, CJK 호환
    (0xAC00, 0xD7A3),  # 한글 음절 11,172자
    (0xFF00, 0xFFEF),  # 반각·전각 형태
]
UNICODES = [c for a, b in RANGES for c in range(a, b + 1)]
HANGUL = range(0xAC00, 0xD7A4)
BASIC_LATIN = range(0x20, 0x7F)


def sha256(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


def fetch(src_dir, source, tmp):
    folder, name, want = source
    if src_dir:
        path = os.path.join(src_dir, name)
    else:
        path = os.path.join(tmp, name)
        url = f'{RAW}/{folder}/{name}'
        print(f'받는 중: {url}')
        urllib.request.urlretrieve(url, path)
    got = sha256(path)
    if got != want:
        sys.exit(f'{name}: SHA-256이 다르다.\n  기대 {want}\n  실제 {got}\n원본이 바뀌었다면 이 파일의 SHA와 조사 문서를 함께 고친다.')
    return path


def build(ttf, names, out):
    opts = Options()
    opts.flavor = 'woff2'
    opts.name_IDs = list(range(0, 15))  # 저작권(0)·사용 조건(13, 14)까지 이름 표를 남긴다
    opts.notdef_outline = True
    opts.recalc_timestamp = False
    font = TTFont(ttf, recalcTimestamp=False)  # 켜 두면 head.modified에 지금 시각이 들어가 바이트가 매번 달라진다
    sub = Subsetter(opts)
    sub.populate(unicodes=UNICODES)
    sub.subset(font)
    for name, slot in zip(names, NAME_SLOTS):
        font['name'].setName(name, 1, *slot)
    font.flavor = 'woff2'
    font.save(out)


def verify(path):
    font = TTFont(path)
    cmap = font.getBestCmap()
    miss_h = sum(1 for c in HANGUL if c not in cmap)
    miss_l = sum(1 for c in BASIC_LATIN if c not in cmap)
    extra_hanja = sum(1 for c in range(0x4E00, 0xA000) if c in cmap)
    name = font['name'].getDebugName(0) or ''
    print(f'  한글 음절 {len(HANGUL) - miss_h}/{len(HANGUL)}, 기본 라틴 {len(BASIC_LATIN) - miss_l}/{len(BASIC_LATIN)}, '
          f'한자(4E00-9FFF) {extra_hanja}자, 글자 수 {len(cmap)}')
    print(f'  저작권 줄: {name}')
    if miss_h or miss_l:
        sys.exit(f'{path}: 빠진 글자가 있다.')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--src', help='원본 TTF가 든 폴더(없으면 내려받음)')
    ap.add_argument('--out', default=os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'src', 'assets', 'docfonts'))
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    print(f'fonttools {FT_VERSION}, Python {sys.version.split()[0]}')
    with tempfile.TemporaryDirectory() as tmp:
        for name, source in SOURCES.items():
            out = os.path.join(args.out, f'{name}.woff2')
            build(fetch(args.src, source, tmp), NAMES[name], out)
            report(name, out)
        for name, source in COPIES.items():
            out = os.path.join(args.out, name)
            shutil.copyfile(fetch(args.src, source, tmp), out)
            report(name, out)


def report(name, path):
    print(f'{name}: {os.path.getsize(path)} 바이트, sha256 {sha256(path)}')
    verify(path)


if __name__ == '__main__':
    main()

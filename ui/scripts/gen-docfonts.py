#!/usr/bin/env python3
"""문서 글꼴(Batang·Gulim·Dotum 한글 부분집합 woff2)을 만든다. 빌드 때마다 돌리지 않는다.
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
import sys
import tempfile
import urllib.request

from fontTools import version as FT_VERSION
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

RAW = 'https://raw.githubusercontent.com/google/fonts/main/ofl'

# 원본(구글 폰트 저장소 ofl/<이름>/) — 파일 이름과 SHA-256. 2026-12-15에 받은 것.
SOURCES = {
    'Batang': ('batang', 'Batang-Regular.ttf', '0929031e799b2feadda22208c58f503515e6f8fa2eaba75acd2e6847d73fc54b'),
    'Gulim': ('gulim', 'Gulim-Regular.ttf', 'a435857b8ffe2102f8faa7cf098d0d48b1d01d951c1c8326770848203bb7b5c2'),
    'Dotum': ('dotum', 'Dotum-Regular.ttf', '12f749ac462e547e3f4073227bb3b2b4c116062fc7546fbdadaa04e5e9f88b12'),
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


def fetch(src_dir, family, tmp):
    folder, name, want = SOURCES[family]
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


def build(ttf, out):
    opts = Options()
    opts.flavor = 'woff2'
    opts.name_IDs = list(range(0, 15))  # 저작권(0)·사용 조건(13, 14)까지 이름 표를 남긴다
    opts.notdef_outline = True
    opts.recalc_timestamp = False
    font = TTFont(ttf, recalcTimestamp=False)  # 켜 두면 head.modified에 지금 시각이 들어가 바이트가 매번 달라진다
    sub = Subsetter(opts)
    sub.populate(unicodes=UNICODES)
    sub.subset(font)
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
        for family in SOURCES:
            ttf = fetch(args.src, family, tmp)
            out = os.path.join(args.out, f'{family}-hangul-400.woff2')
            build(ttf, out)
            print(f'{family}: {os.path.getsize(out)} 바이트, sha256 {sha256(out)}')
            verify(out)


if __name__ == '__main__':
    main()

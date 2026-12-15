# src/lib/theme/fonts.css 를 다시 만든다 (굵기를 바꿀 때만). 실행: python3 ui/scripts/gen-fonts.py (ui 폴더에서)
import re
base = 'node_modules/@fontsource'
out = ['/* 자동 생성: scripts/gen-fonts.py. 실제로 쓰는 굵기만, woff2만 묶는다. 실행 중 인터넷을 쓰지 않는다. */']
spec = {'gothic-a1': [400, 700, 900], 'ibm-plex-sans-kr': [400, 700]}
for pkg, ws in spec.items():
    for sub in ['korean', 'latin']:
        for w in ws:
            css = open(f'{base}/{pkg}/{sub}-{w}.css').read()
            css = re.sub(r"src:[^;]*;", f"src: url(../../../node_modules/@fontsource/{pkg}/files/{pkg}-{sub}-{w}-normal.woff2) format('woff2');", css)
            out.append(css.strip())
open('src/lib/theme/fonts.css', 'w').write('\n'.join(out) + '\n')

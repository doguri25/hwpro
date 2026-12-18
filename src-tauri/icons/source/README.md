# 앱 아이콘 '빛 틈' 원본

어두운 판 한가운데 세로로 난 가는 틈에서 오로라 빛(위 청록 → 아래 보라)이 새어 나온다. 그 틈은 글 쓰는 커서이기도 하다. 색은 `docs/design/tokens.json`의 오로라 테마 값이다.

| 원본 | 모양 | 여기서 나오는 파일 |
| --- | --- | --- |
| `bitgeul.svg` | 맥 규격: 1024 캔버스, 824×824 둥근 사각형 판(반지름 185), 바깥 여백과 그림자 | `icons/icon.icns` |
| `bitgeul-flat.svg` | 같은 그림을 틀·여백 없이(판이 캔버스를 채움), 가장자리 선을 조금 밝게 | `icons/32x32.png`, `icons/64x64.png`, `icons/128x128.png`, `icons/128x128@2x.png`(256×256), `icons/icon.png`(512×512) |

두 원본의 그림 내용(`<g id="art">`)은 같다. 하나를 고치면 다른 하나도 똑같이 고친다.
`tauri icon`(resvg)이 그리므로 바깥 글꼴·바깥 그림·`foreignObject`·CSS 애니메이션은 쓰지 않는다.

## 다시 만들기

저장소 맨 위에서:

```sh
(cd ui && pnpm install --frozen-lockfile --offline)
tmp="$(mktemp -d)"
(cd ui && pnpm exec tauri icon ../src-tauri/icons/source/bitgeul-flat.svg -o "$tmp/flat" \
       && pnpm exec tauri icon ../src-tauri/icons/source/bitgeul.svg -o "$tmp/mac")
for f in 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png; do cp "$tmp/flat/$f" src-tauri/icons/; done
cp "$tmp/mac/icon.icns" src-tauri/icons/
rm -r "$tmp"
scripts/check-icons.sh
```

`tauri icon`(tauri-cli 2.13.1)은 한 번에 다음을 만든다. 우리는 위의 여섯만 쓴다.

- 쓰는 것: `32x32.png`, `64x64.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `icon.icns`(16·32·64·128·256·512·1024 포함)
- 쓰지 않는 것(저장소에 넣지 않음): `icon.ico`, `Square*Logo.png`, `StoreLogo.png`, `android/`, `ios/`

작은 크기만 따로 보고 싶으면 `pnpm exec tauri icon <svg> -o <폴더> -p 16,32,128`처럼 `-p`로 크기를 고른다(같은 resvg로 그린다).

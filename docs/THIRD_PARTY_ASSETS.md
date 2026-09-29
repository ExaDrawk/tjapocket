# Third-party asset and license audit

This file separates OpenTaiko source-code licensing from the rights of the
individual skin assets. It is an audit record, not a redistribution grant.

## Development fixtures currently present

| Material | Location | Current treatment | Release decision |
|---|---|---|---|
| OpenTaiko source-derived logic | `OpenTaiko/source`, reference commit `56904e4` | used for compatibility analysis and Rust porting | retain MIT notice for code-derived portions |
| OpenTaiko/SimpleStyle PNG skin | `app/src/main/assets/open-taiko` | development fixture and device visual test asset | do not ship as the default release skin until each asset's permission is verified |
| OpenTaiko Lua scripts | `app/src/main/assets/open-taiko/**/Script.lua` | executed by the sandboxed compatibility tests and difficulty transition | same asset audit gate as the PNG skin |
| M PLUS Rounded 1c Medium/Regular | `app/src/main/assets/fonts` | exact copies from the OpenTaiko `Open-World Memories` skin; SIL OFL 1.1 text is included at `app/src/main/assets/fonts/MPlusRounded1c.txt` | those font files may be redistributed under the included OFL terms; this does not clear the skin's other assets |
| Noto Sans JP Medium/Regular | `app/src/main/assets/fonts/ja` | exact Japanese OpenTaiko language fallback font files; the source OFL 1.1 license is included as `app/src/main/assets/fonts/ja/LICENSE.txt` | bundled under its included OFL terms; other OpenTaiko assets retain their separate audit gates |
| Supplied TJA/audio ZIP contents | `rust/difftest/fixtures` and local Downloads | local parser/audio/device fixtures | not a redistribution source; keep out of release artifacts unless permission is documented |

The current fixture inventory is 249 PNG files, 3 OGG files, 2 WAV files and 3
Lua scripts, plus the M PLUS Rounded 1c and Noto Sans JP font files. This count was taken
from the checked-out development asset tree; it is not a statement about
ownership.

## Required before release

1. Record the source URL, author, license and redistribution permission for each
   non-original image, font, sound and script.
2. Remove or replace any asset whose permission cannot be established.
3. Rebuild the default skin from original or explicitly redistributable assets.
4. Keep `THIRD_PARTY_NOTICES` in every distributable that contains OpenTaiko-
   derived code.

## Not yet verified

The OpenTaiko repository's MIT license is recorded in
`third_party/OpenTaiko/LICENSE`. Both bundled fonts include their respective
SIL OFL 1.1 license text. Their redistribution is allowed only under those
font-license terms, which do not clear the individual SimpleStyle images,
sounds or supplied song packages. Those assets have not been certified for
redistribution, so the Android APK remains a development artifact rather than
a release-license conclusion.

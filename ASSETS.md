# 素材來源與授權

遊戲只用自製、CC0、OFL 授權或 AI 生成的素材。每個第三方素材與 AI 生成的素材都列在這裡。

| 檔案 | 作者 | 授權 | 來源 |
|---|---|---|---|
| `assets/fonts/Cubic_11.ttf` | ACh-K（俐方體 11 號 Cubic 11 v1.500，改造自 M+ BITMAP FONTS 的 M+ gothic 12r；授權檔另列 JF Dot M+H 12） | SIL OFL 1.1，全文見 `assets/fonts/OFL.txt` | https://github.com/ACh-K/Cubic-11 |
| `assets/fonts/stay-alive-pixel.ttf` | ACh-K 的 Cubic 11 子集（本專案以 `scripts/subset-font.py` 產生，字族改名為 Stay Alive Pixel） | SIL OFL 1.1（修改版本，授權不變），全文見 `assets/fonts/OFL.txt` | https://github.com/ACh-K/Cubic-11 |
| `assets/models/kenney/car-kit/sedan.glb` | Kenney（Car Kit 3.1） | CC0 1.0，見 `assets/models/kenney/car-kit/License.txt` | https://kenney.nl/assets/car-kit |
| `assets/models/kenney/car-kit/taxi.glb` | Kenney（Car Kit 3.1） | CC0 1.0，見 `assets/models/kenney/car-kit/License.txt` | https://kenney.nl/assets/car-kit |
| `assets/models/kenney/car-kit/Textures/colormap.png` | Kenney（Car Kit 3.1） | CC0 1.0，見 `assets/models/kenney/car-kit/License.txt` | https://kenney.nl/assets/car-kit |
| `assets/models/kenney/city-kit-commercial/building-a.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/building-b.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/building-d.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/building-f.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/building-g.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/building-h.glb` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |
| `assets/models/kenney/city-kit-commercial/Textures/colormap.png` | Kenney（City Kit (Commercial)） | CC0 1.0，見 `assets/models/kenney/city-kit-commercial/License.txt` | https://kenney.nl/assets/city-kit-commercial |

## AI 生成

使用者在 2026-12-12 決定允許 AI 生成素材（issue #64 選項 A）。條件：只用於貼圖；每張產生後由 Claude Code 或擁有者檢查原圖與 2×2 拼接預覽，下表記檢查者與檢查方式；不得像真實店家招牌、商標、車牌、真人或新聞照片；圖裡不能有文字。每張由 `scripts/gen-texture.py` 呼叫 Antigravity CLI 產生原圖（1024×1024），用 Lanczos 縮到 512×512 後存成最佳化的 PNG。各國對純 AI 產出的著作權歸屬不同，生成時適用 Google 的生成式 AI 條款（https://policies.google.com/terms/generative-ai 、https://policies.google.com/terms/generative-ai/use-policy ），條款若改變、或日後要換掉這些圖，依下表的日期與提示詞找得到。

| 檔案 | 工具與模型 | 生成日期 | 提示詞 | 檢查（檢查者與方式） |
|---|---|---|---|---|
| `assets/textures/asphalt.png` | Antigravity CLI 1.5.27（`agy -p`）／Nano Banana | 2026-12-12 | `assets/textures/prompts/asphalt.txt` | Claude Code 看過原圖與 2×2 拼接預覽：柏油碎石與修補痕、細裂縫，沒有標線、文字、商標；四邊接得起來，看不到接縫（2026-12-12） |
| `assets/textures/arcade-tile.png` | Antigravity CLI 1.5.27（`agy -p`）／Nano Banana | 2026-12-12 | `assets/textures/prompts/arcade-tile.txt` | Claude Code 看過原圖與 2×2 拼接預覽：4×4 塊米色與淡赭色地磚、灰色磚縫對齊邊緣，沒有文字、商標；拼接沒有接縫（2026-12-12） |
| `assets/textures/wall-tile.png` | Antigravity CLI 1.5.27（`agy -p`）／Nano Banana | 2026-12-12 | `assets/textures/prompts/wall-tile.txt` | Claude Code 看過原圖與 2×2 拼接預覽：二丁掛磁磚交丁鋪貼、每列 4 塊共 16 列，沒有窗、招牌、文字、商標；拼接後磚列與交丁接得上（2026-12-12） |

貼圖由 AssetServer 在執行時從 `assets/textures/` 讀（`crates/game/src/textures.rs`），讀不到時路面、人行道與牆面維持原本的純色。

音效全部由程式在執行時合成（`crates/game/src/audio.rs`，自製），不放任何音檔，也不用第三方錄音或取樣。

機車（含騎士）、公車、攤販、紙箱堆、違停廂型車與台灣街景裝飾（鐵窗、冷氣室外機、直立招牌、頂樓加蓋、路緣標線、電線桿）都由程式用 Bevy 的基本形狀組成（`crates/game/src/props.rs`，自製），不放模型檔。輪椅章節畫面下半部的手與手握著的一小段手輪圈（`crates/game/src/camera.rs`）、關卡的路緣石與斜坡的黃色警示帶（`crates/game/src/scene.rs`）也一樣是程式組成的基本形狀（自製）。

上游 README 的「授權」一節宣告「Cubic」與「俐方體」是保留名稱（OFL.txt 本身沒有寫）。遊戲內嵌的 `stay-alive-pixel.ttf` 是 Cubic 11 的子集，屬於 OFL 的修改版本，所以改用其他名稱並同樣以 OFL 1.1 發布：`scripts/subset-font.py` 用 fontTools（版本釘在腳本開頭）從 `Cubic_11.ttf` 只留 `assets/fonts/charset.txt` 裡的字（遊戲會顯示的字與可列印 ASCII）、拿掉像素字型用不到的 OpenType 排版表，把字族、全名、PostScript 名與唯一識別改成 Stay Alive Pixel，原本的著作權聲明（name ID 0）與設計者（name ID 9）保留，說明（name ID 10）註明是 Cubic 11 的子集。`crates/game/tests/font.rs` 檢查這些名稱沒有用到保留名稱。完整的 `Cubic_11.ttf` 只當子集化的來源，不編進執行檔，發佈包與網頁版也不帶（`release.yml` 打包與 `scripts/build-web.sh` 會拿掉它）。

Kenney 模型只複製遊戲用到的 .glb、它們共用的貼圖 `Textures/colormap.png`（.glb 以相對路徑引用）與原始的 `License.txt`；兩個套件的貼圖同名不同內容，所以各放一個資料夾。

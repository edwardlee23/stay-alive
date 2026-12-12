# /// script
# requires-python = ">=3.10"
# dependencies = ["pillow==11.3.0"]
# ///
"""用 Antigravity CLI（agy，Nano Banana）產生 AI 貼圖，縮小、壓縮後放進 assets/textures/。

用法（在 repo 任何位置）：
  uv run scripts/gen-texture.py <名稱> [--size 512] [--colors 0] [--from 原圖.png]

1. 讀 assets/textures/prompts/<名稱>.txt 的提示詞，在暫存資料夾裡執行
   agy -p "<提示詞>" --mode auto --print-timeout 300s --output-format json，
   請它用圖片生成工具產生 <名稱>.png（約 100 秒，原圖 1024×1024、約 2 MB）。
   agy 執行檔預設找 PATH 上的 agy，可用環境變數 AGY 指定路徑。
2. 原圖用 Lanczos 縮到 --size 見方，--colors 大於 0 時減成那麼多色的調色盤，
   存成最佳化的 PNG 到 assets/textures/<名稱>.png。
3. 在暫存資料夾另存 2×2 拼接的預覽圖 <名稱>-tiled.png，用來檢查接縫。

給 --from 時跳過第 1 步，直接處理那張原圖（例如重新縮放已產生的圖）。
重跑同一個提示詞不保證得到同一張圖，所以 commit 的是圖本身，提示詞檔只當紀錄。
產生後由 Claude Code 或擁有者檢查原圖與 2×2 拼接預覽：像真實店家招牌、商標、車牌、
真人或新聞照片，圖裡有字，或拼接有明顯接縫，就重產。每張圖在 ASSETS.md 記一列（見 AGENTS.md 的素材規則）。
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
TEXTURES = ROOT / "assets" / "textures"
PROMPTS = TEXTURES / "prompts"


def generate(name: str, prompt: str, work: Path) -> Path:
    agy = os.environ.get("AGY") or shutil.which("agy")
    if not agy:
        sys.exit("找不到 agy：安裝 Antigravity CLI，或用環境變數 AGY 指定執行檔")
    request = (
        f"Use your image generation tool to create one image and save it as {name}.png "
        "in the current folder. Do not put any text, letters, numbers, logos or "
        f"watermarks in the image. Image description:\n{prompt}"
    )
    cmd = [agy, "-p", request, "--mode", "auto", "--print-timeout", "300s", "--output-format", "json"]
    print(f"執行 agy（暫存資料夾 {work}）……", flush=True)
    result = subprocess.run(cmd, cwd=work, capture_output=True, text=True, encoding="utf-8", errors="replace")
    (work / "agy-output.json").write_text(result.stdout + result.stderr, encoding="utf-8")
    target = work / f"{name}.png"
    if not target.exists():
        found = sorted(work.rglob("*.png"), key=lambda p: p.stat().st_size, reverse=True)
        if not found:
            sys.exit(f"agy 沒有產生圖片（結束代碼 {result.returncode}），輸出在 {work / 'agy-output.json'}")
        target = found[0]
    return target


def main() -> None:
    parser = argparse.ArgumentParser(description="產生 AI 貼圖到 assets/textures/")
    parser.add_argument("name", help="貼圖名稱，對應 assets/textures/prompts/<名稱>.txt")
    parser.add_argument("--size", type=int, default=512, help="輸出邊長（像素），預設 512")
    parser.add_argument("--colors", type=int, default=0, help="大於 0 時減成這麼多色的調色盤 PNG")
    parser.add_argument("--from", dest="source", type=Path, help="不呼叫 agy，直接處理這張原圖")
    args = parser.parse_args()

    work = Path(tempfile.mkdtemp(prefix=f"texture-{args.name}-"))
    if args.source:
        raw = args.source
    else:
        prompt_file = PROMPTS / f"{args.name}.txt"
        if not prompt_file.exists():
            sys.exit(f"找不到提示詞檔 {prompt_file}")
        raw = generate(args.name, prompt_file.read_text(encoding="utf-8"), work)
    print(f"原圖：{raw}（{raw.stat().st_size} bytes）")

    img = Image.open(raw).convert("RGB")
    img = img.resize((args.size, args.size), Image.Resampling.LANCZOS)
    if args.colors > 0:
        img = img.quantize(colors=args.colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    out = TEXTURES / f"{args.name}.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, optimize=True)

    tiled = Image.new(img.mode, (args.size * 2, args.size * 2))
    if img.mode == "P":
        tiled.putpalette(img.getpalette())
    for x in (0, args.size):
        for y in (0, args.size):
            tiled.paste(img, (x, y))
    preview = work / f"{args.name}-tiled.png"
    tiled.save(preview)
    print(f"輸出：{out}（{out.stat().st_size} bytes，{args.size}×{args.size}）")
    print(f"拼接預覽：{preview}")


if __name__ == "__main__":
    main()

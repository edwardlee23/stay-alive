// 錄 README 的遊玩 GIF（docs/media/gameplay.gif）：用 Playwright 開網頁版（main），
// 標題 → 選關 → 第 7 關「違停擋視線」→ 轉頭看違停的廂型車 → 走出去、邊走邊轉頭看來車 → 被撞 → 死亡畫面，
// 再用 ffmpeg 剪成約 13 秒、寬 600 px、10 fps 的 GIF（palettegen／paletteuse 兩段式）。
//
// 需要 Node.js、ffmpeg，以及在某個暫存資料夾裝好的 Playwright：
//   cd <暫存資料夾> && npm install playwright && npx playwright install chromium
//   node <repo>/scripts/record-gif.mjs <repo>/docs/media/gameplay.gif
// Playwright 從目前資料夾的 node_modules 載入，所以要在那個暫存資料夾執行。
// 車流與禮讓有隨機性，模擬步數又跟影格時間有關，偶爾會走到對面沒被撞：腳本會重錄，最多 RETRIES 次；
// 頁面載入逾時等錯誤也算一次失敗。GIF 超過 MAX_BYTES（5 MiB）就以失敗結束，要調低 WIDTH 或 FPS 再錄。
// 網頁版要用 GPU 跑 WebGL2；Windows 上用 ANGLE 的 D3D11。

import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const require = createRequire(join(process.cwd(), '/'));
const { chromium } = require('playwright');

const URL = process.env.STAY_ALIVE_URL ?? 'https://edwardlee23.github.io/stay-alive/';
const OUT = resolve(process.argv[2] ?? 'gameplay.gif');
// 第一批貼圖（#83）讓畫面細節變多，720 px、12 fps 會超過 5 MiB，所以降到 600 px、10 fps。
const WIDTH = 600;
const FPS = 10;
const RETRIES = 4;
const MAX_BYTES = 5 * 1024 * 1024;
// 開局後等多久才起步（毫秒）。等太久或太短都可能剛好沒有車。
const WALK_DELAY = 6000;
// 起步後多久往左轉頭看北上車道（毫秒）、轉頭按 Q 多久。轉頭後繼續往前走，斜斜走進車道。
const TURN_AFTER = Number(process.env.TURN_AFTER ?? 1800);
const TURN_MS = Number(process.env.TURN_MS ?? 150);
// 死亡畫面在 GIF 裡留幾秒。
const DEATH_HOLD = 2.8;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** 死亡畫面是黑底：左下角一塊幾乎全黑時算死亡。截圖在頁面裡畫到 2D canvas 上量亮度。 */
async function isDeathScreen(page) {
  const png = await page.screenshot({ type: 'png', clip: { x: 0, y: 620, width: 120, height: 100 } });
  const max = await page.evaluate(async (src) => {
    const img = new Image();
    img.src = src;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let m = 0;
    for (let i = 0; i < d.length; i += 4) m = Math.max(m, d[i], d[i + 1], d[i + 2]);
    return m;
  }, `data:image/png;base64,${png.toString('base64')}`);
  return max < 24;
}

async function tap(page, key, ms) {
  await page.keyboard.down(key);
  await sleep(ms);
  await page.keyboard.up(key);
}

async function record(dir) {
  const browser = await chromium.launch({
    headless: true,
    args: ['--use-angle=d3d11', '--enable-gpu', '--ignore-gpu-blocklist'],
  });
  try {
    const ctx = await browser.newContext({
      viewport: { width: 1280, height: 720 },
      recordVideo: { dir, size: { width: 1280, height: 720 } },
    });
    const page = await ctx.newPage();
    const t0 = Date.now();
    const marks = {};
    const mark = (name) => (marks[name] = (Date.now() - t0) / 1000);

    await page.goto(URL);
    // wasm 約 25 MB，網路或電腦慢時 60 秒不一定載得完。
    await page.waitForFunction(() => document.querySelector('canvas'), null, { timeout: 120000 });
    // 等 wasm 與模型載完、標題畫面的車流跑起來。
    await sleep(9000);
    await page.mouse.move(640, 360);
    await page.mouse.click(640, 360);
    mark('title');
    await sleep(2500);
    await page.keyboard.press('Enter');
    mark('select');
    await sleep(1800);
    await page.keyboard.press('Digit7');
    mark('level');
    await sleep(300);
    // 遊玩中點畫面取得 pointer lock。
    await page.mouse.click(640, 360);
    await sleep(1200);
    // 往左轉頭看違停的廂型車，再轉回來。
    await tap(page, 'KeyQ', 100);
    mark('lookVan');
    await sleep(1800);
    await tap(page, 'KeyE', 100);
    mark('lookBack');
    await sleep(WALK_DELAY - 3200);
    mark('walk');
    await page.keyboard.down('KeyW');
    await sleep(TURN_AFTER);
    // 走到廂型車車頭旁，轉頭看北上來車，邊看邊走。
    await tap(page, 'KeyQ', TURN_MS);
    mark('turn');
    let died = false;
    for (let i = 0; i < 60 && !died; i++) {
      await sleep(250);
      died = await isDeathScreen(page);
    }
    if (died) mark('death');
    await page.keyboard.up('KeyW');
    await sleep(4000);
    const video = page.video();
    await ctx.close();
    return { died, marks, videoPath: await video.path() };
  } finally {
    await browser.close();
  }
}

function toGif(videoPath, m, out) {
  // 片段：標題、選關、看廂型車、走出去到被撞、死亡畫面。第 4 段不早於第 3 段結尾，避免倒帶。
  const segs = [
    [m.title + 0.1, m.title + 1.5],
    [m.select + 0.1, m.select + 1.5],
    [m.lookVan - 0.3, m.lookBack + 0.1],
    [Math.max(m.death - 4.8, m.lookBack + 0.1), m.death - 0.2],
    [m.death - 0.2, m.death + DEATH_HOLD],
  ].map(([a, b]) => [a.toFixed(2), b.toFixed(2)]);
  const trims = segs.map(([a, b], i) => `[0:v]trim=${a}:${b},setpts=PTS-STARTPTS[s${i}]`).join(';');
  const inputs = segs.map((_, i) => `[s${i}]`).join('');
  const filter =
    `${trims};${inputs}concat=n=${segs.length}:v=1:a=0[c];` +
    `[c]fps=${FPS},scale=${WIDTH}:-1:flags=lanczos,hqdn3d=3:3:6:6,split[x][y];` +
    `[x]palettegen=max_colors=128:stats_mode=diff[p];` +
    `[y][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle`;
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-i', videoPath, '-filter_complex', filter, out], {
    stdio: 'inherit',
  });
}

let code = null;
for (let attempt = 1; attempt <= RETRIES && code === null; attempt++) {
  const dir = mkdtempSync(join(tmpdir(), 'stay-alive-rec-'));
  try {
    const { died, marks, videoPath } = await record(dir);
    console.log(`第 ${attempt} 次：${died ? '被撞' : '沒被撞'}`, JSON.stringify(marks));
    if (!died) continue;
    // 先輸出到暫存資料夾，大小合格才複製到 OUT，超標時不蓋掉原本的 GIF。
    const tmpGif = join(dir, 'gameplay.gif');
    toGif(videoPath, marks, tmpGif);
    const size = statSync(tmpGif).size;
    console.log(`GIF：${(size / 1024 / 1024).toFixed(2)} MiB`);
    if (size > MAX_BYTES) {
      console.error(`GIF 超過 ${MAX_BYTES / 1024 / 1024} MiB，沒更新 ${OUT}；調低 WIDTH 或 FPS 再錄`);
      code = 1;
    } else {
      copyFileSync(tmpGif, OUT);
      console.log(`已寫入 ${OUT}`);
      code = 0;
    }
  } catch (e) {
    console.error(`第 ${attempt} 次失敗：${e.message}`);
  } finally {
    // 逾時失敗時錄影檔可能還被瀏覽器佔著（Windows 上 EPERM），刪不掉就留著，不中斷重試。
    try {
      rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
    } catch (e) {
      console.error(`暫存資料夾刪不掉，留在 ${dir}：${e.code ?? e.message}`);
    }
  }
}
if (code === null) {
  console.error(`錄了 ${RETRIES} 次都沒錄到被撞，GIF 沒更新`);
  code = 1;
}
process.exitCode = code;

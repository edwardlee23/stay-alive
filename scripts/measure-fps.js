// 網頁版畫面效能量測：Playwright 的 page 函式，回傳各情境的平均 FPS 與 1% low FPS。
// 先 bash scripts/build-web.sh，再 python -m http.server 8765 --bind 127.0.0.1 --directory dist，
// 然後用 Playwright 執行這個函式（例如 Playwright MCP 的 browser_run_code_unsafe 指定 filename）。
// FPS 以 requestAnimationFrame 的間隔計算：Bevy 在網頁上每個 rAF 跑一幀，幀太重時間隔就拉長。
// headless 或自動化瀏覽器的數字不等於玩家的筆電，只當前後比較的相對基準。
async (page) => {
  const url = "http://127.0.0.1:8765/";
  const seconds = 10;
  await page.setViewportSize({ width: 1280, height: 720 });

  const measure = () =>
    page.evaluate(async (seconds) => {
      const stamps = [];
      const end = performance.now() + seconds * 1000;
      await new Promise((done) => {
        const tick = (t) => {
          stamps.push(t);
          if (t < end) requestAnimationFrame(tick);
          else done();
        };
        requestAnimationFrame(tick);
      });
      const gaps = stamps.slice(1).map((t, i) => t - stamps[i]);
      const avg = (1000 * gaps.length) / (stamps.at(-1) - stamps[0]);
      // 1% low：最慢的 1% 幀的平均間隔換算成 FPS。
      const worst = [...gaps].sort((a, b) => b - a).slice(0, Math.max(1, Math.floor(gaps.length / 100)));
      const low = 1000 / (worst.reduce((a, b) => a + b, 0) / worst.length);
      return { frames: gaps.length, avgFps: +avg.toFixed(1), low1Fps: +low.toFixed(1) };
    }, seconds);

  // 每個情境重新載入：標題畫面（背景車流），以及從選關畫面用數字鍵直接進第 3、4 關。
  const scenarios = { title: [], level3: ["Enter", "3"], level4: ["Enter", "4"] };
  const result = { userAgent: await page.evaluate(() => navigator.userAgent) };
  for (const [name, keys] of Object.entries(scenarios)) {
    await page.goto(url);
    await page.waitForSelector("canvas", { timeout: 300000 });
    await page.waitForTimeout(5000);
    for (const key of keys) {
      await page.keyboard.press(key);
      await page.waitForTimeout(1500);
    }
    await page.waitForTimeout(3000);
    result[name] = await measure();
  }
  return result;
}

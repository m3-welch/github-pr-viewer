// Screenshot each HTML page in DIR (from shoot.py) to a PNG beside it.
// Usage: node render.js DIR   (needs Playwright with Chromium)
const { chromium } = require('playwright');
const fs = require('fs'), path = require('path');
const dir = process.argv[2];
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ deviceScaleFactor: 2, viewport: { width: 1400, height: 900 } });
  for (const f of fs.readdirSync(dir).filter(f => f.endsWith('.html'))) {
    await p.goto('file://' + path.resolve(dir, f));
    await p.locator('.win').screenshot({ path: path.join(dir, f.replace('.html', '.png')) });
  }
  await b.close();
})();

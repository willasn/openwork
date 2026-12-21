import { chromium } from '@playwright/test';
import { readFileSync } from 'node:fs';
const [src, out, size] = process.argv.slice(2);
const svg = readFileSync(src, 'utf8');
const browser = await chromium.launch({ channel: 'chromium' });
const page = await browser.newPage({ viewport: { width: 1024, height: 1024 }, deviceScaleFactor: 1 });
await page.setContent(`<html><body style="margin:0;background:transparent"><div style="width:1024px;height:1024px">${svg.replace(/width="512" height="512"/, 'width="1024" height="1024"')}</div></body></html>`);
await page.screenshot({ path: out, omitBackground: true });
await browser.close();

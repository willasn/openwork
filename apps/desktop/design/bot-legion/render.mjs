import { chromium } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const dir = path.dirname(fileURLToPath(import.meta.url));
const base = process.env.MOCK_URL || "http://localhost:1433/design/bot-legion/mock.html";

const browser = await chromium.launch();
const page = await browser.newPage({
  viewport: { width: 1320, height: 840 },
  deviceScaleFactor: 2,
});

const scenes = [
  ["roster", "roster.png"],
  ["detail", "detail.png"],
  ["create", "create.png"],
];

for (const [scene, file] of scenes) {
  await page.goto(`${base}?scene=${scene}`, { waitUntil: "networkidle" });
  await page.waitForTimeout(700);
  await page.screenshot({ path: path.join(dir, file) });
  console.log("saved", file);
}

await browser.close();

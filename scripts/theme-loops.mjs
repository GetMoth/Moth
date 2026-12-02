// Writes app/src/themes/loops/<id>.webp: a few seconds of each theme's recording card, played by its Settings card.
// Run with the dev server up (paid themes load from a sibling ../moth-themes checkout):
//   node scripts/theme-loops.mjs --base http://127.0.0.1:1420 [night void ...]
// Needs PLAYWRIGHT_MODULE (scripts/visual/env.sh) and ffmpeg.
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const at = args.indexOf("--base");
const base = (at >= 0 ? args.splice(at, 2)[1] : "http://127.0.0.1:1420").replace(/\/+$/, "");
const themes = args.length ? args : ["night", "void", "arctic", "sweetheart", "christmas"];
const out = join(dirname(fileURLToPath(import.meta.url)), "../app/src/themes/loops");
mkdirSync(out, { recursive: true });

const m = await import(process.env.PLAYWRIGHT_MODULE);
const chromium = m.chromium ?? m.default.chromium;
const browser = await chromium.launch();

for (const theme of themes) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, reducedMotion: "no-preference" });
  const page = await ctx.newPage();
  await page.goto(`${base}/?theme=${theme}#tonight`);
  await page.waitForSelector(".tn-now", { timeout: 30000 });
  await page.waitForTimeout(6000);
  const later = page.locator(".dialog.dg-arrivals .dialog-actions button").first();
  if (await later.count()) {
    await later.click();
    await page.waitForTimeout(800);
  }
  if ((await page.evaluate(() => document.documentElement.dataset.theme ?? "night")) !== theme) throw new Error(`${theme} did not load; is ../moth-themes checked out?`);
  await page.evaluate(() => {
    const swap = (s) => s.replace(/Hollow/g, "Lanterns").replace(/HOLLOW/g, "LANTERNS").replace(/Knight(%3A|:)?/g, "of").replace(/KNIGHT(%3A|:)?/g, "OF").replace(/Silksong/g, "Vael").replace(/SILKSONG/g, "VAEL");
    const quiet = document.createElement("style");
    quiet.textContent = ".tn-now *::before, .tn-now *::after { color: transparent !important; }";
    document.head.append(quiet);
    for (const a of document.querySelectorAll(".tn-now .tn-actions")) a.style.visibility = "hidden";
    for (const el of document.querySelectorAll(".tn-now *")) {
      const bg = el.style.backgroundImage;
      if (bg && bg.includes("url(")) el.style.backgroundImage = swap(bg.replace(/url\("(?!data:)[^"]*"\),\s*/g, ""));
      if (el.tagName === "IMG") el.style.visibility = "hidden";
      const own = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.nodeValue).join("").trim();
      if (own && !/Lanterns|Hollow|Silksong|\d\d:\d\d:\d\d/.test(own) && !/^\d\d$|^:$/.test(own)) {
        el.style.setProperty("color", "transparent", "important");
        el.style.setProperty("-webkit-text-fill-color", "transparent", "important");
      }
    }
    const walk = document.createTreeWalker(document.querySelector(".tn-now"), NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) n.nodeValue = n.nodeValue.replace(/Hollow Knight:? ?Silksong|Hollow Knight|Silksong/gi, (s) => (s === s.toUpperCase() ? "LANTERNS OF VAEL" : "Lanterns of Vael"));
  });
  await page.mouse.move(1439, 899);
  await page.waitForTimeout(2000);
  const dir = join(out, `.frames-${theme}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const cdp = await ctx.newCDPSession(page);
  const frames = [];
  cdp.on("Page.screencastFrame", (f) => {
    const file = join(dir, `${String(frames.length).padStart(5, "0")}.jpg`);
    writeFileSync(file, Buffer.from(f.data, "base64"));
    frames.push({ file, t: f.metadata.timestamp });
    cdp.send("Page.screencastFrameAck", { sessionId: f.sessionId }).catch(() => {});
  });
  await cdp.send("Page.startScreencast", { format: "jpeg", quality: 92, everyNthFrame: 1 });
  await page.waitForTimeout(3200);
  await cdp.send("Page.stopScreencast");
  await ctx.close();
  let list = "";
  frames.forEach((f, i) => {
    const d = i + 1 < frames.length ? frames[i + 1].t - f.t : 0.05;
    list += `file '${f.file}'\nduration ${Math.max(d, 0.001).toFixed(4)}\n`;
  });
  list += `file '${frames.at(-1).file}'\n`;
  writeFileSync(join(dir, "list.txt"), list);
  execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", join(dir, "list.txt"), "-vf", "fps=12,crop=760:320:40:196,scale=380:160:flags=lanczos", "-loop", "0", "-c:v", "libwebp", "-quality", "62", "-compression_level", "6", "-an", join(out, `${theme}.webp`)]);
  rmSync(dir, { recursive: true, force: true });
  console.log(theme, frames.length, "frames");
}
await browser.close();

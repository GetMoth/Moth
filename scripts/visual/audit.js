async (page) => {
  // Moth visual audit. One async function expression like scripts/perf/bench.js: it runs through the Playwright MCP
  // (`browser_run_code_unsafe` with `filename`) and through scripts/visual/run.mjs. Options: `page.context().__auditOpts`.
  const ctx = page.context();
  await page.addLocatorHandler(page.locator(".dialog.dg-arrivals").first(), async (d) => { await d.locator(".dialog-actions button").first().click({ timeout: 5000 }).catch(() => {}); }, { noWaitAfter: true }).catch(() => {});
  const O = Object.assign(
    { base: "http://127.0.0.1:1421", scenes: null, sizes: null, list: false, settle: 900 },
    ctx.__auditOpts || {},
  );

  const SIZES = {
    desktop: { width: 1440, height: 900 },
    win1366: { width: 1366, height: 768 },
    win1920: { width: 1920, height: 1080 },
    deckdesk: { width: 1280, height: 800 },
    ultrawide: { width: 3440, height: 1440 },
    phone: { width: 390, height: 844 },
    phone360: { width: 360, height: 740 },
    phone320: { width: 320, height: 640 },
    zoom125: { width: 390, height: 844, zoom: 1.25 },
    zoom150: { width: 390, height: 844, zoom: 1.5 },
    zoom200: { width: 390, height: 844, zoom: 2 },
    deck: { width: 1280, height: 800, tv: true },
    tv: { width: 1920, height: 1080, tv: true },
  };
  const tab = (name) => async (p) => {
    const at = ["Overview", "Time", "Games", "Collection", "Stores", "Taste"].indexOf(name);
    await p.locator(".yr-toolbar nav button").nth(at).click();
  };
  const SCENES = {
    tonight: { url: "/#tonight", panels: true },
    library: { url: "/#library" },
    card: { url: "/?card=1030300#library" },
    "card-balatro": { url: "/?card=2379780#library" },
    share: { url: "/#year", setup: async (p) => {
      await p.locator(".yr-card button:has(.ph-play), .yr button:has(.ph-play)").first().click();
      await p.waitForSelector(".rw-layer, [role=\"dialog\"]");
      for (let i = 0; i < 24; i++) {
        if (await p.locator(".rw-save").count()) break;
        await p.keyboard.press(await p.evaluate(() => document.documentElement.dir === "rtl") ? "ArrowLeft" : "ArrowRight");
        await p.waitForTimeout(120);
      }
      await p.waitForTimeout(600);
    } },
    "log-sheet": { url: "/#tonight", setup: async (p) => {
      const b = p.locator("button:has(.ph-plus-circle)").last();
      if (!(await b.isVisible().catch(() => false))) return;
      await b.click();
      await p.waitForSelector('[role="dialog"]');
    } },
    "timer-sheet": { url: "/#tonight", setup: async (p) => {
      const b = p.locator("button:has(.ph-timer)").last();
      if (!(await b.isVisible().catch(() => false))) return;
      await b.click();
      await p.waitForSelector('[role="dialog"]');
    } },
    "year-overview": { url: "/#year", panels: true },
    ...Object.fromEntries([["month", 1], ["alltime", 2]].map(([k, at]) => [`year-overview-${k}`, { url: "/#year", setup: async (p) => {
      await p.waitForSelector(".yr-months", { timeout: 5000 }).catch(() => {});
      await p.locator(".yr-period .seg-opt").nth(at).click({ force: true, timeout: 3000 }).catch(() => {});
      await p.waitForTimeout(800);
    } }])),
    "year-time": { url: "/#year", setup: tab("Time"), panels: true },
    "year-games": { url: "/#year", setup: tab("Games"), panels: true },
    "year-collection": { url: "/#year", setup: tab("Collection"), panels: true },
    "year-platforms": { url: "/#year", setup: tab("Stores"), panels: true },
    "year-taste": { url: "/#year", setup: tab("Taste"), panels: true },
    inbox: { url: "/#tonight", setup: async (p) => {
      const bell = p.locator(".m-bell:visible").first();
      if (await bell.count()) { await bell.click(); await p.waitForSelector(".m-inbox"); return; }
      await p.locator(".m-avatar").first().click();
      await p.waitForSelector(".m-you");
    } },
    "needs-you": { url: "/#tonight", setup: async (p) => {
      const bell = p.locator(".m-bell:visible").first();
      if (await bell.count()) { await bell.click(); await p.waitForSelector(".m-inbox"); return; }
      await p.locator(".m-avatar").first().click();
      await p.locator(".m-you-row[aria-expanded]").first().click();
      await p.waitForSelector(".m-you .m-static");
    } },
    rewinds: { url: "/#year", setup: async (p) => {
      await p.locator("button:has(.ph-film-strip)").first().click();
      await p.waitForSelector('[role="dialog"]');
    } },
    "rewind-player": { url: "/#year", setup: async (p) => {
      await p.locator(".yr-card button:has(.ph-play), .yr button:has(.ph-play)").first().click();
      await p.waitForSelector(".rw-layer, [role=\"dialog\"]");
    } },
    settings: { url: "/#settings" },
    you: { url: "/#you" },
    ...Object.fromEntries(["stores", "tracking", "look", "plan", "prices", "privacy", "help"].map((g) => [`settings-${g}`, { url: "/#settings", setup: async (p) => {
      await p.locator(`.st-nav-item[data-group="${g}"], .m-you-row[data-group="${g}"]`).first().click({ timeout: 3000 }).catch(() => {});
      await p.waitForSelector(`.st-group[data-group="${g}"]`, { timeout: 3000 }).catch(() => {});
    } }])),
    ...Object.fromEntries(["ok", "syncing", "waiting", "far", "paused", "folder-missing", "empty", "offline"].map((f) => [`sync-${f}`, { url: `/?scene=sync-${f}#settings`, setup: async (p) => {
      await p.locator('.st-nav-item[data-group="profile"], .m-you-row[data-group="profile"]').first().click({ timeout: 3000 }).catch(() => {});
      await p.locator("button.st-drow").first().click({ timeout: 5000 });
      await p.waitForSelector(".ss-top", { timeout: 5000 });
    } }])),
    "controller-map": { url: "/#settings", setup: async (p) => {
      await p.locator('.st-nav-item[data-group="controller"]').click({ timeout: 3000 }).catch(() => {});
      await p.waitForSelector(".st-pad-map, .st-section", { timeout: 3000 }).catch(() => {});
    } },
    ...Object.fromEntries([["unreachable", "Type its address"], ["showing", "Show this device's address"], ["cancelled", null], ["dropped", null]].map(([f, then]) => [`pair-${f}`, { url: `/?scene=pair-${f}#settings`, setup: async (p) => {
      await p.locator('.st-nav-item[data-group="profile"], .m-you-row[data-group="profile"]').first().click({ timeout: 3000 }).catch(() => {});
      await p.getByRole("button", { name: /Pair a device/ }).first().click({ timeout: 5000 });
      await p.waitForSelector('[role="dialog"]', { timeout: 5000 });
      if (then) await p.getByRole("button", { name: then }).first().click({ timeout: 3000 }).catch(() => {}); // the TV layout shows no address button
    } }])),
    "card-sessions": { url: "/?card=1030300#library", setup: async (p) => {
      await p.getByRole("tab", { name: /^Sessions/ }).first().click({ timeout: 5000 });
      await p.waitForSelector(".cd-note", { timeout: 3000 }).catch(() => {});
    } },
    "year-peek": { url: "/#year", setup: async (p) => {
      await p.locator('.yp-col[tabindex="0"]').first().focus();
      await p.keyboard.press("ArrowLeft");
      await p.keyboard.press("ArrowLeft");
    } },
    "year-day-sheet": { url: "/#year", setup: async (p) => {
      await p.locator("text=This month").first().click({ timeout: 2000 }).catch(() => {});
      await p.waitForTimeout(600);
      await p.locator(".yp-col[data-day]:visible").nth(10).click({ timeout: 5000 });
      await p.waitForSelector('[role="dialog"]', { timeout: 5000 });
      await p.waitForTimeout(800);
    } },
    "remove-confirm": { url: "/?card=1030300#library", setup: async (p) => {
      await p.locator("button:has(.ph-dots-three)").first().click().catch(() => {});
      await p.locator(".cd-pop-row:has(.ph-eye-slash), [role=option]:has(.ph-eye-slash)").first().click().catch(() => {});
      await p.waitForSelector('[role="dialog"], [role="alertdialog"]', { timeout: 3000 }).catch(() => {});
    } },
    "firstrun-usual": { url: "/?firstrun=usual#tonight" },
  };
  const names = Object.keys(SCENES);
  if (O.list) return { scenes: names, sizes: Object.keys(SIZES) };
  const scenes = O.scenes ? names.filter((n) => O.scenes.some((w) => (w.endsWith("*") ? n.startsWith(w.slice(0, -1)) : n === w))) : names;
  const sizes = O.sizes ? Object.keys(SIZES).filter((s) => O.sizes.includes(s)) : Object.keys(SIZES);

  // In-page scan: pure DOM reads, returns findings [{check, where, detail}].
  const scan = ([phone, tv]) => {
    const out = [];
    const add = (check, el, detail) => {
      const t = el && el.tagName ? el.tagName.toLowerCase() + (el.className && typeof el.className === "string" ? "." + el.className.trim().split(/\s+/).slice(0, 2).join(".") : "") : String(el);
      const say = el && el.textContent ? ` "${el.textContent.trim().replace(/\s+/g, " ").slice(0, 24)}"` : "";
      out.push({ check, where: t + say, detail });
    };
    const vw = document.documentElement.clientWidth;
    const shown = (el) => {
      const r = el.getBoundingClientRect();
      if (r.width < 1 || r.height < 1) return false;
      for (let e = el; e && e !== document.body; e = e.parentElement) {
        const c = getComputedStyle(e);
        if (c.display === "none" || c.visibility === "hidden" || c.opacity === "0" || e.hasAttribute("hidden") || e.getAttribute("aria-hidden") === "true") return false;
      }
      return true;
    };
    const scroller = (el) => {
      for (let e = el.parentElement; e && e !== document.body; e = e.parentElement) {
        const o = getComputedStyle(e).overflowX;
        if (o === "auto" || o === "scroll" || o === "hidden" || o === "clip") return true;
      }
      return false;
    };
    const all = [...document.body.querySelectorAll("*")].filter(shown);

    if (document.documentElement.scrollWidth > vw + 1) add("overflow-page", document.documentElement, `scrollWidth ${document.documentElement.scrollWidth} > ${vw}`);
    for (const el of all) {
      const r = el.getBoundingClientRect();
      if (r.right > vw + 1 && !scroller(el) && getComputedStyle(el).position !== "fixed") add("overflow-x", el, `right ${Math.round(r.right)} > ${vw}`);
    }
    for (const el of all) {
      const c = getComputedStyle(el);
      if (el.scrollWidth > el.clientWidth + 1 && c.overflowX === "visible" && el.children.length === 0 && !(el instanceof SVGElement) && !el.matches(".yr-heat-week > span:first-child") && el.textContent.trim() && !(c.textOverflow === "ellipsis")) add("text-overflow", el, `scrollWidth ${el.scrollWidth} > ${el.clientWidth}`);
    }
    const text = document.body.innerText;
    for (const m of text.matchAll(/\b(undefined|NaN|null|\[object Object\])\b/g)) add("raw-text", document.body, m[0]);

    const hit = phone ? 40 : 32;
    for (const el of all.filter((e) => e.matches("button,a[href],[role=button],[role=tab],input,select,textarea,summary"))) {
      const r = el.getBoundingClientRect();
      if (el.classList.contains("yr-tile") || el.classList.contains("lbtv-letter") || el.matches(".yr-art,.tn-q-cover,.pn-grip")) continue;
      let [w, h] = [r.width, r.height];
      for (const pseudo of ["::before", "::after"]) {
        const ps = getComputedStyle(el, pseudo);
        if (ps.content === "none" || ps.position !== "absolute") continue;
        const out = (side) => Math.max(0, -(parseFloat(ps[side]) || 0));
        w = Math.max(w, r.width + out("left") + out("right"));
        h = Math.max(h, r.height + out("top") + out("bottom"));
      }
      if (w < hit - 0.5 || h < hit - 0.5) add("tap-target", el, `${Math.round(w)}x${Math.round(h)} < ${hit}`);
    }

    const lum = (rgb) => {
      const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
      return 0.2126 * f(rgb[0]) + 0.7152 * f(rgb[1]) + 0.0722 * f(rgb[2]);
    };
    const parse = (s) => { const m = s.match(/rgba?\(([^)]+)\)/); if (!m) return null; const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number); return { rgb: p.slice(0, 3), a: p.length > 3 ? p[3] : 1 }; };
    const backdrop = (el) => {
      for (let e = el; e; e = e.parentElement) {
        const c = getComputedStyle(e);
        if (c.backgroundImage !== "none") return null;
        const b = parse(c.backgroundColor);
        if (b && b.a > 0.5) {
          const r = el.getBoundingClientRect(), q = e.getBoundingClientRect();
          const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
          if (cx >= q.left && cx <= q.right && cy >= q.top && cy <= q.bottom) return b.rgb;
        }
      }
      return [10, 9, 16];
    };
    const seen = new Set();
    for (const el of all) {
      const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
      if (!own) continue;
      const c = getComputedStyle(el);
      const fg = parse(c.color);
      const bg = backdrop(el);
      if (!fg || !bg || fg.a < 1) continue;
      const a = lum(fg.rgb) + 0.05, b = lum(bg) + 0.05;
      const ratio = Math.max(a, b) / Math.min(a, b);
      const big = parseFloat(c.fontSize) >= 24 || (parseFloat(c.fontSize) >= 18.66 && Number(c.fontWeight) >= 700);
      const key = c.color + bg.join(",");
      if (ratio < (big ? 3 : 4.5) && !seen.has(key)) { seen.add(key); add("contrast", el, `${ratio.toFixed(2)}:1 ${c.color} on rgb(${bg.join(",")})`); }
      if (lum(fg.rgb) < lum([180, 174, 203]) - 0.0001 && lum(fg.rgb) > lum(bg) && !el.closest("[disabled],[aria-disabled=true],.m-brand-initial") && !seen.has("dim" + c.color)) {
        seen.add("dim" + c.color);
        add("secondary-text-dim", el, `${c.color} is darker than #b4aecb`);
      }
    }

    const nameOf = (el) => {
      const ids = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean).map((i) => document.getElementById(i)?.textContent || "").join(" ");
      const img = [...el.querySelectorAll("img[alt]")].map((i) => i.getAttribute("alt")).join(" ");
      return (el.getAttribute("aria-label") || ids || el.textContent || img || el.getAttribute("title") || (el.labels && [...el.labels].map((l) => l.textContent).join(" ")) || el.getAttribute("placeholder") || "").trim();
    };
    for (const el of document.querySelectorAll("button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=tab], [role=radio], [role=checkbox], [role=switch]")) {
      if (!shown(el) && !el.matches("input[type=radio], input[type=checkbox]")) continue;
      if (!nameOf(el)) add("no-name", el, "interactive element with no accessible name");
    }

    const ok = /unbounded|instrument sans|geist mono|phosphor|inherit|system-ui|sans-serif|monospace|serif|ui-/i;
    const fams = new Set();
    for (const el of all) fams.add(getComputedStyle(el).fontFamily.split(",")[0].replace(/["']/g, "").trim());
    for (const f of fams) if (f && !ok.test(f)) add("font-family", document.body, f);
    for (const f of document.fonts) if (f.status === "error") add("font-load", document.body, f.family);

    for (const seg of document.querySelectorAll(".seg")) {
      if (!shown(seg)) continue;
      const sb = seg.getBoundingClientRect();
      for (const o of seg.querySelectorAll(".seg-opt")) {
        const ob = o.getBoundingClientRect();
        if (ob.left < sb.left - 1 || ob.right > sb.right + 1 || ob.top < sb.top - 1 || ob.bottom > sb.bottom + 1) add("seg-overflow", o, `${Math.round(ob.left - sb.left)},${Math.round(sb.right - ob.right)}`);
      }
    }

    const pg = document.querySelector(".pg");
    if (pg) {
      const g = getComputedStyle(pg).rowGap;
      if (g !== (document.querySelector(".m-shell[data-phone]") ? "8px" : "16px")) add("panel-gap", pg, g);
      const ps = [...pg.querySelectorAll(":scope > [data-panel]")].filter(shown).map((e) => [e, e.getBoundingClientRect()]);
      for (let i = 0; i < ps.length; i++) for (let j = i + 1; j < ps.length; j++) {
        const [, a] = ps[i], [, b] = ps[j];
        if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) add("panel-overlap", ps[i][0], ps[j][0].dataset.panel);
      }
    }
    return out;
  };

  const rows = [];
  for (const size of sizes) {
    const S = SIZES[size];
    await page.setViewportSize({ width: S.width, height: S.height });
    for (const name of scenes) {
      const sc = SCENES[name];
      const problems = [];
      const errors = [];
      const external = [];
      const onConsole = (m) => { if (m.type() === "error" && !/favicon/.test(m.text() + (m.location().url || ""))) errors.push(m.text().slice(0, 160)); };
      const onPage = (e) => errors.push("pageerror: " + String(e.message).slice(0, 160));
      const onReq = (r) => { const u = new URL(r.url()); if (!/^(127\.0\.0\.1|localhost)$/.test(u.hostname) && !/(^|\.)steamstatic\.com$/.test(u.hostname) && u.hostname !== "lutris.net" && u.protocol.startsWith("http")) external.push(u.origin); };
      page.on("console", onConsole); page.on("pageerror", onPage); page.on("request", onReq);
      try {
        await page.goto("about:blank");
        const [path, hash = ""] = sc.url.split("#");
        const extra = [S.tv ? "tv=1" : "", O.query ?? ""].filter(Boolean).join("&");
        await page.goto(O.base + path + (extra ? (path.includes("?") ? "&" : "?") + extra : "") + (hash ? "#" + hash : ""));
        await page.waitForTimeout(O.settle);
        await page.waitForSelector(".m-shell, .fr-col, .fr-text", { timeout: 45000 }).catch(() => {});
        await page.waitForSelector(".m-splash", { state: "detached", timeout: 15000 }).catch(() => {});
        if (!(await page.evaluate(() => document.body.innerText.trim().length))) problems.push({ check: "blank", where: name, detail: "page never rendered" });
        const later = page.locator('[role="dialog"] .dialog-actions button, [role="alertdialog"] .dialog-actions button');
        await later.first().waitFor({ timeout: 2500 }).catch(() => {});
        if (await later.count()) await later.first().click().catch(() => {});
        if (S.zoom) await page.evaluate((z) => document.documentElement.style.setProperty("--ui-zoom", String(z)), S.zoom);
        if (sc.setup) await sc.setup(page);
        await page.waitForTimeout(O.settle);
        if (O.shots) await page.screenshot({ path: `${O.shots}/${name}-${size}.png` });
        problems.push(...(await page.evaluate(scan, [S.width < 720, !!S.tv])));
        if (O.axe) {
          await page.addScriptTag({ content: O.axe });
          const found = await page.evaluate(async () => (await window.axe.run(document, { resultTypes: ["violations"] })).violations.map((v) => v.nodes.map((n) => ({ id: v.id, impact: v.impact, help: v.help, target: n.target.join(" ") }))).flat());
          problems.push(...found.filter((f) => !/rwa-stat-n/.test(f.target)).map((f) => ({ check: "axe:" + f.id, where: f.target, detail: f.impact + ": " + f.help })));
        }

        // focus rings: Tab through the first 30 stops, each must show an outline or a ring.
        await page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur());
        for (let i = 0; i < 30; i++) {
          await page.keyboard.press("Tab");
          const bad = await page.evaluate(() => {
            const e = document.activeElement;
            if (!e || e === document.body) return null;
            const c = getComputedStyle(e), r = e.getBoundingClientRect();
            if (r.width < 1) return null;
            const marks = (x) => { const k = getComputedStyle(x); return (k.outlineStyle !== "none" && parseFloat(k.outlineWidth) > 0) || k.boxShadow !== "none"; };
            const ring = marks(e) || (e.parentElement && marks(e.parentElement));
            return ring ? null : `${e.tagName.toLowerCase()}.${String(e.className).split(" ")[0]}`;
          });
          if (bad) { problems.push({ check: "focus-ring", where: bad, detail: "no outline or ring when focused by keyboard" }); break; }
        }

        if (sc.panels && S.width >= 720) {
          for (let i = 0; i < 3 && (await page.locator(".dialog-backdrop").count()); i++) { await page.keyboard.press("Escape"); await page.waitForTimeout(300); }
          const first = page.locator(".pg > [data-panel]:not([data-fixed=true]) .pn-title button").first();
          if (await first.count()) {
            await first.click();
            await page.waitForTimeout(600);
            const open = await page.locator(".pg > [data-panel][data-open=true]").count();
            if (open !== 1) problems.push({ check: "panel-expand", where: ".pg", detail: `expected 1 open panel, saw ${open}` });
            problems.push(...(await page.evaluate(scan, [S.width < 720, !!S.tv])).filter((f) => !problems.some((p) => p.check === f.check && p.where === f.where)).map((f) => ({ ...f, check: "open:" + f.check })));
            await first.click();
            await page.waitForTimeout(600);
          }
          const holes = await page.evaluate(() => {
            const grid = document.querySelector(".pg");
            if (!grid) return [];
            const right = grid.getBoundingClientRect().right;
            const rows = new Map();
            for (const el of grid.querySelectorAll(":scope > [data-panel]")) {
              const r = el.getBoundingClientRect();
              if (!r.width) continue;
              const key = Math.round(r.top);
              rows.set(key, Math.max(rows.get(key) ?? 0, r.right)); if (!globalThis.__d) globalThis.__d = [];
            }
            return [...rows].filter(([, end]) => Math.abs(end - right) > 1).map(([top, end]) => `${top}(${Math.round(end)}/${Math.round(right)})`);
          });
          if (holes.length) problems.push({ check: "panel-row-fill", where: ".pg", detail: `row at y=${holes.join(",")} stops short of the grid edge` });
        }
      } catch (e) {
        problems.push({ check: "run", where: name, detail: String(e.message).split("\n")[0].slice(0, 200) });
      }
      page.off("console", onConsole); page.off("pageerror", onPage); page.off("request", onReq);
      for (const e of new Set(errors)) problems.push({ check: "console-error", where: name, detail: e });
      for (const e of new Set(external)) problems.push({ check: "external-request", where: name, detail: e });
      const uniq = [];
      for (const p of problems) if (!uniq.some((u) => u.check === p.check && u.where === p.where && u.detail === p.detail)) uniq.push(p);
      rows.push({ scene: name, size, count: uniq.length, problems: uniq });
    }
  }
  return rows;
}

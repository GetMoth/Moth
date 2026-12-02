// Startup and navigation bench (Pass 2). One async function: `async (page) => rows`, run through the Playwright MCP
// (`browser_run_code_unsafe`) like bench.js. Options come from `page.context().__startupOpts`:
//   url        base URL of the DEV server or of a served `vite build` made with `define: import.meta.env.DEV=true`
//   throttles  CPU throttle rates, default [1, 4]
//   runs       cold loads per throttle, default 5
//   mode       "start" (cold load to first paint / interactive Tonight) or "nav" (tab switches and game card)
// Every row is the median of `runs`; covers are routed to a local 600x900 JPEG so runs are offline.
async function startupBench(page) {
  const ctx = page.context();
  const O = Object.assign({ url: "http://127.0.0.1:1420/", throttles: [1, 4], runs: 5, mode: "start" }, ctx.__startupOpts || {});
  const median = (a) => (a.length ? [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)] : null);
  const round = (n) => (n === null || n === undefined ? null : Math.round(n * 10) / 10);
  const rows = [];

  if (!ctx.__perfJpeg) {
    const blank = await ctx.newPage();
    const b64 = await blank.evaluate(() => {
      const c = document.createElement("canvas");
      c.width = 600;
      c.height = 900;
      const g = c.getContext("2d");
      const grad = g.createLinearGradient(0, 0, 600, 900);
      grad.addColorStop(0, "#35507a");
      grad.addColorStop(1, "#d98c5f");
      g.fillStyle = grad;
      g.fillRect(0, 0, 600, 900);
      for (let i = 0; i < 400; i++) {
        g.fillStyle = `hsl(${(i * 37) % 360} 50% 50% / .3)`;
        g.fillRect((i * 53) % 600, (i * 91) % 900, 40, 40);
      }
      return c.toDataURL("image/jpeg", 0.85).split(",")[1];
    });
    await blank.close();
    const Buf = (await page.screenshot({ clip: { x: 0, y: 0, width: 1, height: 1 } })).constructor;
    ctx.__perfJpeg = Buf.from(b64, "base64");
  }
  if (!ctx.__startupRouted) {
    ctx.__startupRouted = true;
    await ctx.route(/steamstatic\.com|steamcdn|akamaihd/, (r) => r.fulfill({ status: 200, contentType: "image/jpeg", body: ctx.__perfJpeg, headers: { "cache-control": "max-age=3600" } }));
  }

  const init = () => {
    const W = (window.__s = { marks: {}, long: [], shifts: 0, shiftMax: 0, fcp: null, lcp: null });
    new PerformanceObserver((l) => l.getEntries().forEach((e) => e.name === "first-contentful-paint" && (W.fcp = e.startTime))).observe({ type: "paint", buffered: true });
    new PerformanceObserver((l) => l.getEntries().forEach((e) => (W.lcp = e.startTime))).observe({ type: "largest-contentful-paint", buffered: true });
    new PerformanceObserver((l) => l.getEntries().forEach((e) => W.long.push([e.startTime, e.duration]))).observe({ type: "longtask", buffered: true });
    new PerformanceObserver((l) =>
      l.getEntries().forEach((e) => {
        if (!e.hadRecentInput) {
          W.shifts += e.value;
          W.shiftMax = Math.max(W.shiftMax, e.value);
        }
      }),
    ).observe({ type: "layout-shift", buffered: true });
    W.watch = (name, test) => {
      const t = () => {
        if (W.marks[name] === undefined && test()) {
          W.marks[name] = performance.now();
          return true;
        }
        return W.marks[name] !== undefined;
      };
      const mo = new MutationObserver(() => t() && mo.disconnect());
      document.addEventListener("DOMContentLoaded", () => mo.observe(document.documentElement, { childList: true, subtree: true, attributes: true }));
      mo.observe(document, { childList: true, subtree: true });
    };
    W.watch("shell", () => !!document.querySelector(".m-shell"));
    W.watch("page", () => !!document.querySelector(".tn, .m-page"));
    W.watch("tonight", () => !!document.querySelector(".tn[data-screen-label=Tonight]"));
    W.watch("nowCard", () => !!document.querySelector(".tn .tn-now, .tn [class*=now]"));
  };

  if (O.mode === "start") {
    for (const rate of O.throttles) {
      const samples = [];
      for (let i = 0; i < O.runs + 1; i++) {
        const p = await ctx.newPage();
        await p.setViewportSize({ width: 1280, height: 800 });
        const cdp = await ctx.newCDPSession(p);
        await cdp.send("Network.enable");
        await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
        await cdp.send("Emulation.setCPUThrottlingRate", { rate });
        await p.addInitScript(init);
        await p.addInitScript(() => sessionStorage.setItem("moth.splash", "1"));
        await p.goto(O.url, { waitUntil: "load" });
        await p.waitForSelector(".tn[data-screen-label=Tonight]", { timeout: 20000 }).catch(() => {});
        await p.waitForTimeout(1500);
        const r = await p.evaluate(() => {
          const W = window.__s;
          const nav = performance.getEntriesByType("navigation")[0];
          const res = performance.getEntriesByType("resource");
          const js = res.filter((e) => /\.(m?js|tsx?|jsx)(\?|$)/.test(e.name));
          const mark = (name) => performance.getEntriesByName(name, "mark")[0]?.startTime ?? null;
          const render = mark("moth:render");
          // `?latency=N` records the fixture calls (api/index.ts): the ones that finished before Tonight was in the DOM.
          const ipc = (window.__mothIpc || []).filter((c) => W.marks.tonight === undefined || c[2] <= W.marks.tonight);
          return {
            fcp: W.fcp,
            lcp: W.lcp,
            dcl: nav.domContentLoadedEventEnd,
            load: nav.loadEventEnd,
            // main.tsx marks: the API is ready (in DEV the fixture chunk has loaded) / every call before the first render answered.
            api: mark("moth:api"),
            render,
            jsEnd: Math.max(0, ...js.filter((e) => render === null || e.startTime < render).map((e) => e.responseEnd)),
            ipcN: ipc.length,
            ipc: ipc.map((c) => `${c[0]} ${Math.round(c[1])}-${Math.round(c[2])}`).join(", "),
            shell: W.marks.shell ?? null,
            tonight: W.marks.tonight ?? null,
            // Time to interactive: Tonight's content is in the DOM and the main thread has had no long task since.
            tti: W.marks.tonight === undefined ? null : Math.max(W.marks.tonight, ...W.long.map((l) => l[0] + l[1])),
            longMs: W.long.reduce((s, l) => s + l[1], 0),
            longN: W.long.length,
            shifts: W.shifts,
            jsKB: Math.round(js.reduce((s, e) => s + (e.encodedBodySize || 0), 0) / 1024),
            jsN: js.length,
          };
        });
        await p.close();
        if (i > 0) samples.push(r);
      }
      const keys = Object.keys(samples[0]).filter((k) => k !== "ipc");
      const row = { throttle: rate };
      for (const k of keys) row[k] = round(median(samples.map((s) => s[k]).filter((v) => v !== null)));
      row.ipc = samples[samples.length - 1].ipc;
      rows.push(row);
    }
  }
  if (O.mode === "nav") {
    for (const rate of O.throttles) {
      const p = await ctx.newPage();
      await p.setViewportSize({ width: 1280, height: 800 });
      const cdp = await ctx.newCDPSession(p);
      await cdp.send("Emulation.setCPUThrottlingRate", { rate });
      await p.addInitScript(() => sessionStorage.setItem("moth.splash", "1"));
      await p.goto(O.url + (O.latency ? `?latency=${O.latency}` : ""), { waitUntil: "load" });
      await p.waitForSelector(".tn[data-screen-label=Tonight]", { timeout: 20000 });
      await p.waitForTimeout(1500);
      const steps = [
        ["Library", ".lb[data-screen-label=Library]"],
        ["Year", ".yr[data-screen-label=Year]"],
        ["Tonight", ".tn[data-screen-label=Tonight]"],
        ["Library", ".lb[data-screen-label=Library]"],
        ["Year", ".yr[data-screen-label=Year]"],
        ["Settings", ".st-page header"],
        ["Tonight", ".tn[data-screen-label=Tonight]"],
      ];
      const visits = {};
      for (const [name, sel] of steps) {
        const r = await p.evaluate(
          ([name, sel]) =>
            new Promise((resolve) => {
              const btn = name === "Settings" ? document.querySelector('[aria-label="Settings"], button[title="Settings"]') : [...document.querySelectorAll('nav[aria-label="Main navigation"] button')].find((b) => b.textContent.includes(name));
              if (!btn) return resolve({ error: "no button " + name });
              const t0 = performance.now();
              let blankFrames = 0;
              let framesTotal = 0;
              const tick = () => {
                framesTotal++;
                if (!document.querySelector(sel)) blankFrames++;
                else return resolve({ toContent: performance.now() - t0, blankFrames, framesTotal });
                requestAnimationFrame(tick);
              };
              btn.click();
              requestAnimationFrame(tick);
            }),
          [name, sel],
        );
        (visits[name] = visits[name] || []).push(r.error ? r.error : `${round(r.toContent)}ms/${r.blankFrames}blank`);
        await p.waitForTimeout(600);
      }
      await p.evaluate(() => [...document.querySelectorAll('nav[aria-label="Main navigation"] button')].find((b) => b.textContent.includes("Library")).click());
      await p.waitForSelector(".lb-tile");
      await p.waitForTimeout(600);
      const card = await p.evaluate(
        () =>
          new Promise((resolve) => {
            const cover = document.querySelector(".lb-tile .m-cover, .lb-tile button");
            const t0 = performance.now();
            let blank = 0;
            const tick = () => {
              if (document.querySelector(".m-sheet .cd-head")) return resolve({ toContent: performance.now() - t0, blank });
              if (document.querySelector(".m-sheet .cd-loading")) blank++;
              requestAnimationFrame(tick);
            };
            cover.click();
            requestAnimationFrame(tick);
          }),
      );
      rows.push({ throttle: rate, latency: O.latency || 0, visits, card: `${round(card.toContent)}ms/${card.blank}loading-frames` });
      await p.close();
    }
  }
  if (O.mode === "library") {
    for (const games of O.games || [200, 1000]) {
      for (const rate of O.throttles) {
        const p = await ctx.newPage();
        await p.setViewportSize({ width: 1280, height: 800 });
        const cdp = await ctx.newCDPSession(p);
        await p.addInitScript(() => sessionStorage.setItem("moth.splash", "1"));
        let reqs = 0;
        p.on("request", (r) => /steamstatic/.test(r.url()) && reqs++);
        await p.goto(`${O.url}?games=${games}&latency=${O.latency || 0}`, { waitUntil: "load" });
        await p.waitForSelector(".tn[data-screen-label=Tonight]");
        await p.waitForTimeout(1200);
        reqs = 0;
        await cdp.send("Performance.enable");
        await cdp.send("Emulation.setCPUThrottlingRate", { rate });
        const get = async () => Object.fromEntries((await cdp.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
        const a = await get();
        const open = await p.evaluate(
          () =>
            new Promise((res) => {
              const t0 = (window.__lbT0 = performance.now());
              [...document.querySelectorAll('nav[aria-label="Main navigation"] button')].find((b) => b.textContent.includes("Library")).click();
              const tick = () => {
                if (document.querySelector(".lb-tile")) requestAnimationFrame(() => requestAnimationFrame(() => res(performance.now() - t0)));
                else requestAnimationFrame(tick);
              };
              tick();
            }),
        );
        await p.waitForTimeout(3000);
        const b = await get();
        const filled = await p.evaluate(() => document.querySelectorAll(".lb-tile").length);
        const card = await p.evaluate(
          () =>
            new Promise((res) => {
              const cover = document.querySelector(".lb-tile .m-cover");
              const t0 = performance.now();
              let loading = 0;
              const tick = () => {
                if (document.querySelector(".m-sheet .cd-head")) return requestAnimationFrame(() => res({ ms: performance.now() - t0, loading }));
                if (document.querySelector(".m-sheet .cd-loading")) loading++;
                requestAnimationFrame(tick);
              };
              cover.click();
              requestAnimationFrame(tick);
            }),
        );
        // Pass seven: every tile mounted (useProgressive), then memory, then a 4 s scroll down the grid frame by frame.
        await p.keyboard.press("Escape");
        // Mounted once the tile count has not grown for a second (filters hide some of the padded games).
        const allAt = await p.evaluate(
          () =>
            new Promise((res) => {
              let n = -1;
              let since = performance.now();
              const check = () => {
                const now = document.querySelectorAll(".lb-tile").length;
                if (now !== n) [n, since] = [now, performance.now()];
                if (performance.now() - since > 1000 || performance.now() - window.__lbT0 > 120000) res(since - window.__lbT0);
                else setTimeout(check, 100);
              };
              check();
            }),
        );
        await p.waitForTimeout(1500);
        await cdp.send("HeapProfiler.collectGarbage").catch(() => {});
        const c = await get();
        const scroll = await p.evaluate(
          () =>
            new Promise((res) => {
              window.scrollTo(0, 0);
              const frames = [];
              let last = performance.now();
              const until = last + 4000;
              const step = (t) => {
                frames.push(t - last);
                last = t;
                window.scrollBy(0, 60);
                if (t < until) requestAnimationFrame(step);
                else {
                  frames.sort((x, y) => x - y);
                  const avg = frames.reduce((s, f) => s + f, 0) / frames.length;
                  res({ fps: Math.round(10000 / avg) / 10, p95: Math.round(frames[Math.floor(frames.length * 0.95)] * 10) / 10, max: Math.round(frames[frames.length - 1]) });
                }
              };
              requestAnimationFrame(step);
            }),
        );
        rows.push({ games, throttle: rate, openMs: round(open), tiles: filled, nodes: b.Nodes, imgRequests: reqs, styleMs: round((b.RecalcStyleDuration - a.RecalcStyleDuration) * 1000), layoutMs: round((b.LayoutDuration - a.LayoutDuration) * 1000), scriptMs: round((b.ScriptDuration - a.ScriptDuration) * 1000), cardMs: round(card.ms), cardLoadingFrames: card.loading, allTiles: await p.evaluate(() => document.querySelectorAll(".lb-tile").length), allMountedMs: round(allAt), allNodes: c.Nodes, heapMB: round(c.JSHeapUsedSize / 1048576), layoutObjects: c.LayoutObjects, scrollFps: scroll.fps, scrollP95: scroll.p95, scrollMax: scroll.max });
        await p.close();
      }
    }
  }
  return rows;
}

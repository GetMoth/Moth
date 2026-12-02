async (page) => {
  // Moth frontend benchmark. A single async function expression so it runs both through the
  // Playwright MCP (`browser_run_code_unsafe` with `filename`) and through scripts/perf/run.mjs.
  // Options: set `page.context().__perfOpts = {...}` before calling (run.mjs does this).
  const ctx = page.context();
  const browser = ctx.browser();
  const O = Object.assign(
    {
      base: "http://127.0.0.1:1420",
      scenes: null, // null = every scene; or an array of scene names / prefixes ending in "*"
      throttles: [1, 4, 6],
      motion: ["full", "reduce"], // "reduce" sets <html data-motion="reduce"> after load
      seconds: 5, // measurement window per cell
      settle: 1500, // ms to settle after setup and after each throttle change
      traceAt: 4, // throttle at which the trace pass runs (0 = never)
      traceSeconds: 4,
      reduceThrottles: [4], // throttles measured in "reduce" mode
      disable: [], // switches, see SWITCHES; applied after setup
      dpr: 1,
      stats: true, // structural snapshot (canvases, nodes, filters...) at the first cell
      settleOverride: null,
      list: false, // just return the scene names
      effects: "full", // pins Settings → Effects through the DEV fixture (`?effects=`); "" leaves the app's own (Auto)
      governor: 0, // seconds: instead of measuring frames, record when Auto steps the tier down (effects is then Auto)
    },
    ctx.__perfOpts || {},
  );

  // ---- scenes --------------------------------------------------------------------------------
  const SILKSONG = "1030300";
  const tab = (name) => async (p) => {
    await p.locator(".yr-toolbar nav button", { hasText: name }).first().click();
  };
  const openRewind = async (p) => {
    await p.locator(".yr-card-actions button").first().click(); // the Year card's play button ("Play the August recap")
    await p.waitForSelector(".rw-seg", { timeout: 8000 });
    await p.locator(".rw-controls button").first().click(); // autoplay off, deterministic
  };
  const rewindAt = (i) => async (p) => {
    await openRewind(p);
    if (i > 0) await p.locator(".rw-seg").nth(i).click();
  };
  const SCENES = {
    tonight: { url: "/#tonight" },
    library: { url: "/#library" },
    card: { url: `/?card=${SILKSONG}#library` },
    "year-overview": { url: "/#year" },
    "year-sessions": { url: "/#year", setup: tab("Sessions") },
    "year-time": { url: "/#year", setup: tab("Time") },
    "year-games": { url: "/#year", setup: tab("Games") },
    "year-collection": { url: "/#year", setup: tab("Collection") },
    "year-platforms": { url: "/#year", setup: tab("Platforms") },
    "year-taste": { url: "/#year", setup: tab("Taste") },
    settings: { url: "/#settings" },
    splash: { url: "/#tonight", splash: true, settle: 200, seconds: 3 },
  };
  for (let i = 0; i < 17; i++) SCENES[`rewind-${String(i + 1).padStart(2, "0")}`] = { url: "/#year", setup: rewindAt(i), settle: 2600 };
  for (const id of ["fx-swarm", "fx-covers", "fx-mark", "fx-burst", "fx-count", "fx-flare", "fx-year", "fx-rewind", "fx-unmounted"]) {
    SCENES[`gallery-${id}`] = { url: "/gallery", setup: (p) => p.evaluate((s) => document.getElementById(s)?.scrollIntoView(), id), settle: 1500 };
  }
  const names = Object.keys(SCENES);
  if (O.list) return names;
  const wanted = O.scenes ? names.filter((n) => O.scenes.some((w) => (w.endsWith("*") ? n.startsWith(w.slice(0, -1)) : n === w))) : names;

  // ---- diagnosis switches: injected CSS, never app code --------------------------------------
  const SWITCHES = {
    filters: "*,*::before,*::after{filter:none!important}",
    backdrop: "*,*::before,*::after{backdrop-filter:none!important;-webkit-backdrop-filter:none!important}",
    blend: "*,*::before,*::after{mix-blend-mode:normal!important}",
    shadows: "*,*::before,*::after{box-shadow:none!important;text-shadow:none!important}",
    masks: "*,*::before,*::after{mask-image:none!important;-webkit-mask-image:none!important}",
    animations: "*,*::before,*::after{animation:none!important;transition:none!important}",
    gradients: "*,*::before,*::after{background-image:none!important}",
    canvases: "canvas{display:none!important}",
    willchange: "*,*::before,*::after{will-change:auto!important}",
    images: "img{display:none!important}",
    underlay: "main.m-main,header{display:none!important}", // hide the screen under the Rewind layer
    foil: ".fx-year-foil{animation:none!important}",
    holo: ".fx-year-holo{display:none!important}",
    yearshadow: ".fx-year{box-shadow:none!important}",
    marquee: ".fx-marquee{display:none!important}",
    aurora: ".rw>div[aria-hidden]:first-child{display:none!important}",
    burst: ".rw-burst{display:none!important}",
    textshine: ".rw-hours,.rw-shelf-n,.rw-shine,.rw-yoy-big{animation:none!important}",
    offscreen: ".rw-sec:not(:has(*)){display:none!important}",
    all: "*,*::before,*::after{filter:none!important;backdrop-filter:none!important;mix-blend-mode:normal!important;box-shadow:none!important;text-shadow:none!important;mask-image:none!important;animation:none!important}canvas{display:none!important}",
  };

  // ---- one-time context setup ----------------------------------------------------------------
  if (!ctx.__perfInit) {
    ctx.__perfInit = true;
    await ctx.addInitScript(() => {
      // Only the splash scene sees the splash: in any other scene it would cover the first seconds (and the first click).
      try {
        if (sessionStorage.getItem("moth.bench.splash")) sessionStorage.removeItem("moth.bench.splash");
        else sessionStorage.setItem("moth.splash", "1");
      } catch {
        // about:blank has no storage.
      }
      if (window.__perf) return;
      const P = (window.__perf = { raf: 0, timeouts: 0, intervals: 0, activeIntervals: new Set() });
      const raf = window.requestAnimationFrame.bind(window);
      window.__rawRaf = raf;
      window.requestAnimationFrame = (cb) => (P.raf++, raf(cb));
      const st = window.setTimeout.bind(window);
      window.setTimeout = (...a) => (P.timeouts++, st(...a));
      const si = window.setInterval.bind(window);
      window.setInterval = (...a) => (P.intervals++, si(...a));
    });
  }
  if (!ctx.__perfRoute) {
    ctx.__perfRoute = true;
    // Covers come from the Steam CDN in the DEV fixture; serve a deterministic offline stand-in
    // with the same pixel size (600x900 JPEG) so decode/raster cost is realistic and repeatable.
    const blank = await ctx.newPage();
    await blank.goto("about:blank");
    const b64 = await blank.evaluate(() => {
      const c = document.createElement("canvas");
      c.width = 600;
      c.height = 900;
      const g = c.getContext("2d");
      const grad = g.createLinearGradient(0, 0, 600, 900);
      grad.addColorStop(0, "#3a2a6a");
      grad.addColorStop(1, "#c07a2a");
      g.fillStyle = grad;
      g.fillRect(0, 0, 600, 900);
      let s = 12345;
      const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
      for (let i = 0; i < 700; i++) {
        g.fillStyle = `hsla(${rnd() * 360},60%,${30 + rnd() * 40}%,.5)`;
        g.fillRect(rnd() * 600, rnd() * 900, 8 + rnd() * 70, 8 + rnd() * 70);
      }
      return c.toDataURL("image/jpeg", 0.85).split(",")[1];
    });
    await blank.close();
    const Buf = (await page.screenshot({ clip: { x: 0, y: 0, width: 1, height: 1 } })).constructor; // no `Buffer` global in the MCP sandbox
    ctx.__perfJpeg = Buf.from(b64, "base64");
    await ctx.route(/steamstatic\.com|steamcdn|akamaihd/, (r) => r.fulfill({ status: 200, contentType: "image/jpeg", body: ctx.__perfJpeg, headers: { "cache-control": "max-age=3600" } }));
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  const cdp = ctx.__perfCdp && ctx.__perfCdpPage === page ? ctx.__perfCdp : await ctx.newCDPSession(page);
  ctx.__perfCdp = cdp;
  ctx.__perfCdpPage = page;
  await cdp.send("Performance.enable").catch(() => {});
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: O.dpr, mobile: false });
  let layers = null;
  if (!ctx.__perfLayerHook) {
    ctx.__perfLayerHook = true;
    cdp.on("LayerTree.layerTreeDidChange", (e) => {
      if (e.layers) ctx.__perfLayers = e.layers;
    });
  }
  await cdp.send("LayerTree.enable").catch(() => {});

  // ---- in-page probe and snapshot ------------------------------------------------------------
  const probeStart = () => {
    const P = window.__perf;
    const w = (window.__probe = { frames: [], long: [], muts: 0, raf0: P.raf, to0: P.timeouts, iv0: P.intervals, t0: performance.now(), stop: false });
    try {
      w.po = new PerformanceObserver((l) => l.getEntries().forEach((e) => w.long.push(e.duration)));
      w.po.observe({ entryTypes: ["longtask"] });
    } catch {}
    w.mo = new MutationObserver((m) => (w.muts += m.length));
    w.mo.observe(document.documentElement, { subtree: true, childList: true, attributes: true, characterData: true });
    let last = performance.now();
    const loop = (t) => {
      if (w.stop) return;
      w.frames.push(t - last);
      last = t;
      window.__rawRaf(loop);
    };
    window.__rawRaf((t) => {
      last = t;
      window.__rawRaf(loop);
    });
  };
  const probeStop = () => {
    const w = window.__probe;
    w.stop = true;
    w.po?.disconnect();
    w.mo.disconnect();
    const P = window.__perf;
    const secs = (performance.now() - w.t0) / 1000;
    const f = w.frames.slice(1).sort((a, b) => a - b);
    const n = f.length;
    const sum = f.reduce((a, b) => a + b, 0);
    const pct = (q) => f[Math.min(n - 1, Math.floor(q * n))] ?? 0;
    return {
      secs,
      frames: n,
      fps: n ? (n * 1000) / sum : 0,
      avgMs: n ? sum / n : 0,
      p95Ms: pct(0.95),
      p99Ms: pct(0.99),
      maxMs: f[n - 1] ?? 0,
      jank: f.filter((x) => x > 50).length,
      longTasks: w.long.length,
      longMs: w.long.reduce((a, b) => a + b, 0),
      rafCallsPerFrame: n ? (P.raf - w.raf0) / n : 0,
      timeoutsPerSec: (P.timeouts - w.to0) / secs,
      mutationsPerSec: w.muts / secs,
    };
  };
  const snapshot = () => {
    const vw = innerWidth;
    const vh = innerHeight;
    const inView = (r) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < vh && r.left < vw;
    const all = [...document.querySelectorAll("body *")];
    const out = { nodes: all.length + 1, canvases: [], css: {}, images: {}, anims: {} };
    for (const c of document.querySelectorAll("canvas")) {
      const r = c.getBoundingClientRect();
      out.canvases.push({ px: `${c.width}x${c.height}`, css: `${Math.round(r.width)}x${Math.round(r.height)}`, mpx: +((c.width * c.height) / 1e6).toFixed(2), inView: inView(r), cls: c.className || c.parentElement?.className || "" });
    }
    const cnt = (k, area = 0, vis = false) => {
      const e = (out.css[k] ||= { n: 0, inView: 0, areaPx: 0 });
      e.n++;
      if (vis) {
        e.inView++;
        e.areaPx += area;
      }
    };
    const urls = new Map();
    for (const el of all) {
      const cs = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      const v = inView(r);
      const a = Math.round(Math.min(r.right, vw) - Math.max(r.left, 0)) * Math.round(Math.min(r.bottom, vh) - Math.max(r.top, 0));
      if (cs.filter !== "none") cnt("filter", a, v);
      if (cs.backdropFilter && cs.backdropFilter !== "none") cnt("backdrop-filter", a, v);
      if (cs.mixBlendMode !== "normal") cnt("mix-blend-mode", a, v);
      if (cs.willChange !== "auto") cnt("will-change", a, v);
      if (cs.boxShadow !== "none") cnt("box-shadow", a, v);
      if ((cs.maskImage && cs.maskImage !== "none") || (cs.webkitMaskImage && cs.webkitMaskImage !== "none")) cnt("mask-image", a, v);
      if (cs.animationName !== "none") cnt("css-animation", a, v);
      if (/gradient/.test(cs.backgroundImage)) cnt("gradient-bg", a, v);
      const m = /url\("?([^")]+)"?\)/.exec(cs.backgroundImage);
      if (m) {
        const u = urls.get(m[1]) || { n: 0, inView: 0, maxW: 0, maxH: 0 };
        u.n++;
        if (v) u.inView++;
        u.maxW = Math.max(u.maxW, Math.round(r.width));
        u.maxH = Math.max(u.maxH, Math.round(r.height));
        urls.set(m[1], u);
      }
    }
    const imgs = [...document.images];
    const bg = [...urls.values()];
    out.images = {
      imgElements: imgs.length,
      imgNaturalMpx: +imgs.reduce((s, i) => s + (i.naturalWidth * i.naturalHeight) / 1e6, 0).toFixed(2),
      imgRenderedMpx: +imgs.reduce((s, i) => s + (i.clientWidth * i.clientHeight) / 1e6, 0).toFixed(3),
      bgUrlElements: bg.reduce((s, u) => s + u.n, 0),
      bgDistinctUrls: bg.length,
      bgMaxRenderedPx: bg.reduce((s, u) => Math.max(s, u.maxW, u.maxH), 0),
    };
    const props = {};
    let running = 0;
    for (const an of document.getAnimations()) {
      if (an.playState !== "running") continue;
      running++;
      const key = an.animationName || an.transitionProperty || an.constructor.name;
      const e = (props[key] ||= { n: 0, props: new Set() });
      e.n++;
      try {
        an.effect.getKeyframes().forEach((k) => Object.keys(k).forEach((p) => !["offset", "easing", "composite", "computedOffset"].includes(p) && e.props.add(p)));
      } catch {}
    }
    out.anims = { running, byName: Object.fromEntries(Object.entries(props).map(([k, v]) => [k, `${v.n}x ${[...v.props].join(",")}`])) };
    return out;
  };

  // ---- trace analysis ------------------------------------------------------------------------
  const BUCKET = (name) => {
    if (/^(FunctionCall|EvaluateScript|v8\.|V8\.|FireAnimationFrame|TimerFire|EventDispatch|RunMicrotasks|ParseHTML|XHR|FireIdleCallback|HitTest|ResourceFinish|v8)/.test(name)) return "script";
    if (/GC|BlinkGC|V8\.GC/.test(name)) return "gc";
    if (/^(UpdateLayoutTree|RecalculateStyles|ScheduleStyleRecalculation)/.test(name)) return "style";
    if (/^(Layout|IntersectionObserverController)/.test(name)) return "layout";
    if (/^(PrePaint|Paint|UpdateLayer|Layerize|PaintImage|Decode|ImageDecode|Decode Image)/.test(name)) return "paint";
    if (/^(Commit|CompositeLayers|RasterTask|DrawFrame|ProxyMain|Animation|UpdateLayer)/.test(name)) return "composite";
    return "other";
  };
  const analyse = (events, wallMs) => {
    const threadName = new Map();
    for (const e of events) if (e.ph === "M" && e.name === "thread_name") threadName.set(`${e.pid}:${e.tid}`, e.args.name);
    const byThread = new Map();
    for (const e of events) {
      if (e.ph !== "X" || !(e.dur >= 0)) continue;
      const k = `${e.pid}:${e.tid}`;
      if (!byThread.has(k)) byThread.set(k, []);
      byThread.get(k).push(e);
    }
    const groups = {};
    const mainBuckets = {};
    const mainNames = {};
    const rasterNames = {};
    for (const [k, evs] of byThread) {
      const tn = threadName.get(k) || k;
      let grp = null;
      if (tn === "CrRendererMain") grp = "main";
      else if (/^Compositor$|VizCompositor/.test(tn)) grp = "compositor";
      else if (/CompositorTileWorker/.test(tn)) grp = "raster";
      else if (/CrGpuMain|GpuMemory/.test(tn)) grp = "gpu";
      else if (/ThreadPool/.test(tn)) grp = "pool";
      if (!grp) continue;
      evs.sort((a, b) => a.ts - b.ts || b.dur - a.dur);
      const stack = [];
      let top = 0;
      for (const e of evs) {
        e.self = e.dur;
        while (stack.length && stack[stack.length - 1].ts + stack[stack.length - 1].dur <= e.ts) stack.pop();
        if (stack.length) stack[stack.length - 1].self -= e.dur;
        else top += e.dur;
        stack.push(e);
      }
      groups[grp] = (groups[grp] || 0) + top / 1000;
      for (const e of evs) {
        if (grp === "main") {
          const b = BUCKET(e.name);
          mainBuckets[b] = (mainBuckets[b] || 0) + e.self / 1000;
          mainNames[e.name] = (mainNames[e.name] || 0) + e.self / 1000;
        } else if (grp === "raster" || grp === "compositor" || grp === "gpu") {
          const n = `${grp}:${e.name}`;
          rasterNames[n] = (rasterNames[n] || 0) + e.self / 1000;
        }
      }
    }
    const per = (v) => +((v * 1000) / wallMs).toFixed(0); // ms per second of wall time
    const topN = (o, n) => Object.entries(o).sort((a, b) => b[1] - a[1]).slice(0, n).map(([k, v]) => `${k}=${per(v)}`);
    return {
      cpuMsPerSec: Object.fromEntries(Object.entries(groups).map(([k, v]) => [k, per(v)])),
      mainBucketsMsPerSec: Object.fromEntries(Object.entries(mainBuckets).map(([k, v]) => [k, per(v)])),
      mainTop: topN(mainNames, 8),
      otherThreadsTop: topN(rasterNames, 8),
    };
  };

  // ---- run -----------------------------------------------------------------------------------
  const metricsOf = async () => Object.fromEntries((await cdp.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  const measure = async (seconds, withTrace) => {
    const m0 = await metricsOf();
    await page.evaluate(probeStart);
    const t0 = Date.now();
    if (withTrace) await browser.startTracing(page, { categories: ["toplevel", "devtools.timeline", "disabled-by-default-devtools.timeline"] });
    await page.waitForTimeout(seconds * 1000);
    let trace = null;
    if (withTrace) {
      const buf = await browser.stopTracing();
      const json = JSON.parse(buf.toString());
      trace = analyse(Array.isArray(json) ? json : json.traceEvents, Date.now() - t0);
    }
    const p = await page.evaluate(probeStop);
    const m1 = await metricsOf();
    const d = (k) => +(((m1[k] - m0[k]) * 1000) / p.secs).toFixed(0);
    return {
      ...Object.fromEntries(Object.entries(p).map(([k, v]) => [k, typeof v === "number" ? +v.toFixed(2) : v])),
      busyMsPerSec: d("TaskDuration"),
      scriptMsPerSec: d("ScriptDuration"),
      layoutMsPerSec: d("LayoutDuration"),
      styleMsPerSec: d("RecalcStyleDuration"),
      ...(trace ? { trace } : {}),
    };
  };

  const results = [];
  for (const name of wanted) {
    const sc = SCENES[name];
    for (const motion of O.motion) {
      await cdp.send("Emulation.setCPUThrottlingRate", { rate: 1 });
      await page.goto("about:blank");
      if (sc.splash) {
        await page.goto(O.base + "/");
        await page.evaluate(() => (sessionStorage.clear(), sessionStorage.setItem("moth.bench.splash", "1")));
      }
      const effects = O.governor ? "auto" : O.effects;
      const url = effects ? sc.url.replace(/^([^?#]*)(\?[^#]*)?/, (_, path, q) => `${path}${q ? q + "&" : "?"}effects=${effects}`) : sc.url;
      if (O.governor) {
        await page.goto(O.base + "/");
        await page.evaluate(() => localStorage.removeItem("moth.effects.auto"));
      }
      const loadedAt = Date.now();
      await page.goto(O.base + url);
      await page.waitForTimeout(1200);
      if (motion === "reduce") await page.evaluate(() => document.documentElement.setAttribute("data-motion", "reduce"));
      try {
        const later = page.getByRole("button", { name: /Decide later/ }).first();
        await later.click({ timeout: 5000 }).catch(() => {}); // the fixture's arrivals question comes up after the splash
        if (sc.setup) await sc.setup(page);
      } catch (e) {
        results.push({ scene: name, motion, error: String(e).slice(0, 200) });
        continue;
      }
      const css = O.disable.map((d) => SWITCHES[d] || d).join("\n"); // unknown names are taken as raw CSS
      if (css) await page.addStyleTag({ content: css });
      const settle = O.settleOverride ?? sc.settle ?? O.settle; // settleOverride: 0 measures a chapter's entrance (burst, reveal animations)
      const secs = sc.seconds ?? O.seconds;
      let snap = null;
      const ths = motion === "reduce" ? O.reduceThrottles : O.throttles;
      if (O.governor) {
        // The Auto governor under this throttle: the tier as it changes, seconds from load, and what it stored for the next start.
        for (const th of ths) {
          await cdp.send("Emulation.setCPUThrottlingRate", { rate: th });
          const steps = [];
          let tier = null;
          while (Date.now() - loadedAt < O.governor * 1000) {
            const now = await page.evaluate(() => document.documentElement.dataset.perf ?? "full");
            if (now !== tier) steps.push(`${now}@${Math.round((Date.now() - loadedAt) / 1000)}s`);
            tier = now;
            await page.waitForTimeout(1000);
          }
          const stored = await page.evaluate(() => localStorage.getItem("moth.effects.auto"));
          results.push({ scene: name, motion, throttle: th, governor: steps.join(" -> "), stored: stored && JSON.parse(stored).tier });
        }
        await cdp.send("Emulation.setCPUThrottlingRate", { rate: 1 });
        continue;
      }
      for (const th of ths) {
        await cdp.send("Emulation.setCPUThrottlingRate", { rate: th });
        await page.waitForTimeout(settle);
        if (O.stats && !snap && motion === "full") {
          snap = await page.evaluate(snapshot);
          snap.layers = ctx.__perfLayers ? { n: ctx.__perfLayers.length, mpx: +(ctx.__perfLayers.reduce((s, l) => s + l.width * l.height, 0) / 1e6).toFixed(1) } : null;
        }
        const row = { scene: name, motion, throttle: th, ...(await measure(secs, false)) };
        if (O.traceAt === th && !sc.splash) {
          const t = await measure(O.traceSeconds, true);
          row.trace = t.trace;
          row.tracedFps = t.fps;
        }
        if (snap) {
          row.snapshot = snap;
          snap = { done: true };
          if (row.snapshot.done) delete row.snapshot;
        }
        row.disable = O.disable.join("+");
        results.push(row);
      }
      await cdp.send("Emulation.setCPUThrottlingRate", { rate: 1 });
    }
  }
  ctx.__perfResults = (ctx.__perfResults || []).concat(results);
  return results;
}

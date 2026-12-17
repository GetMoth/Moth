/**
 * The theme-effect sandbox. This page loads in an iframe with sandbox="allow-scripts" (an opaque origin, no Tauri IPC) and a
 * CSP of connect-src 'none'. The app sends it a pack's effect source and a MessagePort; it starts one blob Worker running
 * `runtime` followed by that source and hands the port on. From then on the app talks to the worker directly over the port.
 */

/** Runs inside the worker. Effect code registers slots with `moth.effect(slot, start)`; `start(env)` draws on `env.canvas`. */
function runtime() {
  const slots = new Map();
  const live = new Map();
  const waits = new Map();
  let port = null;
  let seq = 0;
  const send = (msg, transfer) => port.postMessage(msg, transfer || []);
  const ask = (id, kind, args) =>
    new Promise((resolve) => {
      seq += 1;
      waits.set(seq, resolve);
      send({ k: "ask", id, q: seq, kind, args: args || {} });
    });
  const fail = (id, err) => {
    send({ k: "error", id, message: String((err && (err.stack || err.message)) || err) });
    const me = live.get(id);
    if (me) me.frame = null;
  };
  const each = (fns, ...args) => {
    for (const f of fns) f(...args);
  };

  self.moth = {
    effect(slot, start, opts) {
      slots.set(slot, { start, still: !!(opts && opts.still) });
    },
  };

  const add = (m) => {
    const entry = slots.get(m.slot);
    const me = { frame: null, resume: null, host: [], pulse: [], change: [], dispose: [] };
    if (!entry || (m.props.still && !entry.still)) return void send({ k: "none", id: m.id });
    live.set(m.id, me);
    let ctx = null;
    const env = {
      id: m.id,
      slot: m.slot,
      props: m.props,
      dpr: m.dpr,
      canvas: m.canvas,
      host: m.host,
      pulse: m.pulse,
      tier: m.tier,
      ctx() {
        return ctx || (ctx = m.canvas.getContext("2d", { willReadFrequently: true }));
      },
      layer(w, h, dpr = 1) {
        const c = new OffscreenCanvas(Math.max(1, Math.round(w * dpr)), Math.max(1, Math.round(h * dpr)));
        const g = c.getContext("2d", { willReadFrequently: true });
        g.setTransform(dpr, 0, 0, dpr, 0, 0);
        return { c, ctx: g };
      },
      loop(frame, onResume) {
        me.frame = frame;
        me.resume = onResume || null;
        send({ k: "restart", id: m.id });
        return { restart: () => send({ k: "restart", id: m.id }) };
      },
      style(css, sub = 0) {
        send({ k: "style", id: m.id, sub, css });
      },
      sub(box, opts = {}) {
        return ask(m.id, "sub", { box, under: !!opts.under, css: opts.css || null });
      },
      dropSubs(subs) {
        send({ k: "dropsubs", id: m.id, subs: subs || null });
      },
      ask(kind, args) {
        return ask(m.id, kind, args);
      },
      watch(root) {
        send({ k: "watch", id: m.id, root: root || null });
      },
      onHost: (f) => me.host.push(f),
      onPulse: (f) => me.pulse.push(f),
      onChange: (f) => me.change.push(f),
      onDispose: (f) => me.dispose.push(f),
    };
    me.env = env;
    try {
      entry.start(env);
    } catch (err) {
      fail(m.id, err);
    }
  };

  const on = {
    add,
    tick(m) {
      for (const [id, t] of m.ts) {
        const me = live.get(id);
        if (!me || !me.frame) {
          send({ k: "done", id });
          continue;
        }
        try {
          if (me.frame(t) === false) send({ k: "done", id });
        } catch (err) {
          fail(id, err);
          send({ k: "done", id });
        }
      }
    },
    resume(m) {
      const me = live.get(m.id);
      if (me && me.resume) me.resume();
    },
    host(m) {
      const me = live.get(m.id);
      if (!me) return;
      me.env.host = m.host;
      each(me.host, m.host);
    },
    pulse(m) {
      const me = live.get(m.id);
      if (!me) return;
      me.env.pulse = m.pulse;
      each(me.pulse, m.pulse);
    },
    changed(m) {
      const me = live.get(m.id);
      if (me) each(me.change);
    },
    reply(m) {
      const done = waits.get(m.q);
      waits.delete(m.q);
      if (done) done(m.data);
    },
    drop(m) {
      const me = live.get(m.id);
      live.delete(m.id);
      if (!me) return;
      me.frame = null;
      try {
        each(me.dispose);
      } catch (err) {
        fail(m.id, err);
      }
    },
  };

  postMessage("up");
  self.onmessage = (e) => {
    if (!e.data || e.data.k !== "port" || port) return;
    port = e.data.port;
    port.onmessage = (ev) => {
      const handler = ev.data && on[ev.data.k];
      if (handler) handler(ev.data);
    };
    send({ k: "ready", slots: [...slots.keys()] });
  };
}

let started = false;
addEventListener("message", (e) => {
  if (e.source !== parent || !e.data || e.data.kind !== "boot" || started) return;
  started = true;
  const { source, port } = e.data;
  try {
    const url = URL.createObjectURL(new Blob([`(${runtime.toString()})();\n${source}\n`], { type: "text/javascript" }));
    const worker = new Worker(url);
    worker.onmessage = () => {
      URL.revokeObjectURL(url);
      worker.onmessage = null;
    };
    worker.onerror = (er) => parent.postMessage({ kind: "fx-error", message: er.message || "error" }, "*");
    worker.postMessage({ k: "port", port }, [port]);
  } catch (err) {
    parent.postMessage({ kind: "fx-error", message: String(err && err.message) }, "*");
  }
});
parent.postMessage({ kind: "fx-ready" }, "*");

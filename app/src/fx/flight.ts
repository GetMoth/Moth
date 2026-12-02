import { TAU } from "./loop";

export type Moth = { x: number; y: number; th: number; turn: number; dir: number; sp: number; tgt: number; ph: number; fl: number };

export function spawn(pad: number, W: number, H: number, reach = pad): Moth {
  const a = Math.random() * TAU;
  return {
    x: pad + W / 2 + Math.cos(a) * (W / 2 + reach * 0.5),
    y: pad + H / 2 + Math.sin(a) * (H / 2 + reach * 0.5),
    th: Math.random() * TAU,
    turn: 0,
    dir: Math.random() < 0.5 ? 1 : -1,
    sp: Math.max(reach, 20) * (0.7 + Math.random() * 1.1),
    tgt: 1 + Math.random() * reach * 0.6,
    ph: Math.random() * 9,
    fl: 16 + Math.random() * 14,
  };
}

export function steer(m: Moth, pad: number, W: number, H: number, dt: number, s: number, reach = pad) {
  const cx = pad + W / 2;
  const cy = pad + H / 2;
  const dx = Math.abs(m.x - cx) - W / 2;
  const dy = Math.abs(m.y - cy) - H / 2;
  const d = dx > 0 || dy > 0 ? Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) : Math.max(dx, dy);
  const ux = m.x - cx;
  const uy = m.y - cy;
  const ul = Math.hypot(ux, uy) || 1;
  const rx = ux / ul;
  const ry = uy / ul;
  const radial = (-(d - m.tgt) / reach) * 2.2;
  const wa = Math.atan2(rx * m.dir + ry * radial, -ry * m.dir + rx * radial);
  let diff = wa - m.th;
  diff = Math.atan2(Math.sin(diff), Math.cos(diff));
  m.turn += (Math.random() - 0.5) * 40 * dt;
  m.turn *= 1 - 2 * dt;
  m.th += (diff * 2.4 + m.turn) * dt;
  if (Math.random() < 0.12 * dt) m.dir *= -1;
  if (Math.random() < 0.3 * dt) m.tgt = 1 + Math.random() * reach * 0.6;
  const v = m.sp * (0.75 + 0.35 * Math.sin(s * 1.7 + m.ph));
  const e = Math.min(10, reach / 2) + pad - reach;
  m.x = Math.max(e, Math.min(W + 2 * pad - e, m.x + Math.cos(m.th) * v * dt));
  m.y = Math.max(e, Math.min(H + 2 * pad - e, m.y + Math.sin(m.th) * v * dt));
}

type Edge = { x: number; y: number; nx: number; ny: number };

/** A point `o` px outside a W×H rounded rectangle (corner radius r) whose top-left sits at (x0, y0) in the host, at fraction `p` of the way round it, clockwise from the top-left; with the outward normal. */
export function edgeAt(p: number, o: number, W: number, H: number, r: number, pad: number, x0 = 0, y0 = 0): Edge {
  const q = ((p % 1) + 1) % 1;
  const sw = Math.max(0, W - 2 * r);
  const sh = Math.max(0, H - 2 * r);
  const arc = (r * Math.PI) / 2;
  let d = q * (2 * sw + 2 * sh + 4 * arc);
  const out = (x: number, y: number, nx: number, ny: number): Edge => ({ x: pad + x0 + x + nx * o, y: pad + y0 + y + ny * o, nx, ny });
  const corner = (cx: number, cy: number, a0: number, t: number) => {
    const a = a0 + (r ? t / r : 0);
    const c = Math.cos(a);
    const s = Math.sin(a);
    return out(cx + c * r, cy + s * r, c, s);
  };
  if (d <= sw) return out(r + d, 0, 0, -1);
  d -= sw;
  if (d <= arc) return corner(W - r, r, -Math.PI / 2, d);
  d -= arc;
  if (d <= sh) return out(W, r + d, 1, 0);
  d -= sh;
  if (d <= arc) return corner(W - r, H - r, 0, d);
  d -= arc;
  if (d <= sw) return out(W - r - d, H, 0, 1);
  d -= sw;
  if (d <= arc) return corner(r, H - r, Math.PI / 2, d);
  d -= arc;
  if (d <= sh) return out(0, H - r - d, -1, 0);
  d -= sh;
  if (d <= arc) return corner(r, r, Math.PI, d);
  return { x: pad + x0, y: pad + y0, nx: 0, ny: -1 };
}

/** Silver far out, red as it nears the edge, white-hot as it lands. `k` runs from 0 (far) to 1 (edge). */
export function heat(k: number): [number, number, number] {
  if (k < 0.55) return [200, 200, 210];
  if (k < 0.85) {
    const f = (k - 0.55) / 0.3;
    return [200 + 14 * f, 200 - 169 * f, 210 - 152 * f];
  }
  const f = (k - 0.85) / 0.15;
  return [214 + 41 * f, 31 + 209 * f, 58 + 184 * f];
}

/** A computed corner radius in px; percentages ("50%") are of the box, so a round avatar stays round. */
export function radiusPx(value: string, w: number, h: number): number {
  const v = parseFloat(value) || 0;
  return value.trim().endsWith("%") ? (v / 100) * Math.min(w, h) : v;
}

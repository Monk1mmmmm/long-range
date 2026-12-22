// Strategic icons, order glyphs and mouse cursors: a port of the game's src/view/icons.rs, so the site
// draws exactly what the game draws. Distance fields in -1..1 (y down), rendered into canvases.

const hypot = (x, y) => Math.sqrt(x * x + y * y);
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

function seg(px, py, ax, ay, bx, by) {
  const abx = bx - ax, aby = by - ay;
  const t = clamp(((px - ax) * abx + (py - ay) * aby) / Math.max(abx * abx + aby * aby, 1e-6), 0, 1);
  return hypot(px - ax - abx * t, py - ay - aby * t);
}

function poly(px, py, pts) {
  let d = Infinity, inside = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const a = pts[j], b = pts[i];
    d = Math.min(d, seg(px, py, a[0], a[1], b[0], b[1]));
    if ((b[1] > py) !== (a[1] > py) && px < (a[0] - b[0]) * (py - b[1]) / (a[1] - b[1]) + b[0]) inside = !inside;
  }
  return inside ? -d : d;
}

function shapeSd(shape, x, y) {
  switch (shape) {
    case "land": return Math.abs(x) + Math.abs(y) - 0.74;
    case "bot": return poly(x, y, [[-0.6, -0.55], [0.6, -0.55], [0.6, 0.1], [0, 0.7], [-0.6, 0.1]]);
    case "air": return poly(x, y, [[0, -0.72], [0.78, 0.55], [-0.78, 0.55]]);
    case "factory": return Math.max(Math.abs(x) - 0.94, Math.abs(y) - 0.58);
    case "commander": return hypot(x, y) - 0.72;
    case "civilian": return Math.abs(Math.max(Math.abs(x), Math.abs(y)) - 0.56) - 0.07;
    case "ship": return poly(x, y, [[-0.82, -0.3], [0.82, -0.3], [0.5, 0.45], [-0.5, 0.45]]);
    default: return Math.max(Math.abs(x), Math.abs(y)) - 0.6;
  }
}

function glyphSd(g, x, y) {
  switch (g) {
    case "plus": return Math.min(seg(x, y, -0.3, 0, 0.3, 0), seg(x, y, 0, -0.3, 0, 0.3)) - 0.075;
    case "dot": return hypot(x, y) - 0.17;
    case "ring": return Math.abs(hypot(x, y) - 0.24) - 0.06;
    case "scope": {
      const r = hypot(x, y);
      return Math.min(Math.abs(r - 0.2) - 0.05, Math.min(seg(x, y, -0.36, 0, 0.36, 0), seg(x, y, 0, -0.36, 0, 0.36)) - 0.04);
    }
    case "arc": {
      const d = Math.abs(hypot(x, y - 0.12) - 0.32) - 0.065;
      return y > 0.14 ? Math.max(d, y - 0.14) : d;
    }
    case "chevron": return Math.min(seg(x, y, -0.28, 0.16, 0, -0.2), seg(x, y, 0, -0.2, 0.28, 0.16)) - 0.07;
    case "line": return seg(x, y, -0.3, 0, 0.3, 0) - 0.075;
    case "wave": {
      const r = hypot(x, y - 0.25);
      const a = Math.abs(r - 0.22) - 0.05, b = Math.abs(r - 0.44) - 0.05;
      const d = Math.max(Math.max(Math.min(a, b), y - 0.12), Math.abs(x) - (0.3 - y) * 1.1);
      return Math.min(d, r - 0.08);
    }
    case "bar": return seg(x, y, -0.3, 0.36, 0.3, 0.36) - 0.06;
    case "mine": return Math.min(hypot(x, y) - 0.15, Math.min(seg(x, y, -0.2, -0.2, 0.2, 0.2), seg(x, y, -0.2, 0.2, 0.2, -0.2)) - 0.05);
    case "eng": {
      const cx = 0.13, cy = -0.13;
      const handle = seg(x, y, -0.24, 0.24, cx, cy) - 0.065;
      const head = hypot(x - cx, y - cy) - 0.17;
      const u = ((x - cx) - (y - cy)) * 0.7071, v = ((x - cx) + (y - cy)) * 0.7071;
      const jaw = Math.max(Math.abs(v) - 0.065, -u);
      return Math.max(Math.min(handle, head), -jaw);
    }
    case "mass": return Math.min(Math.abs(poly(x, y, [[-0.33, -0.34], [0.33, -0.34], [0, 0.12]])) - 0.055, hypot(x, y - 0.3) - 0.08);
    case "store": return Math.min(seg(x, y, -0.4, 0.2, -0.4, 0.46), seg(x, y, -0.4, 0.46, 0.4, 0.46), seg(x, y, 0.4, 0.46, 0.4, 0.2)) - 0.05;
    case "bolt": return Math.min(seg(x, y, 0.1, -0.32, -0.12, 0.02), seg(x, y, -0.12, 0.02, 0.12, 0), seg(x, y, 0.12, 0, -0.1, 0.32)) - 0.06;
    case "frame": return Math.abs(Math.max(Math.abs(x), Math.abs(y)) - 0.4) - 0.045;
    case "cargo": return Math.abs(Math.max(Math.abs(x) - 0.3, Math.abs(y) - 0.2)) - 0.055;
    case "land": return Math.abs((Math.abs(x) + Math.abs(y)) * 0.7071 - 0.26) - 0.05;
    case "tri": return Math.abs(poly(x, y, [[0, -0.36], [0.4, 0.26], [-0.4, 0.26]])) - 0.05;
    case "ship": return Math.abs(poly(x, y, [[-0.42, -0.14], [0.42, -0.14], [0.26, 0.22], [-0.26, 0.22]])) - 0.05;
    default: return Infinity;
  }
}

const cache = new Map();

/** A unit icon as a canvas of `size` px: body tinted `tint` [r,g,b] 0..1, black outline and glyphs. */
export function unitIcon(shape, glyphs, tier, size, tint = [1, 1, 1], noTier = false) {
  const key = [shape, glyphs.join("+"), tier, size, tint.join(","), noTier].join("|");
  if (cache.has(key)) return cache.get(key);
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const ctx = c.getContext("2d");
  const img = ctx.createImageData(size, size);
  const pips = noTier ? 0 : Math.min(tier, 3);
  const scale = pips > 0 ? 0.82 : 0.95, oy = pips > 0 ? -0.16 : 0;
  const aa = 2 / size / scale;
  const side = glyphs.length > 1 && glyphs.includes("eng");
  const tucked = glyphs.includes("arc");
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      const fx = (px + 0.5) / size * 2 - 1, fy = (py + 0.5) / size * 2 - 1;
      const x = fx / scale, y = (fy - oy) / scale;
      let sd = shapeSd(shape, x, y);
      if (shape === "commander") sd = Math.min(sd, Math.abs(hypot(x, y) - 0.95) - 0.05);
      let pip = Infinity;
      for (let k = 0; k < pips; k++) {
        const cx = (k - (pips - 1) * 0.5) * 0.3;
        pip = Math.min(pip, Math.max(Math.abs(fx - cx) - 0.065, Math.abs(fy - 0.72) - 0.17));
      }
      const body = Math.min(sd, pip / scale);
      const fill = clamp(0.5 - body / aa, 0, 1);
      const edge = clamp(0.5 - (body - 0.085) / aa, 0, 1);
      let glyph = Infinity;
      for (const g of glyphs) {
        let d;
        if (side) {
          const s = 0.62, cx = g === "eng" ? -0.25 : 0.25;
          d = glyphSd(g, (x - cx) / s, y / s) * s - 0.02;
        } else if (tucked && g === "chevron") {
          d = glyphSd(g, x / 0.5, (y - 0.15) / 0.5) * 0.5;
        } else d = glyphSd(g, x, y);
        glyph = Math.min(glyph, d);
      }
      if (shape === "commander") glyph = Math.min(glyph, hypot(x, y) - 0.25);
      const ink = clamp(0.5 - glyph / aa, 0, 1) * fill;
      const white = fill * (1 - ink);
      const i = (py * size + px) * 4;
      img.data[i] = white * tint[0] * 255;
      img.data[i + 1] = white * tint[1] * 255;
      img.data[i + 2] = white * tint[2] * 255;
      img.data[i + 3] = Math.max(edge, fill) * 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  cache.set(key, c);
  return c;
}

function orderSd(kind, x, y) {
  const t = 0.085;
  const tri = (x, y, a, b, c) => poly(x, y, [a, b, c]);
  const arrow = (x, y, ax, ay, bx, by, head) => {
    const dx = bx - ax, dy = by - ay, l = Math.max(hypot(dx, dy), 1e-4);
    const ux = dx / l, uy = dy / l, px = -uy, py = ux;
    const base = [bx - ux * head, by - uy * head];
    const shaft = seg(x, y, ax, ay, base[0], base[1]) - t;
    return Math.min(shaft, tri(x, y, [bx, by], [base[0] + px * head * 0.75, base[1] + py * head * 0.75], [base[0] - px * head * 0.75, base[1] - py * head * 0.75]));
  };
  const ring = (x, y, cx, cy, r) => Math.abs(hypot(x - cx, y - cy) - r) - t * 0.85;
  const tray = () => Math.min(seg(x, y, -0.6, 0.15, -0.6, 0.65), seg(x, y, -0.6, 0.65, 0.6, 0.65), seg(x, y, 0.6, 0.65, 0.6, 0.15)) - t;
  switch (kind) {
    case "move": return arrow(x, y, -0.45, 0.55, 0.5, -0.5, 0.42);
    case "attack_move": {
      const a = arrow(x, y, -0.7, 0.6, -0.05, -0.2, 0.36);
      const c = Math.min(ring(x, y, 0.35, -0.3, 0.3), seg(x, y, 0.35, -0.72, 0.35, 0.12) - t * 0.6, seg(x, y, -0.07, -0.3, 0.77, -0.3) - t * 0.6);
      return Math.min(a, c);
    }
    case "patrol": return Math.min(arrow(x, y, -0.6, -0.3, 0.65, -0.3, 0.36), arrow(x, y, 0.6, 0.3, -0.65, 0.3, 0.36));
    case "ground": return Math.min(ring(x, y, 0, 0, 0.5), seg(x, y, 0, -0.8, 0, -0.3) - t, seg(x, y, 0, 0.3, 0, 0.8) - t,
      seg(x, y, -0.8, 0, -0.3, 0) - t, seg(x, y, 0.3, 0, 0.8, 0) - t, hypot(x, y) - 0.12);
    case "reclaim": return Math.min(arrow(x, y, 0, -0.7, 0, 0.25, 0.4), tray());
    case "stop": { const a = 0.27, b = 0.65; return poly(x, y, [[-a, -b], [a, -b], [b, -a], [b, a], [a, b], [-a, b], [-b, a], [-b, -a]]); }
    case "pause": return Math.max(Math.abs(Math.abs(x) - 0.3), Math.abs(y) - 0.55) - 0.14;
    case "hold": return poly(x, y, [[-0.58, -0.62], [0, -0.78], [0.58, -0.62], [0.52, 0.15], [0, 0.8], [-0.52, 0.15]]);
    case "repeat": {
      let d = ring(x, y, 0, 0, 0.5);
      if (x > 0 && y < 0) d = Math.max(d, Math.min(x, -y) * 2);
      return Math.min(d, tri(x, y, [0, -0.82], [0.36, -0.5], [0, -0.18]));
    }
    case "upgrade": return Math.min(seg(x, y, -0.45, 0, 0, -0.5), seg(x, y, 0, -0.5, 0.45, 0), seg(x, y, -0.45, 0.55, 0, 0.05), seg(x, y, 0, 0.05, 0.45, 0.55)) - t;
    case "capture": return Math.min(seg(x, y, -0.45, -0.75, -0.45, 0.8) - t, tri(x, y, [-0.4, -0.72], [0.65, -0.3], [-0.4, 0.1]));
    case "revive": return Math.min(arrow(x, y, 0, 0.3, 0, -0.8, 0.42), tray());
    case "terraform": return Math.min(Math.min(seg(x, y, -0.85, 0.5, -0.45, 0.5), seg(x, y, -0.45, 0.5, -0.2, 0), seg(x, y, -0.2, 0, 0.35, 0), seg(x, y, 0.35, 0, 0.6, 0.5), seg(x, y, 0.6, 0.5, 0.85, 0.5)) - t,
      arrow(x, y, 0.08, -0.85, 0.08, -0.25, 0.3));
    case "load": case "unload": {
      const crate = Math.min(seg(x, y, -0.05, -0.5, 0.75, -0.5), seg(x, y, 0.75, -0.5, 0.75, 0.5), seg(x, y, 0.75, 0.5, -0.05, 0.5)) - t;
      return Math.min(crate, kind === "load" ? arrow(x, y, -0.85, 0, 0.4, 0, 0.38) : arrow(x, y, 0.4, 0, -0.85, 0, 0.38));
    }
    case "ferry": return Math.min(ring(x, y, -0.62, 0, 0.24), arrow(x, y, -0.3, -0.32, 0.82, -0.32, 0.32), arrow(x, y, 0.82, 0.32, -0.3, 0.32, 0.32));
    case "dig": {
      const c = 0.819, sn = 0.574, X = x * c + y * sn, Y = -x * sn + y * c;
      const grip = Math.abs(hypot(X, Y + 0.68) - 0.2) - t * 0.8;
      return Math.min(grip, seg(X, Y, 0, -0.48, 0, 0.02) - t, poly(X, Y, [[-0.3, 0], [0.3, 0], [0.3, 0.5], [0, 0.88], [-0.3, 0.5]]));
    }
    case "mass": return poly(x, y, [[0, -0.72], [0.62, -0.36], [0.62, 0.36], [0, 0.72], [-0.62, 0.36], [-0.62, -0.36]]);
    case "energy": return glyphSd("bolt", x * 0.42, y * 0.42) / 0.42;
    default: return Math.min(seg(x, y, -0.5, 0, 0.5, 0), seg(x, y, 0, -0.5, 0, 0.5)) - t * 1.3;
  }
}

export const TINT = {
  move: [0.5, 0.95, 0.5], attack: [1.0, 0.5, 0.32], build: [1.0, 0.8, 0.32], carry: [0.45, 0.75, 1.0], plain: [0.88, 0.9, 0.93],
};
export function orderTint(kind) {
  if (["move", "patrol", "dig"].includes(kind)) return TINT.move;
  if (["attack_move", "ground"].includes(kind)) return TINT.attack;
  if (["assist", "reclaim", "revive", "capture", "terraform", "upgrade", "repeat"].includes(kind)) return TINT.build;
  if (["load", "unload", "ferry"].includes(kind)) return TINT.carry;
  return TINT.plain;
}
export const css = (c, a = 1) => `rgba(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)},${a})`;

/** An order glyph as the game's order buttons show it: tinted glyph, dark rim. */
export function orderIcon(kind, size, tint = orderTint(kind)) {
  const key = "o|" + kind + "|" + size + "|" + tint;
  if (cache.has(key)) return cache.get(key);
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const ctx = c.getContext("2d");
  const img = ctx.createImageData(size, size);
  const pw = 2.2 / size, aa = pw * 1.2, bold = size < 64 ? 0.025 : 0, rim = Math.max(0.07, pw * 1.3);
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      const x = (px + 0.5) * pw - 1.1, y = (py + 0.5) * pw - 1.1;
      const d = orderSd(kind, x, y) - bold;
      const fill = clamp(0.5 - d / aa, 0, 1), edge = clamp(0.5 - (d - rim) / aa, 0, 1);
      const i = (py * size + px) * 4;
      img.data[i] = fill * tint[0] * 255;
      img.data[i + 1] = fill * tint[1] * 255;
      img.data[i + 2] = fill * tint[2] * 255;
      img.data[i + 3] = Math.max(edge, fill) * 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  cache.set(key, c);
  return c;
}

/** The game's mouse cursor for an order: white arrow, the glyph on a dark disc beside it. Hotspot top-left. */
export function cursor(kind, size = 32) {
  const tint = kind ? orderTint(kind) : null;
  const key = "c|" + kind + "|" + size;
  if (cache.has(key)) return cache.get(key);
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const ctx = c.getContext("2d");
  const img = ctx.createImageData(size, size);
  const k = 32 / size, aa = k;
  const arrowPts = [[1, 1], [1, 19], [5.5, 15], [8.5, 21.5], [11, 20.5], [8, 14], [14, 14]];
  const bx = 21.5, by = 21.5, br = 10;
  const cover = (d) => clamp(0.5 - d / aa, 0, 1);
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      const u = (px + 0.5) * k, v = (py + 0.5) * k;
      const a = poly(u, v, arrowPts);
      const layers = [];
      if (tint) {
        const disc = hypot(u - bx, v - by) - br;
        const g = orderSd(kind, (u - bx) / br * 1.1, (v - by) / br * 1.1) * br / 1.1;
        layers.push([[0.05, 0.06, 0.08], cover(disc) * 0.6], [[0, 0, 0], cover(g - 1)], [tint, cover(g)]);
      }
      layers.push([[0, 0, 0], cover(a - 1.1)], [[1, 1, 1], cover(a)]);
      let col = [0, 0, 0], al = 0;
      for (const [cc, la] of layers) {
        for (let j = 0; j < 3; j++) col[j] = cc[j] * la + col[j] * (1 - la);
        al = la + al * (1 - la);
      }
      const i = (py * size + px) * 4;
      for (let j = 0; j < 3; j++) img.data[i + j] = al > 0 ? col[j] / al * 255 : 0;
      img.data[i + 3] = al * 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  cache.set(key, c);
  return c;
}

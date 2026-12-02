// Animated diagrams of orders, drawn like the game's strategic view: the game's own unit icons, order
// cursors, order colours and on-screen hints, over a flat map. Each demo is a script (a generator) run
// by a small scheduler; figures loop while visible and have a Replay button and, when a gameplay clip
// exists, a Diagram / Game clip switch.
import { unitIcon, orderIcon, cursor, orderTint, TINT, css } from "./icons.js";

const DATA = JSON.parse(document.getElementById("demo-data")?.textContent || "{}");
const W = 720, H = 360;
const BLUE = [0.2, 0.45, 1.0], RED = [0.95, 0.22, 0.18], NEUTRAL = [0.62, 0.6, 0.55];
const C = {
  ground: "#1b241f", speck1: "#1f2a24", speck2: "#18201b", hill: ["#232f27", "#2a372e", "#323f35", "#3a483d"], contour: "#4a5c4f",
  water: "#142229", shore: "#2a4652", tree: "#17301f", treeEdge: "#0f2016", fog: "rgba(6,9,12,0.62)", crater: "#0e1210", craterRim: "#4b544c",
  wreck: "#5a5f63", wreckEdge: "#2a2e31", deposit: "#bed7f0", text: "#ccd6de", dim: "#84929e", line: "#3e4e5c", lineHi: "#84a4bc",
  accent: "#d6b05c", hp: "#5fd35f", build: "#4fd2e0", vision: "rgba(220,230,240,0.28)", range: "rgba(255,128,82,0.55)", radar: "rgba(130,184,220,0.55)",
};
const lerp = (a, b, t) => a + (b - a) * t;
const ease = (t) => (t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2);
const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const DEF = {
  tank: { shape: "land", glyphs: ["plus"], tier: 2 }, tank1: { shape: "land", glyphs: ["plus", "bar"], tier: 1 },
  arty: { shape: "land", glyphs: ["dot"], tier: 1 }, howitzer: { shape: "land", glyphs: ["dot"], tier: 3 },
  eng: { shape: "land", glyphs: ["eng"], tier: 1 }, scav: { shape: "land", glyphs: ["mass"], tier: 1 },
  scout: { shape: "land", glyphs: ["ring"], tier: 1 }, airscout: { shape: "air", glyphs: ["ring"], tier: 1 },
  fighter: { shape: "air", glyphs: ["arc"], tier: 1 }, stork: { shape: "air", glyphs: ["cargo"], tier: 2 },
  trooper: { shape: "bot", glyphs: ["plus"], tier: 1 }, radar: { shape: "structure", glyphs: ["wave"], tier: 1 },
  pump: { shape: "structure", glyphs: ["mass"], tier: 1 }, windmill: { shape: "structure", glyphs: ["bolt"], tier: 1 },
  factory: { shape: "factory", glyphs: ["land"], tier: 1 }, sandbag: { shape: "structure", glyphs: ["bar"], tier: 2 },
  aa: { shape: "land", glyphs: ["arc"], tier: 1 },
};

// ------------------------------------------------------------------ scene

class Scene {
  constructor(canvas, cap, demo) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.cap = cap;
    this.demo = demo;
    this.caps = (DATA.caps || {})[demo] || [];
    this.reset();
  }

  reset() {
    this.t = 0;
    this.tasks = [];
    this.units = [];
    this.fx = [];
    this.marks = [];
    this.craters = [];
    this.hills = [];
    this.waters = [];
    this.trees = [];
    this.deposits = [];
    this.wrecks = [];
    this.circles = [];
    this.lines = [];
    this.rings = [];
    this.fog = null;
    this.radarShadow = null;
    this.hint = "";
    this.key = null;
    this.hud = null;
    this.mouse = { x: W * 0.5, y: H * 0.8, kind: null, show: true, press: 0 };
    this.res = null;
    this.capIndex = -1;
    this.setCap(0);
  }

  setCap(i) {
    if (i === this.capIndex) return;
    this.capIndex = i;
    const t = this.caps[i] || "";
    this.cap.innerHTML = t.replace(/\*\*(.+?)\*\*/g, "<b>$1</b>");
  }

  // -- objects
  unit(x, y, def, team = BLUE, o = {}) {
    const d = typeof def === "string" ? DEF[def] : def;
    const u = { x, y, d, team, sel: false, alpha: 1, hp: 1, orders: [], size: d.shape === "factory" ? 34 : d.shape === "structure" ? 22 : 22, build: null, dead: false, hidden: false, ...o };
    this.units.push(u);
    return u;
  }
  wreck(x, y, r = 7) { const w = { x, y, r, left: 1, seed: Math.random() * 10 }; this.wrecks.push(w); return w; }
  tree(x, y, r = 5) { const t = { x, y, r, left: 1 }; this.trees.push(t); return t; }
  hill(x, y, rx, ry, rings = 3) { this.hills.push({ x, y, rx, ry, rings, flat: 0 }); return this.hills[this.hills.length - 1]; }

  // -- tasks (generators)
  spawn(gen) { this.tasks.push(gen); }
  *wait(s) { const end = this.t + s; while (this.t < end) yield; }
  *until(f) { while (!f()) yield; }
  *all(...gens) { const list = gens.map((g) => ({ g, done: false })); while (list.some((x) => !x.done)) { for (const x of list) if (!x.done) x.done = x.g.next().done; if (list.some((x) => !x.done)) yield; } }
  *cursorTo(x, y, s = 0.6) {
    const m = this.mouse, x0 = m.x, y0 = m.y, t0 = this.t;
    while (this.t < t0 + s) { const k = ease((this.t - t0) / s); m.x = lerp(x0, x, k); m.y = lerp(y0, y, k); yield; }
    m.x = x; m.y = y;
  }
  click() { this.mouse.press = 0.25; }
  press(k, s = 1.4) { this.key = { k, until: this.t + s }; }
  *box(x0, y0, x1, y1, units) {
    yield* this.cursorTo(x0, y0, 0.5);
    this.mouse.press = 9;
    const t0 = this.t, s = 0.6;
    this.sel = { x0, y0, x1: x0, y1: y0 };
    while (this.t < t0 + s) { const k = ease((this.t - t0) / s); this.mouse.x = this.sel.x1 = lerp(x0, x1, k); this.mouse.y = this.sel.y1 = lerp(y0, y1, k); yield; }
    for (const u of this.units) u.sel = units.includes(u);
    this.sel = null;
    this.mouse.press = 0;
  }
  select(units) { for (const u of this.units) u.sel = units.includes(u); }
  *dragCircle(cx, cy, r, kind, s = 0.7) {
    yield* this.cursorTo(cx, cy, 0.5);
    this.mouse.press = 9;
    const c = { x: cx, y: cy, r: 0, kind, alpha: 1 };
    this.circles.push(c);
    const t0 = this.t;
    while (this.t < t0 + s) { const k = ease((this.t - t0) / s); c.r = r * k; this.mouse.x = cx + c.r * 0.72; this.mouse.y = cy + c.r * 0.7; yield; }
    c.r = r;
    this.mouse.press = 0;
    return c;
  }
  *dragLine(pts, kind, s = 0.9) {
    yield* this.cursorTo(pts[0].x, pts[0].y, 0.5);
    this.mouse.press = 9;
    const line = { pts: [pts[0]], kind, alpha: 1 };
    this.lines.push(line);
    const total = pts.slice(1).reduce((a, p, i) => a + dist(p, pts[i]), 0);
    const t0 = this.t;
    while (this.t < t0 + s) {
      const want = total * ease((this.t - t0) / s);
      line.pts = [pts[0]];
      let acc = 0;
      for (let i = 1; i < pts.length; i++) {
        const l = dist(pts[i], pts[i - 1]);
        if (acc + l >= want) { const k = (want - acc) / l; line.pts.push({ x: lerp(pts[i - 1].x, pts[i].x, k), y: lerp(pts[i - 1].y, pts[i].y, k) }); break; }
        acc += l;
        line.pts.push(pts[i]);
      }
      const e = line.pts[line.pts.length - 1];
      this.mouse.x = e.x; this.mouse.y = e.y;
      yield;
    }
    line.pts = pts.slice();
    this.mouse.press = 0;
    return line;
  }
  fade(obj, s = 0.6) { this.spawn((function* (S) { const t0 = S.t, a = obj.alpha ?? 1; while (S.t < t0 + s) { obj.alpha = a * (1 - (S.t - t0) / s); yield; } obj.alpha = 0; obj.gone = true; })(this)); }

  /** Moves a unit to (x, y) at `speed` px/s, turning to face where it goes. */
  *move(u, x, y, speed = 40) {
    const x0 = u.x, y0 = u.y, d = Math.hypot(x - x0, y - y0);
    if (d < 0.5) return;
    const s = d / speed, t0 = this.t;
    while (this.t < t0 + s) {
      if (u.dead) return;
      if (u.paused) { yield; continue; }
      const k = (this.t - t0) / s;
      u.x = lerp(x0, x, k); u.y = lerp(y0, y, k);
      yield;
    }
    u.x = x; u.y = y;
  }
  /** Follows a path, pausing while `u.paused`. Speed px/s. */
  *path(u, pts, speed = 40) { for (const p of pts) yield* this.move(u, p.x, p.y, speed); }

  /** A shot. arc: height of the lob (0 = direct fire tracer). Calls onHit at impact. */
  shoot(from, to, o = {}) {
    const p = { x0: from.x, y0: from.y, x1: to.x, y1: to.y, t0: this.t, dur: o.dur ?? (o.arc ? 1.6 : 0.25), arc: o.arc || 0, onHit: o.onHit, color: o.color || "#ffe2a0" };
    this.fx.push({ kind: "shell", ...p });
    this.fx.push({ kind: "flash", x: from.x, y: from.y, t0: this.t, dur: 0.15, r: 6 });
  }
  impact(x, y, big = 1, crater = true) {
    this.fx.push({ kind: "boom", x, y, t0: this.t, dur: 0.5, r: 12 * big });
    if (crater) this.craters.push({ x, y, r: 3.5 + 2 * big + Math.random() * 1.5 });
  }
  float(x, y, text, color = C.text) { this.fx.push({ kind: "text", x, y, text, color, t0: this.t, dur: 1.4 }); }
  damage(u, amount) {
    u.hp -= amount;
    u.hurt = this.t;
    if (u.hp <= 0 && !u.dead) { u.dead = true; this.impact(u.x, u.y, 1.4, false); this.wreck(u.x, u.y, 8); }
  }
  beam(a, b, color = C.accent) { const bm = { a, b, color, on: true }; this.fx.push({ kind: "beam", bm, t0: this.t, dur: 1e9 }); return bm; }

  // -- frame
  step(dt) {
    this.t += dt;
    this.mouse.press = Math.max(0, this.mouse.press - (this.mouse.press > 5 ? 0 : dt));
    this.tasks = this.tasks.filter((g) => !g.next().done);
    for (const f of this.fx) {
      if (f.kind === "shell" && !f.hit && this.t >= f.t0 + f.dur) { f.hit = true; f.onHit && f.onHit(); }
    }
    this.fx = this.fx.filter((f) => f.kind === "beam" ? f.bm.on : this.t < f.t0 + f.dur + (f.kind === "shell" ? 0.05 : 0));
  }

  draw() {
    const g = this.ctx, k = this.canvas.width / W;
    g.setTransform(k, 0, 0, k, 0, 0);
    this.drawGround(g);
    for (const d of this.deposits) this.drawDeposit(g, d);
    for (const w of this.wrecks) if (w.left > 0.02) this.drawWreck(g, w);
    for (const t of this.trees) if (t.left > 0.02) { g.fillStyle = C.tree; g.strokeStyle = C.treeEdge; g.beginPath(); g.arc(t.x, t.y, t.r * Math.sqrt(t.left), 0, 7); g.fill(); g.stroke(); }
    for (const r of this.rings) this.drawRing(g, r);
    if (this.fog) this.drawFog(g);
    for (const c of this.craters) { g.fillStyle = C.crater; g.beginPath(); g.arc(c.x, c.y, c.r, 0, 7); g.fill(); g.strokeStyle = C.craterRim; g.lineWidth = 1; g.stroke(); }
    for (const c of this.circles) if (!c.gone) this.drawCircle(g, c);
    for (const l of this.lines) if (!l.gone) this.drawLine(g, l);
    for (const u of this.units) if (u.sel && !u.dead && !u.hidden) this.drawOrders(g, u);
    for (const f of this.fx) if (f.kind === "beam") this.drawBeam(g, f.bm);
    for (const u of this.units) if (!u.dead && !u.hidden) this.drawUnit(g, u);
    for (const f of this.fx) this.drawFx(g, f);
    if (this.sel) { const s = this.sel; g.fillStyle = "rgba(132,164,188,0.12)"; g.strokeStyle = "rgba(220,232,240,0.9)"; g.lineWidth = 1; g.fillRect(s.x0, s.y0, s.x1 - s.x0, s.y1 - s.y0); g.strokeRect(s.x0 + 0.5, s.y0 + 0.5, s.x1 - s.x0, s.y1 - s.y0); }
    this.drawHud(g);
    if (this.mouse.show) this.drawCursor(g);
  }

  drawGround(g) {
    if (!this.bg) {
      // Flat map: base colour, specks, hills as stepped contour fills, water, all baked once per run.
      const c = document.createElement("canvas");
      c.width = W; c.height = H;
      const b = c.getContext("2d");
      b.fillStyle = C.ground; b.fillRect(0, 0, W, H);
      let s = 7;
      const rnd = () => ((s = (s * 16807) % 2147483647) / 2147483647);
      for (let i = 0; i < 900; i++) { b.fillStyle = rnd() < 0.5 ? C.speck1 : C.speck2; const r = 2 + rnd() * 7; b.fillRect(rnd() * W, rnd() * H, r, r * 0.6); }
      let seed = [...this.demo].reduce((a, c) => a * 31 + c.charCodeAt(0), 7) % 2147483646 + 1;
      const r2 = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
      for (let k = 0; k < 5; k++) {
        const cx = r2() < 0.5 ? r2() * 120 : W - r2() * 120, cy = r2() * H;
        for (let i = 0; i < 9; i++) {
          const x = cx + (r2() - 0.5) * 60, y = cy + (r2() - 0.5) * 50, r = 3 + r2() * 3;
          b.fillStyle = C.tree; b.strokeStyle = C.treeEdge; b.lineWidth = 1; b.beginPath(); b.arc(x, y, r, 0, 7); b.fill(); b.stroke();
        }
      }
      for (const w of this.waters) {
        b.fillStyle = C.water; b.strokeStyle = C.shore; b.lineWidth = 2;
        b.beginPath(); w.forEach((p, i) => (i ? b.lineTo(p.x, p.y) : b.moveTo(p.x, p.y))); b.closePath(); b.fill(); b.stroke();
      }
      this.bg = c;
    }
    g.drawImage(this.bg, 0, 0, W, H);
    for (const h of this.hills) {
      for (let i = 0; i < h.rings; i++) {
        const k = 1 - i / h.rings;
        const f = Math.max(0, 1 - h.flat * (i + 1) / h.rings);
        if (i > 0 && f <= 0.02) continue;
        g.fillStyle = C.hill[Math.min(i, 3)];
        g.strokeStyle = C.contour; g.lineWidth = 1;
        g.beginPath(); g.ellipse(h.x, h.y, h.rx * k, h.ry * k, h.rot || 0, 0, 7);
        g.globalAlpha = i === 0 ? 1 : f; g.fill(); g.stroke(); g.globalAlpha = 1;
      }
    }
  }

  drawFog(g) {
    // Everything outside the viewers' circles is under fog; radar shows blips through it.
    const f = this.fog;
    if (!this.fogCanvas) { this.fogCanvas = document.createElement("canvas"); this.fogCanvas.width = W; this.fogCanvas.height = H; }
    const b = this.fogCanvas.getContext("2d");
    b.clearRect(0, 0, W, H);
    b.globalCompositeOperation = "source-over";
    b.fillStyle = f.light ? "rgba(6,9,12,0.4)" : C.fog; b.fillRect(0, 0, W, H);
    b.globalCompositeOperation = "destination-out";
    for (const v of f.viewers) { if (v.u && (v.u.dead || v.u.hidden)) continue; b.beginPath(); b.arc(v.u ? v.u.x : v.x, v.u ? v.u.y : v.y, v.r, 0, 7); b.fill(); }
    b.globalCompositeOperation = "source-over";
    g.drawImage(this.fogCanvas, 0, 0, W, H);
  }

  drawRing(g, r) {
    if (r.gone) return;
    const x = r.u ? r.u.x : r.x, y = r.u ? r.u.y : r.y;
    g.save();
    g.globalAlpha = r.alpha ?? 1;
    if (r.shadow) {
      // Radar coverage with a terrain shadow: the sector behind a hill, seen from the radar.
      g.fillStyle = "rgba(130,184,220,0.06)";
      g.beginPath(); g.arc(x, y, r.r, 0, 7); g.fill();
      const s = r.shadow, a = Math.atan2(s.y - y, s.x - x), d = Math.hypot(s.x - x, s.y - y), half = Math.asin(Math.min(0.99, s.r / d));
      g.fillStyle = "rgba(6,9,12,0.55)";
      g.beginPath(); g.moveTo(x + Math.cos(a - half) * d, y + Math.sin(a - half) * d);
      g.arc(x, y, r.r, a - half, a + half); g.lineTo(x + Math.cos(a + half) * d, y + Math.sin(a + half) * d); g.closePath(); g.fill();
    }
    g.strokeStyle = r.color; g.lineWidth = 1; g.setLineDash(r.dash || [5, 5]);
    g.beginPath(); g.arc(x, y, r.r, 0, 7); g.stroke();
    if (r.label) { g.setLineDash([]); g.fillStyle = r.color; g.font = "700 11px Play, sans-serif"; g.fillText(r.label, x + r.r * 0.72 + 4, y - r.r * 0.72); }
    g.restore();
  }

  drawCircle(g, c) {
    const t = orderTint(c.kind);
    g.save(); g.globalAlpha = c.alpha;
    g.fillStyle = css(t, 0.08); g.strokeStyle = css(t, 0.9); g.lineWidth = 1.5;
    g.beginPath(); g.arc(c.x, c.y, c.r, 0, 7); g.fill(); g.stroke();
    g.restore();
  }
  drawLine(g, l) {
    const t = orderTint(l.kind);
    g.save(); g.globalAlpha = l.alpha; g.strokeStyle = css(t, 0.9); g.lineWidth = 2; g.lineJoin = "round"; g.lineCap = "round";
    g.beginPath(); l.pts.forEach((p, i) => (i ? g.lineTo(p.x, p.y) : g.moveTo(p.x, p.y))); g.stroke(); g.restore();
  }
  drawOrders(g, u) {
    if (!u.orders.length) return;
    let x = u.x, y = u.y;
    g.save(); g.lineWidth = 1.2;
    for (const o of u.orders) {
      g.strokeStyle = css(orderTint(o.kind), 0.7);
      g.setLineDash([4, 3]);
      g.beginPath(); g.moveTo(x, y); g.lineTo(o.x, o.y); g.stroke();
      g.setLineDash([]);
      g.drawImage(orderIcon(o.kind, 32), o.x - 8, o.y - 8, 16, 16);
      x = o.x; y = o.y;
    }
    g.restore();
  }
  drawBeam(g, bm) {
    if (bm.a.dead || (bm.b.left !== undefined && bm.b.left <= 0)) return;
    g.save(); g.strokeStyle = bm.color; g.lineWidth = 1.5; g.setLineDash([3, 4]); g.lineDashOffset = -this.t * 30;
    g.beginPath(); g.moveTo(bm.a.x, bm.a.y); g.lineTo(bm.b.x, bm.b.y); g.stroke(); g.restore();
  }
  drawDeposit(g, d) {
    g.save(); g.strokeStyle = C.deposit; g.globalAlpha = 0.75; g.lineWidth = 1.2;
    g.beginPath(); for (let i = 0; i < 6; i++) { const a = Math.PI / 6 + i * Math.PI / 3; g.lineTo(d.x + Math.cos(a) * 7, d.y + Math.sin(a) * 7); } g.closePath(); g.stroke();
    g.restore();
  }
  drawWreck(g, w) {
    const r = w.r * Math.sqrt(w.left);
    g.save(); g.translate(w.x, w.y); g.rotate(w.seed);
    g.fillStyle = C.wreck; g.strokeStyle = C.wreckEdge; g.lineWidth = 1;
    g.beginPath(); g.moveTo(-r, -r * 0.3); g.lineTo(-r * 0.2, -r * 0.8); g.lineTo(r * 0.9, -r * 0.4); g.lineTo(r * 0.6, r * 0.6); g.lineTo(-r * 0.5, r * 0.7); g.closePath(); g.fill(); g.stroke();
    g.restore();
  }
  drawUnit(g, u) {
    const size = u.size, px = Math.round(size * 2);
    g.save();
    g.globalAlpha = u.alpha * (u.ghost ? 0.5 : u.build !== null && u.build < 1 ? 0.65 : 1);
    if (u.blip) {
      g.strokeStyle = "#fff"; g.lineWidth = 1.6; g.beginPath(); g.moveTo(u.x, u.y - 8); g.lineTo(u.x + 8, u.y); g.lineTo(u.x, u.y + 8); g.lineTo(u.x - 8, u.y); g.closePath(); g.stroke();
      g.fillStyle = "#fff"; g.beginPath(); g.arc(u.x, u.y, 1.8, 0, 7); g.fill();
    } else {
      g.drawImage(unitIcon(u.d.shape, u.d.glyphs, u.d.tier, px, u.team), u.x - size / 2, u.y - size / 2, size, size);
    }
    g.restore();
    if (u.sel) { g.strokeStyle = "#fff"; g.lineWidth = 1.5; g.beginPath(); g.arc(u.x, u.y, size * 0.62, 0, 7); g.stroke(); }
    const bar = (frac, color, dy) => { const w = size; g.fillStyle = "rgba(0,0,0,0.7)"; g.fillRect(u.x - w / 2 - 1, u.y + dy - 1, w + 2, 5); g.fillStyle = color; g.fillRect(u.x - w / 2, u.y + dy, w * frac, 3); };
    if (u.hp < 1 && !u.blip) bar(Math.max(u.hp, 0), u.hp > 0.5 ? C.hp : u.hp > 0.25 ? "#e8c040" : "#e85040", -size / 2 - 7);
    if (u.build !== null && u.build < 1) bar(u.build, C.build, size / 2 + 3);
    if (u.cargo) { g.fillStyle = C.text; g.font = "700 11px Play, sans-serif"; g.fillText(u.cargo, u.x + size / 2 + 2, u.y + 4); }
  }
  drawFx(g, f) {
    const k = Math.min(1, (this.t - f.t0) / f.dur);
    if (f.kind === "shell") {
      if (k >= 1) return;
      const x = lerp(f.x0, f.x1, k), y = lerp(f.y0, f.y1, k), h = f.arc * 4 * k * (1 - k);
      if (f.arc) {
        // Lobbed shell: its ground track dashed, the shell itself drawn above it.
        g.strokeStyle = "rgba(255,226,160,0.16)"; g.setLineDash([2, 4]); g.lineWidth = 1;
        g.beginPath(); for (let i = 0; i <= 16; i++) { const q = i / 16; g.lineTo(lerp(f.x0, f.x1, q), lerp(f.y0, f.y1, q) - f.arc * 4 * q * (1 - q)); } g.stroke(); g.setLineDash([]);
        g.fillStyle = "rgba(0,0,0,0.4)"; g.beginPath(); g.arc(x, y, 1.6, 0, 7); g.fill();
      }
      g.fillStyle = f.color; g.beginPath(); g.arc(x, y - h, 2.2, 0, 7); g.fill();
      if (!f.arc) { g.strokeStyle = f.color; g.lineWidth = 1.5; g.beginPath(); g.moveTo(x, y); g.lineTo(lerp(f.x0, f.x1, Math.max(0, k - 0.35)), lerp(f.y0, f.y1, Math.max(0, k - 0.35))); g.stroke(); }
    } else if (f.kind === "flash") {
      g.fillStyle = `rgba(255,236,190,${1 - k})`; g.beginPath(); g.arc(f.x, f.y, f.r * (0.5 + k * 0.5), 0, 7); g.fill();
    } else if (f.kind === "boom") {
      g.fillStyle = `rgba(255,190,110,${0.55 * (1 - k)})`; g.beginPath(); g.arc(f.x, f.y, f.r * (0.4 + k * 0.6), 0, 7); g.fill();
      g.strokeStyle = `rgba(255,220,170,${1 - k})`; g.lineWidth = 1.5; g.beginPath(); g.arc(f.x, f.y, f.r * (0.5 + k), 0, 7); g.stroke();
    } else if (f.kind === "text") {
      g.globalAlpha = 1 - k * k; g.fillStyle = f.color; g.font = "700 13px Play, sans-serif"; g.textAlign = "center";
      g.fillText(f.text, f.x, f.y - 14 - k * 18); g.textAlign = "left"; g.globalAlpha = 1;
    }
  }
  drawHud(g) {
    // The order hint along the top, as the game shows it while an order is armed.
    if (this.hint) {
      g.font = "700 12px Play, sans-serif";
      const w = Math.min(g.measureText(this.hint).width + 24, W - 20);
      g.fillStyle = "rgba(17,22,28,0.92)"; g.fillRect(W / 2 - w / 2, 8, w, 24);
      g.strokeStyle = C.line; g.lineWidth = 1; g.strokeRect(W / 2 - w / 2 + 0.5, 8.5, w - 1, 23);
      g.fillStyle = "#e2e6e8"; g.textAlign = "center"; g.fillText(this.hint, W / 2, 24, W - 40); g.textAlign = "left";
    }
    if (this.key && this.t < this.key.until) {
      const keys = this.key.k.split(" ");
      let x = 14;
      for (const kk of keys) {
        g.font = "700 14px Play, sans-serif";
        const plain = /^[a-z(]/.test(kk);
        const w = plain ? g.measureText(kk).width + 4 : Math.max(30, g.measureText(kk).width + 18);
        if (!plain) {
          g.fillStyle = "#1e2730"; g.fillRect(x, H - 44, w, 30);
          g.strokeStyle = C.line; g.strokeRect(x + 0.5, H - 43.5, w - 1, 29);
          g.fillStyle = C.lineHi; g.fillRect(x, H - 15, w, 1);
          g.fillStyle = "#fff";
        } else g.fillStyle = C.dim;
        g.textAlign = "center"; g.fillText(kk, x + w / 2, H - 24); g.textAlign = "left";
        x += w + 6;
      }
    }
    if (this.hud) {
      // A build button, as in the build menu: the unit's icon on a square button, highlighted when picked.
      const b = this.hud;
      g.fillStyle = b.on ? "#38301e" : "#1e2730"; g.fillRect(b.x, b.y, 44, 44);
      g.strokeStyle = b.on ? C.accent : C.line; g.lineWidth = 1; g.strokeRect(b.x + 0.5, b.y + 0.5, 43, 43);
      if (b.order) g.drawImage(orderIcon(b.order, 64), b.x + 8, b.y + 8, 28, 28);
      else g.drawImage(unitIcon(b.d.shape, b.d.glyphs, b.d.tier, 56, [0.85, 0.88, 0.9]), b.x + 8, b.y + 8, 28, 28);
      if (b.label) { g.fillStyle = C.dim; g.font = "700 10px Play, sans-serif"; g.fillText(b.label, b.x + 50, b.y + 26); }
    }
    if (this.res) {
      g.font = "700 13px Play, sans-serif";
      g.fillStyle = "rgba(17,22,28,0.9)"; g.fillRect(W - 150, H - 36, 140, 26); g.strokeStyle = C.line; g.strokeRect(W - 149.5, H - 35.5, 139, 25);
      g.fillStyle = "#bed7f0"; g.fillText(`${DATA.words?.mass || "Mass"} ${Math.round(this.res.mass)}`, W - 140, H - 18);
      g.fillStyle = "#ffd741"; g.fillText(`${Math.round(this.res.energy)}`, W - 60, H - 18);
    }
  }
  drawCursor(g) {
    const m = this.mouse;
    if (m.press > 0 && m.press < 5) { g.strokeStyle = `rgba(255,255,255,${m.press * 3})`; g.lineWidth = 1.5; g.beginPath(); g.arc(m.x, m.y, 12 - m.press * 30, 0, 7); g.stroke(); }
    g.drawImage(cursor(m.kind, 64), m.x - 1, m.y - 1, 30, 30);
  }
}

// ------------------------------------------------------------------ helpers for scripts

const h = (key, ...a) => {
  let t = (DATA.hints || {})[key] || "";
  for (const x of a) t = t.replace(/\{[^}]*\}/, x);
  return t;
};
const name = (id) => (DATA.names || {})[id] || id;
const rnd = (a, b) => a + Math.random() * (b - a);
function inCircle(c) { const a = Math.random() * Math.PI * 2, r = Math.sqrt(Math.random()) * c.r; return { x: c.x + Math.cos(a) * r, y: c.y + Math.sin(a) * r }; }
function lineSpots(a, b, n) { return Array.from({ length: n }, (_, i) => ({ x: lerp(a.x, b.x, (i + 0.5) / n), y: lerp(a.y, b.y, (i + 0.5) / n) })); }

/** Units that keep firing at the nearest living target within range while `S.fight` is on. */
function* gunner(S, u, targets, range, o = {}) {
  let next = S.t + (o.delay || 0);
  while (!u.dead) {
    const alive = targets.filter((x) => !x.dead && !x.hidden && dist(x, u) <= range);
    if (alive.length && S.t >= next) {
      const tg = alive.sort((a, b) => dist(a, u) - dist(b, u))[0];
      u.paused = !!o.stop;
      S.shoot(u, { x: tg.x + rnd(-2, 2), y: tg.y + rnd(-2, 2) }, { arc: o.arc || 0, dur: o.arc ? 1.2 : 0.22, onHit: () => { S.impact(tg.x, tg.y, o.arc ? 1 : 0.5, !!o.arc); S.damage(tg, o.dmg || 0.34); } });
      next = S.t + (o.reload || 0.9) + rnd(0, 0.2);
    }
    if (!alive.length) u.paused = false;
    yield;
  }
}

// ------------------------------------------------------------------ the demos

const DEMOS = {
  *"line-spread"(S) {
    const tanks = [];
    for (let i = 0; i < 6; i++) tanks.push(S.unit(105 + (i % 3) * 34, 145 + Math.floor(i / 3) * 36, "tank"));
    yield* S.wait(0.5);
    yield* S.box(75, 115, 200, 205, tanks);
    S.setCap(1);
    yield* S.wait(0.3);
    const a = { x: 470, y: 90 }, b = { x: 560, y: 290 };
    S.mouse.kind = "move";
    yield* S.dragLine([a, b], "move");
    S.click();
    const spots = lineSpots(a, b, tanks.length);
    S.setCap(2);
    tanks.forEach((u, i) => { u.orders = [{ ...spots[i], kind: "move" }]; S.spawn((function* () { yield* S.move(u, spots[i].x, spots[i].y, 70); u.orders = []; })()); });
    S.mouse.kind = null;
    yield* S.wait(0.4);
    S.fade(S.lines[0]);
    yield* S.wait(4.5);
  },

  *"attack-move"(S) {
    const tanks = [S.unit(90, 150, "tank"), S.unit(90, 190, "tank"), S.unit(115, 170, "tank")];
    const foes = [S.unit(380, 140, "tank1", RED), S.unit(400, 205, "tank1", RED)];
    S.select(tanks);
    yield* S.wait(0.4);
    S.press("A");
    S.hint = h("hint_attack_move");
    S.mouse.kind = "attack_move";
    yield* S.cursorTo(640, 175, 0.9);
    S.click();
    S.hint = "";
    S.mouse.kind = null;
    S.setCap(1);
    const goals = [{ x: 630, y: 150 }, { x: 630, y: 200 }, { x: 655, y: 175 }];
    tanks.forEach((u, i) => {
      u.orders = [{ ...goals[i], kind: "attack_move" }];
      S.spawn(S.move(u, goals[i].x, goals[i].y, 34));
      S.spawn(gunner(S, u, foes, 120, { stop: true, reload: 1.1, dmg: 0.2 }));
    });
    yield* S.until(() => foes.every((f) => f.dead));
    S.setCap(2);
    yield* S.wait(4);
  },

  *patrol(S) {
    const f = S.unit(120, 260, "fighter");
    S.select([f]);
    yield* S.wait(0.4);
    S.press("P");
    S.hint = h("hint_patrol");
    S.mouse.kind = "patrol";
    yield* S.cursorTo(600, 110, 0.9);
    S.click();
    S.hint = "";
    S.mouse.kind = null;
    f.orders = [{ x: 600, y: 110, kind: "patrol" }];
    S.setCap(1);
    const scout = S.unit(720, 40, "airscout", RED);
    S.spawn(S.move(scout, 420, 150, 38));
    S.spawn(gunner(S, f, [scout], 70, { reload: 0.5, dmg: 0.25 }));
    for (let lap = 0; lap < 2; lap++) {
      yield* S.move(f, 600, 110, 110);
      yield* S.move(f, 120, 260, 110);
    }
    S.setCap(2);
    yield* S.move(f, 600, 110, 110);
    yield* S.wait(0.6);
  },

  *"ground-fire"(S) {
    const guns = [S.unit(110, 160, "arty"), S.unit(110, 210, "arty")];
    S.fog = { viewers: [{ u: guns[0], r: 70 }, { u: guns[1], r: 70 }] };
    const ghost = S.unit(520, 180, "factory", RED, { ghost: true });
    S.rings.push({ u: guns[0], r: 440, color: C.range, label: "" });
    yield* S.wait(1.2);
    S.select(guns);
    S.setCap(1);
    S.press("G");
    S.hint = h("hint_ground_fire");
    S.mouse.kind = "ground";
    yield* S.cursorTo(520, 182, 0.9);
    S.click();
    S.hint = "";
    S.mouse.kind = null;
    guns.forEach((u) => (u.orders = [{ x: 520, y: 182, kind: "ground" }]));
    S.setCap(2);
    for (let v = 0; v < 3; v++) {
      for (const g of guns) {
        const p = { x: 520 + rnd(-14, 14), y: 182 + rnd(-12, 12) };
        S.shoot(g, p, { arc: 70, dur: 1.5, onHit: () => S.impact(p.x, p.y, 1) });
        yield* S.wait(0.25);
      }
      yield* S.wait(1.3);
    }
    yield* S.wait(1.8);
    guns.forEach((u) => (u.orders = []));
    S.setCap(3);
    yield* S.wait(2.5);
  },

  *"area-shelling"(S) {
    const guns = [S.unit(90, 130, "arty"), S.unit(90, 180, "arty"), S.unit(90, 230, "arty"), S.unit(60, 180, "howitzer")];
    S.fog = { viewers: guns.map((u) => ({ u, r: 60 })) };
    const blips = [[500, 150], [540, 190], [480, 215], [560, 140], [520, 240]].map(([x, y]) => S.unit(x, y, "tank1", RED, { blip: true }));
    yield* S.wait(0.6);
    S.select(guns);
    S.press("G");
    S.hint = h("hint_ground_fire");
    S.mouse.kind = "ground";
    yield* S.wait(0.4);
    S.setCap(1);
    const c = yield* S.dragCircle(520, 190, 75, "ground", 0.9);
    S.hint = "";
    S.mouse.kind = null;
    guns.forEach((u) => (u.orders = [{ x: 520, y: 190, kind: "ground" }]));
    S.setCap(2);
    for (let v = 0; v < 6; v++) {
      for (const g of guns) {
        const p = inCircle(c);
        S.shoot(g, p, { arc: 80, dur: 1.6, onHit: () => {
          S.impact(p.x, p.y, g.d.tier === 3 ? 1.6 : 1);
          for (const b of blips) if (!b.dead && dist(b, p) < 16) S.damage(b, 0.5);
        } });
        yield* S.wait(0.18);
      }
      yield* S.wait(0.8);
    }
    yield* S.wait(2);
    guns.forEach((u) => (u.orders = []));
    S.fade(c);
    yield* S.wait(2);
  },

  *"reclaim-area"(S) {
    S.res = { mass: 120, energy: 900 };
    const engs = [S.unit(120, 170, "eng"), S.unit(120, 215, "eng")];
    const ws = [[420, 140], [470, 190], [430, 240], [520, 160], [500, 250]].map(([x, y]) => S.wreck(x, y, 8));
    const ts = [[560, 210], [545, 120]].map(([x, y]) => S.tree(x, y, 6));
    S.wreck(640, 60, 8);
    S.select(engs);
    yield* S.wait(0.4);
    S.press("E");
    S.hint = h("hint_reclaim");
    S.mouse.kind = "reclaim";
    const c = yield* S.dragCircle(490, 195, 100, "reclaim", 0.9);
    S.hint = "";
    S.mouse.kind = null;
    S.setCap(1);
    engs.forEach((u) => (u.orders = [{ x: 490, y: 195, kind: "reclaim" }]));
    const jobs = [...ws, ...ts];
    const take = function* (e, list) {
      for (const w of list) {
        const near = { x: w.x - 22, y: w.y + (e === engs[0] ? -6 : 6) };
        yield* S.move(e, near.x, near.y, 45);
        const bm = S.beam(e, w);
        while (w.left > 0) {
          w.left -= 0.02;
          if (Math.random() < 0.1) { const m = w.r > 6 ? 3 : 1; S.res.mass += m; if (w.r < 7) S.res.energy += 8; }
          yield;
        }
        bm.on = false;
        S.float(w.x, w.y, w.r < 7 ? "+E" : "+M", w.r < 7 ? "#ffd741" : "#bed7f0");
      }
    };
    S.setCap(2);
    yield* S.all(take(engs[0], [jobs[0], jobs[3], jobs[6], jobs[5]]), take(engs[1], [jobs[2], jobs[1], jobs[4]]));
    engs.forEach((u) => (u.orders = []));
    S.fade(c);
    yield* S.wait(2.5);
  },

  *"revive-area"(S) {
    const scav = [S.unit(120, 160, "scav"), S.unit(120, 210, "scav")];
    const ws = [[430, 150], [480, 215], [520, 150]].map(([x, y]) => S.wreck(x, y, 9));
    S.select(scav);
    yield* S.wait(0.4);
    S.press("J");
    S.hint = h("hint_revive");
    S.mouse.kind = "revive";
    const c = yield* S.dragCircle(475, 180, 85, "revive", 0.9);
    S.hint = "";
    S.mouse.kind = null;
    S.setCap(1);
    scav.forEach((u) => (u.orders = [{ x: 475, y: 180, kind: "revive" }]));
    const work = function* (s, list) {
      for (const w of list) {
        yield* S.move(s, w.x - 26, w.y + 8, 45);
        const u = S.unit(w.x, w.y, "tank", BLUE, { build: 0 });
        const bm = S.beam(s, u, "#4fd2e0");
        while (u.build < 1) { u.build = Math.min(1, u.build + 0.009); w.left = 1 - u.build; yield; }
        bm.on = false;
      }
    };
    S.setCap(2);
    yield* S.all(work(scav[0], [ws[0], ws[2]]), work(scav[1], [ws[1]]));
    scav.forEach((u) => (u.orders = []));
    S.fade(c);
    yield* S.wait(2.5);
  },

  *"load-unload"(S) {
    S.waters.push([{ x: 300, y: 0 }, { x: 390, y: 0 }, { x: 420, y: 360 }, { x: 330, y: 360 }]);
    const tanks = [S.unit(150, 140, "tank"), S.unit(175, 170, "tank"), S.unit(140, 195, "tank"), S.unit(185, 215, "tank")];
    const stork = S.unit(90, 280, "stork");
    stork.cargo = "0/8";
    S.select([stork]);
    yield* S.wait(0.4);
    S.press("L");
    S.hint = h("hint_load_units");
    S.mouse.kind = "load";
    const c = yield* S.dragCircle(165, 178, 55, "load", 0.8);
    S.hint = "";
    S.mouse.kind = null;
    S.setCap(1);
    yield* S.move(stork, 165, 178, 70);
    let n = 0;
    for (const u of tanks) {
      yield* S.move(u, 165, 178, 60);
      u.hidden = true;
      n += 4;
      stork.cargo = `${n}/8`;
      if (n >= 8) break;
    }
    S.fade(c);
    S.setCap(2);
    S.press("K");
    S.hint = h("hint_unload");
    S.mouse.kind = "unload";
    const c2 = yield* S.dragCircle(560, 180, 50, "unload", 0.7);
    S.hint = "";
    S.mouse.kind = null;
    stork.orders = [{ x: 560, y: 180, kind: "unload" }];
    yield* S.move(stork, 560, 180, 80);
    stork.orders = [];
    const carried = tanks.filter((u) => u.hidden);
    carried.forEach((u, i) => { u.x = 560; u.y = 180; u.hidden = false; const a = i * Math.PI + 0.6; S.spawn(S.move(u, 560 + Math.cos(a) * 32, 180 + Math.sin(a) * 30, 40)); });
    stork.cargo = "0/8";
    S.fade(c2);
    S.setCap(3);
    yield* S.wait(2.2);
    yield* S.move(stork, 380, 270, 80);
    yield* S.wait(1.6);
  },

  *terraform(S) {
    const hill = S.hill(450, 180, 120, 80, 4);
    S.res = { mass: 400, energy: 6000 };
    const e = S.unit(170, 190, "eng");
    S.select([e]);
    S.hud = { x: 14, y: H - 58, order: "terraform", on: false, label: "" };
    yield* S.wait(0.5);
    yield* S.cursorTo(36, H - 36, 0.7);
    S.click();
    S.hud.on = true;
    S.hint = h("hint_terraform_level");
    S.mouse.kind = "terraform";
    S.setCap(1);
    const c = yield* S.dragCircle(450, 180, 95, "terraform", 0.9);
    S.hint = "";
    S.mouse.kind = null;
    S.hud.on = false;
    e.orders = [{ x: 450, y: 180, kind: "terraform" }];
    yield* S.move(e, 340, 200, 40);
    S.setCap(2);
    const bm = S.beam(e, { x: 450, y: 180 }, "#ffcc52");
    while (hill.flat < 1) { hill.flat += 0.004; S.res.energy -= 3; yield; }
    bm.on = false;
    e.orders = [];
    S.fade(c);
    yield* S.wait(2.5);
  },

  *queue(S) {
    S.deposits.push({ x: 300, y: 110 }, { x: 430, y: 250 }, { x: 560, y: 120 });
    const e = S.unit(120, 190, "eng");
    S.select([e]);
    S.hud = { x: 14, y: H - 58, d: DEF.pump, on: false, label: name("pump") };
    yield* S.wait(0.4);
    yield* S.cursorTo(36, H - 36, 0.6);
    S.click();
    S.hud.on = true;
    S.press("Shift", 6);
    S.mouse.kind = null;
    const sites = [];
    for (const d of S.deposits) {
      yield* S.cursorTo(d.x, d.y, 0.55);
      S.click();
      sites.push(S.unit(d.x, d.y, "pump", BLUE, { build: 0, ghost: true }));
      e.orders.push({ x: d.x, y: d.y, kind: "assist" });
      yield* S.wait(0.15);
    }
    S.hud.on = false;
    S.mouse.kind = "move";
    yield* S.cursorTo(650, 300, 0.6);
    S.click();
    e.orders.push({ x: 650, y: 300, kind: "move" });
    S.mouse.kind = null;
    S.setCap(1);
    yield* S.cursorTo(600, 340, 0.5);
    yield* S.wait(0.8);
    S.setCap(2);
    for (const s of sites) {
      yield* S.move(e, s.x - 20, s.y + 14, 50);
      s.ghost = false;
      const bm = S.beam(e, s, "#4fd2e0");
      while (s.build < 1) { s.build = Math.min(1, s.build + 0.015); yield; }
      bm.on = false;
      e.orders.shift();
    }
    yield* S.move(e, 650, 300, 50);
    e.orders = [];
    yield* S.wait(1.5);
  },

  *assist(S) {
    const fac = S.unit(470, 180, "factory");
    const tank = S.unit(470, 180, "tank", BLUE, { build: 0.05, hidden: false });
    tank.size = 18;
    const engs = [S.unit(120, 140, "eng"), S.unit(120, 230, "eng")];
    const bf = S.beam(fac, tank, "#4fd2e0");
    let rate = 0.0018;
    S.spawn((function* () { while (tank.build < 1) { tank.build = Math.min(1, tank.build + rate); yield; } bf.on = false; })());
    yield* S.wait(1.4);
    yield* S.box(90, 110, 160, 260, engs);
    S.mouse.kind = "assist";
    yield* S.cursorTo(472, 186, 0.8);
    S.click();
    S.mouse.kind = null;
    S.setCap(1);
    engs.forEach((u) => (u.orders = [{ x: 470, y: 180, kind: "assist" }]));
    yield* S.all(S.move(engs[0], 420, 140, 45), S.move(engs[1], 420, 225, 45));
    const b1 = S.beam(engs[0], fac), b2 = S.beam(engs[1], fac);
    rate = 0.006;
    S.setCap(2);
    yield* S.until(() => tank.build >= 1);
    b1.on = b2.on = false;
    yield* S.move(tank, 600, 180, 40);
    yield* S.wait(2);
  },

  *"pump-area"(S) {
    S.deposits.push({ x: 420, y: 130 }, { x: 470, y: 200 }, { x: 400, y: 240 }, { x: 600, y: 90 }, { x: 640, y: 280 });
    const engs = [S.unit(140, 160, "eng"), S.unit(140, 210, "eng")];
    S.select(engs);
    S.hud = { x: 14, y: H - 58, d: DEF.pump, on: false, label: name("pump") };
    yield* S.wait(0.4);
    yield* S.cursorTo(36, H - 36, 0.6);
    S.click();
    S.hud.on = true;
    S.hint = h("hint_build_deposit", name("pump").toUpperCase());
    S.setCap(1);
    const c = yield* S.dragCircle(440, 190, 80, "assist", 0.9);
    S.hint = "";
    S.hud.on = false;
    const inside = S.deposits.filter((d) => dist(d, c) <= c.r);
    const sites = inside.map((d) => S.unit(d.x, d.y, "pump", BLUE, { build: 0, ghost: true }));
    S.fade(c);
    S.setCap(2);
    const work = function* (e, list) {
      for (const s of list) {
        yield* S.move(e, s.x - 22, s.y + 10, 50);
        s.ghost = false;
        const bm = S.beam(e, s, "#4fd2e0");
        while (s.build < 1) { s.build = Math.min(1, s.build + 0.016); yield; }
        bm.on = false;
      }
    };
    yield* S.all(work(engs[0], [sites[0], sites[1]]), work(engs[1], [sites[2]]));
    yield* S.wait(2.5);
  },

  *"build-row"(S) {
    const e = S.unit(140, 200, "eng");
    S.select([e]);
    S.hud = { x: 14, y: H - 58, d: DEF.windmill, on: false, label: name("windmill") };
    yield* S.wait(0.4);
    yield* S.cursorTo(36, H - 36, 0.6);
    S.click();
    S.hud.on = true;
    S.hint = h("hint_build", name("windmill").toUpperCase());
    S.setCap(1);
    const a = { x: 330, y: 120 }, b = { x: 600, y: 170 };
    yield* S.cursorTo(a.x, a.y, 0.6);
    S.mouse.press = 9;
    const sites = [];
    const n = 5, t0 = S.t;
    while (S.t < t0 + 1) {
      const k = ease((S.t - t0) / 1);
      S.mouse.x = lerp(a.x, b.x, k); S.mouse.y = lerp(a.y, b.y, k);
      const want = Math.floor(k * (n - 1) + 1e-6) + 1;
      while (sites.length < want) { const q = sites.length / (n - 1); sites.push(S.unit(lerp(a.x, b.x, q), lerp(a.y, b.y, q), "windmill", BLUE, { build: 0, ghost: true })); }
      yield;
    }
    while (sites.length < n) { const q = sites.length / (n - 1); sites.push(S.unit(lerp(a.x, b.x, q), lerp(a.y, b.y, q), "windmill", BLUE, { build: 0, ghost: true })); }
    S.mouse.press = 0;
    S.hint = "";
    S.hud.on = false;
    S.setCap(2);
    for (const s of sites) {
      yield* S.move(e, s.x - 6, s.y + 34, 55);
      s.ghost = false;
      const bm = S.beam(e, s, "#4fd2e0");
      while (s.build < 1) { s.build = Math.min(1, s.build + 0.025); yield; }
      bm.on = false;
    }
    yield* S.wait(2);
  },

  *ferry(S) {
    S.waters.push([{ x: 300, y: 0 }, { x: 400, y: 0 }, { x: 420, y: 360 }, { x: 320, y: 360 }]);
    const stork = S.unit(180, 120, "stork");
    stork.cargo = "0/8";
    const beacon = { x: 180, y: 120 };
    S.select([stork]);
    yield* S.wait(0.4);
    S.press("F");
    S.hint = h("hint_ferry");
    S.mouse.kind = "ferry";
    yield* S.cursorTo(580, 170, 0.9);
    S.click();
    S.hint = "";
    S.mouse.kind = null;
    S.rings.push({ x: beacon.x, y: beacon.y, r: 14, color: css(TINT.carry, 0.9), dash: [3, 3] });
    stork.orders = [{ x: 580, y: 170, kind: "ferry" }, { x: beacon.x, y: beacon.y, kind: "ferry" }];
    S.setCap(1);
    const tanks = [S.unit(40, 210, "tank"), S.unit(40, 250, "tank"), S.unit(20, 230, "tank"), S.unit(10, 280, "tank")];
    S.select(tanks);
    yield* S.wait(0.3);
    S.press("F");
    S.hint = h("hint_ferry_wait");
    S.mouse.kind = "ferry";
    yield* S.cursorTo(182, 122, 0.8);
    S.hint = "";
    S.click();
    S.mouse.kind = null;
    tanks.forEach((u) => (u.orders = [{ x: beacon.x, y: beacon.y, kind: "ferry" }]));
    const wait = (u, i) => S.move(u, beacon.x - 30 + (i % 2) * 22, beacon.y + 26 + Math.floor(i / 2) * 22, 45);
    yield* S.all(...tanks.map(wait));
    S.select([]);
    S.setCap(2);
    for (let trip = 0; trip < 2; trip++) {
      const load = tanks.filter((u) => !u.hidden && !u.done).slice(0, 2);
      for (const u of load) { yield* S.move(u, beacon.x, beacon.y, 45); u.hidden = true; }
      stork.cargo = "8/8";
      yield* S.move(stork, 580, 170, 90);
      load.forEach((u, i) => { u.x = 580; u.y = 170; u.hidden = false; u.done = true; u.orders = []; S.spawn(S.move(u, 600 + trip * 40, 130 + i * 70, 35)); });
      stork.cargo = "0/8";
      yield* S.move(stork, beacon.x, beacon.y, 90);
    }
    yield* S.wait(1.5);
  },

  *"ferry-point"(S) {
    // A ferry already running over the river; a factory rallies to its beacon, a second transport joins.
    S.waters.push([{ x: 330, y: 0 }, { x: 430, y: 0 }, { x: 450, y: 360 }, { x: 350, y: 360 }]);
    const beacon = { x: 220, y: 150 }, drop = { x: 590, y: 170 };
    const ring = { x: beacon.x, y: beacon.y, r: 14, color: css(TINT.carry, 0.9), dash: [3, 3] };
    S.rings.push(ring);
    const route = () => [{ x: drop.x, y: drop.y, kind: "ferry" }, { x: beacon.x, y: beacon.y, kind: "ferry" }];
    const a = S.unit(beacon.x, beacon.y, "stork");
    a.orders = route();
    const fac = S.unit(90, 270, "factory");
    const b = S.unit(110, 60, "stork");
    const made = [];
    const waiting = () => made.filter((u) => u.at && !u.hidden && !u.done);
    // Out of the factory, one every few seconds, straight to the beacon.
    let rallied = false;
    S.spawn((function* () {
      yield* S.until(() => rallied);
      for (let i = 0; i < 6; i++) {
        yield* S.wait(1.6);
        const u = S.unit(fac.x + 26, fac.y - 6, "tank");
        u.orders = [{ x: beacon.x, y: beacon.y, kind: "ferry" }];
        made.push(u);
        const k = made.length - 1;
        S.spawn((function* () { yield* S.move(u, beacon.x - 34 + (k % 3) * 22, beacon.y + 30 + Math.floor(k / 3) % 2 * 22, 45); u.at = true; })());
      }
    })());
    // A transport on the route: loads two waiting tanks, flies over, sets them down, comes back.
    const shuttle = function* (t, side) {
      for (;;) {
        yield* S.move(t, beacon.x + side, beacon.y, 90);
        yield* S.until(() => waiting().length > 0);
        const load = waiting().slice(0, 2);
        load.forEach((u) => (u.done = true));
        for (const u of load) { yield* S.move(u, t.x, t.y, 50); u.hidden = true; }
        t.cargo = "8/8";
        yield* S.move(t, drop.x + side, drop.y, 90);
        load.forEach((u, i) => { u.x = t.x; u.y = t.y; u.hidden = false; u.orders = []; S.spawn(S.move(u, 620 + i * 34, 110 + (made.indexOf(u) % 3) * 60, 35)); });
        t.cargo = "0/8";
      }
    };
    yield* S.wait(0.6);
    S.select([fac]);
    yield* S.wait(0.4);
    S.mouse.kind = "ferry";
    yield* S.cursorTo(beacon.x + 2, beacon.y + 2, 0.8);
    S.click();
    S.mouse.kind = null;
    fac.orders = [{ x: beacon.x, y: beacon.y, kind: "ferry" }];
    rallied = true;
    S.spawn(shuttle(a, 0));
    S.setCap(1);
    yield* S.wait(3.2);
    S.select([b]);
    yield* S.wait(0.4);
    S.mouse.kind = "ferry";
    yield* S.cursorTo(beacon.x + 2, beacon.y - 2, 0.8);
    S.click();
    S.mouse.kind = null;
    b.orders = route();
    S.setCap(2);
    S.spawn(shuttle(b, 12));
    yield* S.wait(1.5);
    S.select([a, b]);
    yield* S.until(() => made.length === 6 && made.every((u) => u.done && !u.hidden));
    yield* S.wait(2);
  },

  *"move-in-step"(S) {
    const mk = () => [S.unit(90, 130, "scout"), S.unit(110, 175, "scout"), S.unit(80, 220, "arty"), S.unit(115, 260, "howitzer")];
    let us = mk();
    S.select(us);
    yield* S.wait(0.4);
    S.mouse.kind = "move";
    yield* S.cursorTo(600, 195, 0.8);
    S.click();
    S.mouse.kind = null;
    const speeds = [110, 110, 45, 22];
    const goals = [{ x: 590, y: 140 }, { x: 610, y: 180 }, { x: 585, y: 220 }, { x: 610, y: 255 }];
    us.forEach((u, i) => { u.orders = [{ ...goals[i], kind: "move" }]; S.spawn(S.move(u, goals[i].x, goals[i].y, speeds[i])); });
    yield* S.wait(3.6);
    S.setCap(1);
    S.units = [];
    us = mk();
    S.select(us);
    yield* S.wait(0.6);
    S.press("Ctrl (right-click)", 2.5);
    S.mouse.kind = "move";
    yield* S.cursorTo(600, 195, 0.8);
    S.click();
    S.mouse.kind = null;
    us.forEach((u, i) => { u.orders = [{ ...goals[i], kind: "move" }]; S.spawn(S.move(u, goals[i].x, goals[i].y, 22 * dist(u, goals[i]) / dist(us[3], goals[3]))); });
    yield* S.wait(24);
  },

  *"fieldworks-line"(S) {
    const e = S.unit(140, 240, "eng");
    S.select([e]);
    S.hud = { x: 14, y: H - 58, d: DEF.sandbag, on: false, label: name("sandbags") };
    yield* S.wait(0.4);
    yield* S.cursorTo(36, H - 36, 0.6);
    S.click();
    S.hud.on = true;
    S.hint = h("hint_build_fieldwork", name("sandbags").toUpperCase());
    S.setCap(1);
    const pts = [];
    for (let i = 0; i <= 12; i++) { const a = -0.9 + i * 0.15; pts.push({ x: 470 + Math.cos(a) * 140, y: 200 + Math.sin(a) * 110 }); }
    const line = yield* S.dragLine(pts, "assist", 1.2);
    S.hint = "";
    S.hud.on = false;
    const sites = [];
    let acc = 0;
    for (let i = 1; i < pts.length; i++) {
      const l = dist(pts[i], pts[i - 1]);
      for (let d = 0; d < l; d += 0) { if (acc <= 0) { const k = d / l; const s = S.unit(lerp(pts[i - 1].x, pts[i].x, k), lerp(pts[i - 1].y, pts[i].y, k), "sandbag", BLUE, { build: 0, ghost: true }); s.size = 14; sites.push(s); acc = 24; } const step = Math.min(acc, l - d); acc -= step; d += step; if (step === 0) break; }
    }
    S.fade(line);
    S.setCap(2);
    for (const s of sites) {
      yield* S.move(e, s.x - 18, s.y + 12, 70);
      s.ghost = false;
      const bm = S.beam(e, s, "#4fd2e0");
      while (s.build < 1) { s.build = Math.min(1, s.build + 0.06); yield; }
      bm.on = false;
    }
    yield* S.wait(2);
  },

  *"counter-battery"(S) {
    const radar = S.unit(170, 180, "radar");
    const base = [S.unit(120, 140, "pump"), S.unit(120, 230, "pump")];
    const guns = [S.unit(230, 150, "arty"), S.unit(230, 215, "arty")];
    const foe = S.unit(620, 190, "arty", RED, { hidden: true });
    S.fog = { viewers: [{ u: radar, r: 60 }, { u: guns[0], r: 60 }, { u: guns[1], r: 60 }] };
    S.rings.push({ u: radar, r: 300, color: C.radar, label: "" });
    yield* S.wait(0.6);
    let shots = 0;
    S.spawn((function* () {
      while (!foe.dead) {
        const p = { x: 140 + rnd(-30, 30), y: 185 + rnd(-40, 40) };
        S.shoot(foe, p, { arc: 90, dur: 2.2, onHit: () => S.impact(p.x, p.y, 1) });
        shots++;
        yield* S.wait(1.6);
      }
    })());
    yield* S.wait(2.2);
    S.setCap(1);
    yield* S.wait(0.4);
    // A shell inside the radar circle gives away the gun that fired it.
    foe.hidden = false; foe.blip = true;
    yield* S.wait(1.6);
    S.select(guns);
    S.setCap(2);
    S.mouse.kind = "ground";
    yield* S.cursorTo(622, 192, 0.8);
    S.click();
    S.mouse.kind = null;
    guns.forEach((u) => (u.orders = [{ x: 620, y: 190, kind: "ground" }]));
    for (let v = 0; v < 3 && !foe.dead; v++) {
      for (const g of guns) {
        const p = { x: 620 + rnd(-10, 10), y: 190 + rnd(-10, 10) };
        S.shoot(g, p, { arc: 90, dur: 2, onHit: () => { S.impact(p.x, p.y, 1); if (dist(p, foe) < 12) S.damage(foe, 0.5); } });
        yield* S.wait(0.3);
      }
      yield* S.wait(1.2);
    }
    S.damage(foe, 2);
    guns.forEach((u) => (u.orders = []));
    yield* S.wait(3);
  },

  *"radar-los"(S) {
    const radar = S.unit(110, 180, "radar");
    const hill = S.hill(290, 180, 45, 56, 4);
    S.rings.push({ u: radar, r: 430, color: C.radar, shadow: { x: hill.x, y: hill.y, r: 50 } });
    S.fog = { viewers: [{ u: radar, r: 50 }], light: true };
    const a = S.unit(470, 40, "tank1", RED, { blip: true });
    const b = S.unit(480, 185, "tank1", RED, { hidden: true });
    yield* S.wait(2.6);
    S.setCap(1);
    yield* S.wait(1.2);
    S.spawn(S.move(a, 440, 30, 10));
    S.spawn(S.move(b, 440, 330, 26));
    const t0 = S.t;
    while (S.t < t0 + 7) {
      const ang = Math.atan2(b.y - radar.y, b.x - radar.x), hang = Math.atan2(hill.y - radar.y, hill.x - radar.x);
      const half = Math.asin(Math.min(0.99, 50 / dist(hill, radar)));
      if (Math.abs(ang - hang) >= half && b.hidden) { b.hidden = false; b.blip = true; S.setCap(2); }
      yield;
    }
    yield* S.wait(2);
  },

  *"armor-angle"(S) {
    const v = DATA.vars || { front: 60, side: 100, rear: 150 };
    const tank = S.unit(400, 185, "tank", RED, { size: 26 });
    // The target faces right (front to the right): an arrow shows its facing.
    S.facing = true;
    const shooters = [
      { u: S.unit(640, 185, "tank"), label: `${v.front}%`, cap: 0 },
      { u: S.unit(400, 30, "tank"), label: `${v.side}%`, cap: 1 },
      { u: S.unit(150, 185, "tank"), label: `${v.rear}%`, cap: 2 },
    ];
    for (const s of shooters) {
      S.setCap(s.cap);
      yield* S.wait(0.5);
      for (let i = 0; i < 2; i++) {
        S.shoot(s.u, { x: tank.x, y: tank.y }, { dur: 0.3, onHit: () => { S.impact(tank.x + (s.u.x - tank.x) * 0.06, tank.y + (s.u.y - tank.y) * 0.08, 0.6, false); S.float(tank.x + (s.u.x - tank.x) * 0.2, tank.y + (s.u.y - tank.y) * 0.25, s.label, "#ffb08a"); } });
        yield* S.wait(1.1);
      }
      yield* S.wait(0.6);
    }
    S.setCap(3);
    const mortar = S.unit(120, 320, "arty");
    yield* S.wait(0.4);
    S.shoot(mortar, { x: tank.x, y: tank.y }, { arc: 140, dur: 1.8, onHit: () => { S.impact(tank.x, tank.y, 1); S.float(tank.x, tank.y, "≈100%", "#ffb08a"); } });
    yield* S.wait(3.5);
  },

  *spotting(S) {
    const gun = S.unit(120, 190, "tank");
    const foe = S.unit(470, 170, "tank1", RED, { hidden: true });
    const scout = S.unit(150, 260, "scout");
    S.fog = { viewers: [{ u: gun, r: 60 }, { u: scout, r: 70 }] };
    S.rings.push({ u: gun, r: 370, color: C.range, label: DATA.words?.range || "" }, { u: gun, r: 60, color: C.vision, dash: [2, 3] });
    yield* S.wait(2.4);
    S.setCap(1);
    S.select([scout]);
    S.mouse.kind = "move";
    yield* S.cursorTo(420, 215, 0.8);
    S.click();
    S.mouse.kind = null;
    scout.orders = [{ x: 420, y: 215, kind: "move" }];
    const t0 = S.t;
    S.spawn((function* () { yield* S.move(scout, 420, 215, 70); scout.orders = []; })());
    yield* S.until(() => dist(scout, foe) < 72 || S.t > t0 + 8);
    foe.hidden = false;
    S.setCap(2);
    S.select([]);
    yield* S.wait(0.6);
    for (let i = 0; i < 3 && !foe.dead; i++) {
      S.shoot(gun, foe, { dur: 0.5, onHit: () => { S.impact(foe.x, foe.y, 0.7, false); S.damage(foe, 0.4); } });
      yield* S.wait(1.8);
    }
    yield* S.wait(2.5);
  },
};

// Facing marker for the armor demo: a short line from the target's nose.
const drawUnitBase = Scene.prototype.drawUnit;
Scene.prototype.drawUnit = function (g, u) {
  if (this.facing && u.team === RED) {
    g.strokeStyle = "rgba(255,255,255,0.55)"; g.lineWidth = 1.5; g.setLineDash([]);
    g.beginPath(); g.moveTo(u.x + 16, u.y); g.lineTo(u.x + 34, u.y); g.lineTo(u.x + 29, u.y - 4); g.moveTo(u.x + 34, u.y); g.lineTo(u.x + 29, u.y + 4); g.stroke();
  }
  drawUnitBase.call(this, g, u);
};

// ------------------------------------------------------------------ runner

const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

for (const fig of document.querySelectorAll("figure.demo")) {
  const id = fig.dataset.demo;
  const script = DEMOS[id];
  const canvas = fig.querySelector(".democanvas");
  const cap = fig.querySelector(".democap");
  if (!script) { cap.textContent = id; continue; }
  const S = new Scene(canvas, cap, id);
  let gen = null, visible = false, running = false, last = 0, endAt = null, playing = !reduced;
  const start = () => { S.reset(); S.bg = null; gen = script(S); endAt = null; };
  const size = () => {
    const w = Math.round(canvas.clientWidth * Math.min(window.devicePixelRatio || 1, 2));
    if (w && canvas.width !== w) { canvas.width = w; canvas.height = Math.round(w / 2); }
  };
  const frame = (t) => {
    const dt = Math.min((t - last) / 1000, 0.05);
    last = t;
    size();
    if (playing) {
      S.step(dt);
      if (gen && endAt === null && gen.next().done) endAt = S.t + 1.2;
      if (endAt !== null && S.t >= endAt) start();
    }
    S.draw();
    running = visible && playing;
    if (running) requestAnimationFrame(frame);
  };
  const wake = () => { if (!running && visible) { running = true; last = performance.now(); requestAnimationFrame(frame); } };
  start();
  new IntersectionObserver((es) => { visible = es[0].isIntersecting; if (visible) { size(); S.draw(); wake(); } }, { rootMargin: "100px" }).observe(canvas);
  fig.querySelector(".replay").addEventListener("click", () => { playing = true; start(); wake(); });
  const video = fig.querySelector("video");
  for (const b of fig.querySelectorAll(".demotabs button")) {
    b.addEventListener("click", () => {
      fig.querySelectorAll(".demotabs button").forEach((x) => x.classList.toggle("on", x === b));
      const clip = b.dataset.show === "clip";
      video.hidden = !clip;
      canvas.hidden = clip;
      if (clip) { video.play(); playing = false; } else { video.pause(); playing = !reduced; wake(); }
    });
  }
}

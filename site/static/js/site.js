// Site behaviour: download switch, unit table filters and sorting, icon canvases, language memory.
import { unitIcon, orderIcon } from "./icons.js";

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const dpr = () => Math.min(window.devicePixelRatio || 1, 3);

// ---- language: remember an explicit choice for the root redirect
$$("[data-setlang]").forEach((a) => a.addEventListener("click", () => {
  try { localStorage.setItem("lr-lang", a.dataset.setlang); } catch (e) { /* private mode */ }
}));
try { if (!localStorage.getItem("lr-lang")) localStorage.setItem("lr-lang", document.body.dataset.lang); } catch (e) { /* ignore */ }

// ---- strategic icons and order glyphs, drawn like the game draws them
const ICON_TINT = [0.85, 0.88, 0.9];
function drawIcons(root = document) {
  for (const c of $$("canvas.sicon", root)) {
    const css = c.classList.contains("sm") ? 20 : 32;
    const px = Math.round(css * dpr());
    c.width = c.height = px;
    const glyphs = c.dataset.glyphs ? c.dataset.glyphs.split(",") : [];
    c.getContext("2d").drawImage(unitIcon(c.dataset.shape, glyphs, +c.dataset.tier, px, ICON_TINT, c.dataset.tier === "0"), 0, 0);
  }
  for (const c of $$("canvas.ordericon", root)) {
    const px = Math.round((c.classList.contains("sm") ? 18 : 28) * dpr());
    c.width = c.height = px;
    c.getContext("2d").drawImage(orderIcon(c.dataset.order, px), 0, 0);
  }
}
drawIcons();

// ---- download: pick the visitor's system, allow switching
function detectOs() {
  const p = ((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "").toLowerCase();
  const ua = navigator.userAgent.toLowerCase();
  if (p.includes("win") || ua.includes("windows")) return "windows";
  if (ua.includes("android") || ua.includes("iphone") || ua.includes("ipad")) return "windows";
  if (p.includes("mac") || ua.includes("mac os")) return "mac";
  if (p.includes("linux") || ua.includes("linux") || ua.includes("x11") || ua.includes("cros")) return "linux";
  return "windows";
}

const get = $("#download");
if (get) {
  const show = (os) => {
    $$(".osswitch button").forEach((b) => b.classList.toggle("on", b.dataset.os === os));
    $$(".dl, .steps", get).forEach((el) => el.classList.toggle("on", el.dataset.os === os));
  };
  const detected = detectOs();
  let chosen = null;
  try { chosen = localStorage.getItem("lr-os"); } catch (e) { /* ignore */ }
  show(chosen || (detected === "mac" ? "windows" : detected));
  if (detected === "mac" && !chosen) $(".other-os", get).hidden = false;
  $$(".osswitch button").forEach((b) => b.addEventListener("click", () => {
    show(b.dataset.os);
    try { localStorage.setItem("lr-os", b.dataset.os); } catch (e) { /* ignore */ }
  }));

  // The page was built with the newest release at that time; ask GitHub for a newer one.
  const baked = JSON.parse(get.dataset.release || "{}");
  const repo = (get.dataset.latest.match(/github\.com\/([^/]+\/[^/]+)\//) || [])[1];
  if (repo) {
    fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
      .then((r) => (r.ok ? r.json() : null))
      .then((rel) => {
        if (!rel || rel.tag_name === baked.tag) return;
        const set = (os, suffix) => {
          const a = rel.assets.find((x) => x.name.endsWith(suffix));
          const box = $(`.dl[data-os="${os}"]`, get);
          if (!a || !box) return;
          $("a.btn", box).href = a.browser_download_url;
          $(".fname", box).textContent = a.name;
          $(".fsize", box).textContent = `${Math.round(a.size / 1e6)} MB`;
        };
        set("windows", "-windows-x86_64.zip");
        set("linux", "-linux-x86_64.tar.gz");
        $(".vtag", get).textContent = rel.tag_name;
        $(".vdate", get).textContent = (rel.published_at || "").slice(0, 10);
      })
      .catch(() => {});
  }
}

// ---- sortable tables
for (const table of $$("table.sortable")) {
  const ths = $$("thead th", table);
  ths.forEach((th, col) => {
    if (!th.dataset.sort) return;
    th.addEventListener("click", () => {
      const asc = !th.classList.contains("asc");
      ths.forEach((t) => t.classList.remove("asc", "desc"));
      th.classList.add(asc ? "asc" : "desc");
      const body = table.tBodies[0];
      const rows = [...body.rows];
      const key = (r) => {
        const td = r.cells[col];
        return th.dataset.sort === "n" ? parseFloat(td.dataset.v ?? td.textContent) || 0 : td.textContent.trim().toLowerCase();
      };
      rows.sort((a, b) => {
        const x = key(a), y = key(b);
        return (x < y ? -1 : x > y ? 1 : 0) * (asc ? 1 : -1);
      });
      rows.forEach((r) => body.appendChild(r));
    });
  });
}

// ---- unit list filters
const units = $("table.units");
if (units) {
  const state = { domain: "all", tier: "all", q: "" };
  const apply = () => {
    for (const r of units.tBodies[0].rows) {
      const ok = (state.domain === "all" || r.dataset.domain === state.domain)
        && (state.tier === "all" || r.dataset.tier === state.tier)
        && (!state.q || r.cells[1].textContent.toLowerCase().includes(state.q));
      r.hidden = !ok;
    }
    const h = new URLSearchParams();
    if (state.domain !== "all") h.set("domain", state.domain);
    if (state.tier !== "all") h.set("tier", state.tier);
    history.replaceState(null, "", h.toString() ? "#" + h : location.pathname);
  };
  const groups = $$(".fgroup");
  const pick = (attr, value) => {
    state[attr] = value;
    for (const g of groups) $$(`button[data-${attr}]`, g).forEach((b) => b.classList.toggle("on", b.dataset[attr] === value));
    apply();
  };
  for (const g of groups) {
    $$("button", g).forEach((b) => b.addEventListener("click", () => {
      if (b.dataset.domain) pick("domain", b.dataset.domain);
      if (b.dataset.tier) pick("tier", b.dataset.tier);
    }));
  }
  $(".ufind").addEventListener("input", (e) => { state.q = e.target.value.trim().toLowerCase(); apply(); });
  const h = new URLSearchParams(location.hash.slice(1));
  if (h.get("domain")) pick("domain", h.get("domain"));
  if (h.get("tier")) pick("tier", h.get("tier"));
}

// ---- side index: mark the section in view
const sideLinks = $$(".sidein a[href^='#']");
if (sideLinks.length && "IntersectionObserver" in window) {
  const byId = new Map(sideLinks.map((a) => [decodeURIComponent(a.getAttribute("href").slice(1)), a]));
  const seen = new Set();
  const obs = new IntersectionObserver((entries) => {
    for (const e of entries) (e.isIntersecting ? seen.add(e.target.id) : seen.delete(e.target.id));
    const first = [...byId.keys()].find((id) => seen.has(id));
    if (first) sideLinks.forEach((a) => a.classList.toggle("on", a === byId.get(first)));
  }, { rootMargin: "-60px 0px -60% 0px" });
  for (const id of byId.keys()) { const el = document.getElementById(id); if (el) obs.observe(el); }
}

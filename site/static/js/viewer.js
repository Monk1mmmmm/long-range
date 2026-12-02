// Unit model viewer: the unit's .glb with its albedo, normal map and team colour baked the way the
// game bakes them (src/view/models.rs: albedo x brightness, then team areas pulled towards the team
// colour scaled by the texel's brightness).
import * as THREE from "three";
import { GLTFLoader } from "../vendor/three/loaders/GLTFLoader.js";

const loadImage = (src) => new Promise((ok, fail) => {
  const im = new Image();
  im.onload = () => ok(im);
  im.onerror = fail;
  im.src = src;
});

function pixels(img) {
  const c = document.createElement("canvas");
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const ctx = c.getContext("2d", { willReadFrequently: true });
  ctx.drawImage(img, 0, 0);
  return ctx.getImageData(0, 0, c.width, c.height);
}

function bake(albedo, mask, rgb, brightness, out) {
  const a = albedo.data, m = mask ? mask.data : null, o = out.data;
  for (let i = 0; i < a.length; i += 4) {
    let r = a[i] / 255 * brightness, g = a[i + 1] / 255 * brightness, b = a[i + 2] / 255 * brightness;
    if (m) {
      const k = Math.min(m[i] / 255, 1);
      if (k > 0) {
        const lum = (r + g + b) / 3, s = 0.45 + lum * 1.3;
        r += (rgb[0] * s - r) * k;
        g += (rgb[1] * s - g) * k;
        b += (rgb[2] * s - b) * k;
      }
    }
    o[i] = Math.min(Math.max(r, 0), 1) * 255;
    o[i + 1] = Math.min(Math.max(g, 0), 1) * 255;
    o[i + 2] = Math.min(Math.max(b, 0), 1) * 255;
    o[i + 3] = 255;
  }
}

async function setup(box) {
  const canvas = box.querySelector(".vcanvas");
  const d = box.dataset;
  const loading = document.createElement("div");
  loading.className = "vload";
  loading.textContent = "…";
  box.appendChild(loading);

  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.05;
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(30, 4 / 3, 0.05, 500);
  scene.add(new THREE.HemisphereLight(0xdfe8f0, 0x252b30, 1.6));
  const sun = new THREE.DirectionalLight(0xfff4e6, 2.4);
  sun.position.set(-4, 7, -5);
  scene.add(sun);
  const rim = new THREE.DirectionalLight(0x9fb8d0, 0.9);
  rim.position.set(5, 3, 6);
  scene.add(rim);

  const [gltf, albedoImg, maskImg, normalImg] = await Promise.all([
    new GLTFLoader().loadAsync(d.mesh),
    d.albedo ? loadImage(d.albedo) : null,
    d.teamMask ? loadImage(d.teamMask).catch(() => null) : null,
    d.normal ? loadImage(d.normal).catch(() => null) : null,
  ]);
  const brightness = parseFloat(d.brightness || "2.1");
  let map = null, bakeTo = null, albedo = null, mask = null, ctx = null;
  if (albedoImg) {
    albedo = pixels(albedoImg);
    mask = maskImg && maskImg.naturalWidth === albedoImg.naturalWidth ? pixels(maskImg) : null;
    const c = document.createElement("canvas");
    c.width = albedo.width;
    c.height = albedo.height;
    ctx = c.getContext("2d");
    bakeTo = ctx.createImageData(albedo.width, albedo.height);
    map = new THREE.CanvasTexture(c);
    map.flipY = false;
    map.colorSpace = THREE.SRGBColorSpace;
    map.anisotropy = 4;
  }
  const paint = (rgb) => {
    if (!map) return;
    bake(albedo, mask, rgb, brightness, bakeTo);
    ctx.putImageData(bakeTo, 0, 0);
    map.needsUpdate = true;
  };
  const first = box.querySelector(".sw.on");
  paint(first ? first.dataset.color.split(",").map(Number) : [0.2, 0.45, 1]);
  let normalMap = null;
  if (normalImg) {
    normalMap = new THREE.Texture(normalImg);
    normalMap.flipY = false;
    normalMap.needsUpdate = true;
  }
  const mat = new THREE.MeshStandardMaterial({ map, normalMap, roughness: 0.78, metalness: 0.12, color: map ? 0xffffff : 0x8a96a0 });
  const model = gltf.scene;
  model.traverse((o) => {
    if (o.isMesh) {
      o.material = mat;
      if (!o.geometry.attributes.normal) o.geometry.computeVertexNormals();
    }
  });

  // Fit: centre on the ground, scale to a fixed size.
  const bb = new THREE.Box3().setFromObject(model);
  const size = bb.getSize(new THREE.Vector3());
  const centre = bb.getCenter(new THREE.Vector3());
  const k = 4 / Math.max(size.x, size.y, size.z, 1e-3);
  const holder = new THREE.Group();
  model.position.set(-centre.x, -bb.min.y, -centre.z);
  holder.add(model);
  holder.scale.setScalar(k);
  scene.add(holder);
  const h = size.y * k;

  // Floor grid in the interface's line colours.
  const grid = new THREE.GridHelper(12, 24, 0x3e4e5c, 0x1c242c);
  grid.position.y = 0;
  scene.add(grid);

  // Orbit by hand: drag turns, wheel zooms. Model forward is -Z, so start with a front three-quarter view.
  let yaw = Math.PI * 1.22, pitch = 0.42, dist = 9.5, spin = true;
  const target = new THREE.Vector3(0, Math.min(h * 0.45, 1.6), 0);
  const place = () => {
    camera.position.set(Math.sin(yaw) * Math.cos(pitch) * dist, target.y + Math.sin(pitch) * dist, Math.cos(yaw) * Math.cos(pitch) * dist);
    camera.lookAt(target);
  };
  let dragging = null;
  canvas.addEventListener("pointerdown", (e) => { dragging = { x: e.clientX, y: e.clientY }; canvas.setPointerCapture(e.pointerId); setSpin(false); });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    yaw -= (e.clientX - dragging.x) * 0.008;
    pitch = Math.min(1.35, Math.max(0.02, pitch + (e.clientY - dragging.y) * 0.006));
    dragging = { x: e.clientX, y: e.clientY };
    wake();
  });
  canvas.addEventListener("pointerup", () => { dragging = null; });
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    dist = Math.min(20, Math.max(4, dist * (1 + Math.sign(e.deltaY) * 0.1)));
    wake();
  }, { passive: false });

  const spinBtn = box.querySelector(".vspin");
  const setSpin = (on) => { spin = on; if (spinBtn) spinBtn.classList.toggle("on", on); wake(); };
  if (spinBtn) spinBtn.addEventListener("click", () => setSpin(!spin));
  box.querySelectorAll(".sw").forEach((b) => b.addEventListener("click", () => {
    box.querySelectorAll(".sw").forEach((x) => x.classList.toggle("on", x === b));
    paint(b.dataset.color.split(",").map(Number));
    wake();
  }));

  const resize = () => {
    const w = canvas.clientWidth, hh = canvas.clientHeight;
    if (canvas.width !== Math.round(w * renderer.getPixelRatio()) || canvas.height !== Math.round(hh * renderer.getPixelRatio())) {
      renderer.setSize(w, hh, false);
      camera.aspect = w / Math.max(hh, 1);
      camera.updateProjectionMatrix();
    }
  };
  let visible = true, running = false, last = performance.now();
  const frame = (t) => {
    const dt = Math.min((t - last) / 1000, 0.1);
    last = t;
    if (spin) yaw += dt * 0.35;
    resize();
    place();
    renderer.render(scene, camera);
    running = visible && (spin || dragging);
    if (running) requestAnimationFrame(frame);
  };
  const wake = () => {
    if (!running && visible) {
      running = true;
      last = performance.now();
      requestAnimationFrame(frame);
    }
  };
  new IntersectionObserver((es) => { visible = es[0].isIntersecting; wake(); }).observe(canvas);
  window.addEventListener("resize", wake);
  loading.remove();
  wake();
}

for (const box of document.querySelectorAll(".viewer[data-mesh]")) {
  setup(box).catch((e) => {
    console.error(e);
    const l = box.querySelector(".vload");
    if (l) l.textContent = "WebGL / model failed to load";
  });
}

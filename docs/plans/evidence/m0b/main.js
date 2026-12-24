const { mode, pages, workers, ahead } = window.BENCH;
const [kind, pace, bahead, dec] = mode.split("-");
const tauri = window.__TAURI__;
const base = tauri ? "bench://localhost" : "";
const invoke = tauri ? tauri.core.invoke
  : (cmd, arg) => fetch("/" + cmd, { method: "POST", body: JSON.stringify(arg ?? {}) });
const v = document.getElementById("v");
const frame = () => new Promise(requestAnimationFrame);
let W, H, gl, tex, renderer = "";

async function settle() {
  const t0 = performance.now();
  let last = "", since = t0;
  for (;;) {
    const now = await frame();
    const s = innerWidth + "x" + innerHeight + "@" + devicePixelRatio;
    if (s !== last) [last, since] = [s, now];
    if (now - since > 700 && now - t0 > 1500) break;
  }
  W = Math.round(innerWidth * devicePixelRatio);
  H = Math.round(innerHeight * devicePixelRatio);
}

function setupGl() {
  const c = document.createElement("canvas");
  c.width = W; c.height = H;
  c.style.cssText = "width:100%;height:100%";
  v.append(c);
  gl = c.getContext("webgl2", { alpha: false, antialias: false });
  if (!gl) throw new Error("no WebGL2");
  const sh = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); return o; };
  const p = gl.createProgram();
  gl.attachShader(p, sh(gl.VERTEX_SHADER, `#version 300 es
    out vec2 t; void main(){ vec2 q=vec2(gl_VertexID&1,gl_VertexID>>1); t=vec2(q.x,1.-q.y); gl_Position=vec4(q*2.-1.,0,1); }`));
  gl.attachShader(p, sh(gl.FRAGMENT_SHADER, `#version 300 es
    precision mediump float; in vec2 t; uniform sampler2D s; out vec4 o; void main(){ o=texture(s,t); }`));
  gl.linkProgram(p); gl.useProgram(p);
  const e = gl.getExtension("WEBGL_debug_renderer_info");
  renderer = "webgl2 " + (e ? gl.getParameter(e.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER));
}

const units = [];
if (kind === "spread") { units.push([0]); for (let i = 1; i < pages; i += 2) units.push(i + 1 < pages ? [i, i + 1] : [i]); }
else for (let i = 0; i < pages; i++) units.push([i]);
async function one(i, w, h) {
  const m = new Image();
  m.src = `/jpeg/${i}/${w}/${h}`;
  await m.decode();
  return m;
}
let rd, rest = new Uint8Array(0), chain = Promise.resolve();
async function take(n) {
  const out = new Uint8Array(n);
  let have = 0;
  while (have < n) {
    if (!rest.length) { const { value, done } = await rd.read(); if (done) throw new Error("stream ended"); rest = value; }
    const c = Math.min(rest.length, n - have);
    out.set(rest.subarray(0, c), have);
    rest = rest.subarray(c);
    have += c;
  }
  return out;
}
function next() {
  const p = chain.then(async () => {
    rd ??= (await fetch(`/stream/${W}/${H}/${bahead ?? ahead}`)).body.getReader();
    const h = await take(4);
    return take(new DataView(h.buffer, h.byteOffset, 4).getUint32(0, true));
  });
  chain = p;
  return p;
}
async function streamed() {
  const m = new Image(), url = URL.createObjectURL(new Blob([await next()], { type: "image/jpeg" }));
  m.src = url;
  await m.decode();
  URL.revokeObjectURL(url);
  return m;
}
const src = URL.createObjectURL(new Blob(["onmessage=async e=>{const b=await createImageBitmap(new Blob([e.data[1]]));postMessage([e.data[0],b],[b])}"]));
const pool = kind === "bitmap" ? Array.from({ length: +(dec ?? 4) }, () => ({ w: new Worker(src), n: 0, q: new Map() })) : [];
for (const p of pool) p.w.onmessage = (e) => { p.n--; p.q.get(e.data[0])(e.data[1]); p.q.delete(e.data[0]); };
let canvas, ctx, seq = 0;
async function bitmap() {
  const buf = await next();
  const p = pool.reduce((a, b) => (b.n < a.n ? b : a));
  p.n++;
  return new Promise((ok) => { const id = seq++; p.q.set(id, ok); p.w.postMessage([id, buf], [buf.buffer]); });
}
const holder = document.createElement("div");
holder.style.cssText = "position:fixed;inset:0;z-index:0";
v.style.zIndex = 1;
document.body.append(holder);
const css = {
  tiny: () => "position:absolute;left:0;top:0;width:1px;height:1px",
  clip: (m) => `position:absolute;left:0;top:0;max-width:none;max-height:none;width:${m.naturalWidth / devicePixelRatio}px;clip-path:inset(0 calc(100% - 1px) calc(100% - 1px) 0)`,
  layer: (m) => `position:absolute;left:0;top:0;max-width:none;max-height:none;width:${m.naturalWidth / devicePixelRatio}px;will-change:transform`,
};
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
async function loaded(blob) {
  const m = new Image();
  m.src = URL.createObjectURL(blob);
  await new Promise((ok, ng) => { m.onload = ok; m.onerror = ng; });
  return m;
}
async function probe() {
  const c = document.createElement("canvas").getContext("webgl2"), e = c?.getExtension("WEBGL_debug_renderer_info");
  const out = { gpu: c ? c.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : c.RENDERER) : "none" };
  let i = 1;
  for (const k of ["none", "tiny", "clip", "layer", "none2"]) {
    out[k] = [];
    for (let n = 0; n < 6; n++, i++) {
      const m = await loaded(await (await fetch(`/jpeg/${i}/${W}/${H}`)).blob());
      if (css[k]) { m.style.cssText = css[k](m); holder.append(m); }
      await wait(150);
      const t = performance.now();
      await m.decode();
      out[k].push(Math.round((performance.now() - t) * 10) / 10);
      m.remove();
    }
  }
  return out;
}
async function warmed() {
  const m = await loaded(new Blob([await next()], { type: "image/jpeg" }));
  m.style.cssText = css[kind](m);
  holder.append(m);
  await frame();
  await m.decode();
  URL.revokeObjectURL(m.src);
  return m;
}
let front;
function load(u) {
  if (css[kind]) return warmed().then((m) => [m]);
  if (kind === "bitmap") return bitmap().then((m) => [m]);
  if (kind === "stream") return streamed().then((m) => [m]);
  const [w, h] = kind === "spread" ? [W >> 1, H] : kind === "portrait" ? [2160, 3840] : [W, H];
  return Promise.all(units[u].map((i) => one(i, w, h)));
}
let good = 0, turned = 0;
function check(w, h) {
  const c = new OffscreenCanvas(w, 1), x = c.getContext("2d");
  x.drawImage(canvas, 0, -25);
  const d = x.getImageData(0, 0, w, 1).data;
  let n = 0;
  while (n < w && d[n * 4] < 100) n++;
  const want = Math.min(w, Math.floor(((turned++) + 1) * w / 256)), b = canvas.getBoundingClientRect();
  if (Math.abs(n - want) <= 2 && Math.abs(b.width / b.height - w / h) < 0.01) good++;
}
function show(ms) {
  if (kind === "layer") {
    ms[0].style.zIndex = 1;
    front?.remove();
    front = ms[0];
    return;
  }
  if (css[kind]) ms[0].style.cssText = "";
  if (kind === "bitmap") {
    if (!canvas) { canvas = document.createElement("canvas"); ctx = canvas.getContext("bitmaprenderer"); v.append(canvas); }
    const { width, height } = ms[0];
    if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
    ctx.transferFromImageBitmap(ms[0]);
    canvas.style.width = width / devicePixelRatio + "px";
    if (pace === "check") check(width, height);
    return;
  }
  for (const m of ms) if (kind !== "portrait") m.style.width = m.naturalWidth / devicePixelRatio + "px";
  v.replaceChildren(...ms.toReversed());
}
async function run() {
  await settle();
  renderer = `inner=${innerWidth}x${innerHeight} dpr=${devicePixelRatio} screen=${screen.width}x${screen.height}`;
  if (kind === "probe") throw new Error(JSON.stringify(await probe()));
  await invoke("started");
  const ready = new Map(), shown = [], ticks = [];
  let queued = 0, busy = 0, failed = null;
  const pump = () => {
    while (busy < (kind === "spread" ? workers / 2 : workers) && queued < Math.min(units.length, shown.length + (kind === "spread" ? ahead / 2 : kind === "bitmap" ? (+(bahead ?? 8)) : +(bahead ?? ahead)))) {
      const i = queued++;
      busy++;
      load(i).then((x) => { ready.set(i, x); busy--; pump(); }, (e) => { failed = e; });
    }
  };
  const t0 = performance.now();
  pump();
  while (shown.length < units.length) {
    await frame();
    if (failed) throw failed;
    const now = performance.now() - t0, i = shown.length;
    ticks.push(now);
    if (pace === "hold50" && i && now < shown[0] + units[i][0] * 20) continue;
    if (!ready.has(i)) continue;
    show(ready.get(i));
    ready.delete(i);
    shown.push(now);
    pump();
  }
  await frame();
  if (pace === "check") renderer += ` good=${good}/${turned}`;
  if (kind === "bitmap") renderer += ` canvas=${canvas.width}x${canvas.height}`;
  await invoke("finished", { mode, w: W, h: H, renderer, shown, ticks });
}
run().catch((e) => invoke("failed", { message: String(e && e.stack || e) }));

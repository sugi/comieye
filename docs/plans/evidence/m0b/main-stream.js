const { mode, pages, workers, ahead } = window.BENCH;
const [kind, pace] = mode.split("-");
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
    rd ??= (await fetch(`/stream/${W}/${H}`)).body.getReader();
    const h = await take(4);
    return new Blob([await take(new DataView(h.buffer, h.byteOffset, 4).getUint32(0, true))], { type: "image/jpeg" });
  });
  chain = p;
  return p;
}
async function streamed() {
  const m = new Image(), url = URL.createObjectURL(await next());
  m.src = url;
  await m.decode();
  URL.revokeObjectURL(url);
  return m;
}
function load(u) {
  if (kind === "stream") return streamed().then((m) => [m]);
  const [w, h] = kind === "spread" ? [W >> 1, H] : kind === "portrait" ? [2160, 3840] : [W, H];
  return Promise.all(units[u].map((i) => one(i, w, h)));
}
function show(ms) {
  for (const m of ms) if (kind !== "portrait") m.style.width = m.naturalWidth / devicePixelRatio + "px";
  v.replaceChildren(...ms.toReversed());
}
async function run() {
  await settle();
  renderer = `inner=${innerWidth}x${innerHeight} dpr=${devicePixelRatio} screen=${screen.width}x${screen.height}`;
  await invoke("started");
  const ready = new Map(), shown = [], ticks = [];
  let queued = 0, busy = 0, failed = null;
  const pump = () => {
    while (busy < (kind === "spread" ? workers / 2 : workers) && queued < Math.min(units.length, shown.length + (kind === "spread" ? ahead / 2 : ahead))) {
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
  await invoke("finished", { mode, w: W, h: H, renderer, shown, ticks });
}
run().catch((e) => invoke("failed", { message: String(e && e.stack || e) }));

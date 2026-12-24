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

async function load(i) {
  const url = `${base}/${kind}/${i}/${W}/${H}`;
  if (kind === "raw") {
    const r = await fetch(url);
    if (!r.ok) throw new Error("fetch " + r.status);
    return r.arrayBuffer();
  }
  const m = new Image();
  m.src = url;
  await m.decode();
  return m;
}

function show(x) {
  if (kind !== "raw") {
    if (kind === "jpeg") x.style.width = x.naturalWidth / devicePixelRatio + "px";
    v.replaceChildren(x);
    return;
  }
  const [w, h] = new Uint32Array(x, 0, 2);
  if (tex) gl.deleteTexture(tex);
  tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, w, h);
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(x, 8));
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.viewport(0, 0, W, H);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.viewport((W - w) >> 1, (H - h) >> 1, w, h);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
}

async function run() {
  await settle();
  if (kind === "raw") setupGl();
  await invoke("started");
  const ready = new Map(), shown = [], ticks = [];
  let queued = 0, busy = 0, failed = null;
  const pump = () => {
    while (busy < workers && queued < Math.min(pages, shown.length + ahead)) {
      const i = queued++;
      busy++;
      load(i).then((x) => { ready.set(i, x); busy--; pump(); }, (e) => { failed = e; });
    }
  };
  const t0 = performance.now();
  pump();
  while (shown.length < pages) {
    await frame();
    if (failed) throw failed;
    const now = performance.now() - t0, i = shown.length;
    ticks.push(now);
    if (pace === "hold50" && i && now < shown[0] + i * 20) continue;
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

// The web worker reader of m0b, reporting to bench/page.js. Used with m0b/web-app-main.rs.
const { pages } = window.BENCH, AHEAD = 4;
const units = Array.from({ length: pages }, (_, i) => [i]);
const src = URL.createObjectURL(new Blob(["onmessage=async e=>{const b=await createImageBitmap(new Blob([e.data[1]]));postMessage([e.data[0],b],[b])}"]));
const pool = Array.from({ length: 2 }, () => ({ w: new Worker(src), n: 0, q: new Map() }));
for (const p of pool) p.w.onmessage = (e) => { p.n--; p.q.get(e.data[0])(e.data[1]); p.q.delete(e.data[0]); };
let rd, rest = new Uint8Array(0), chain = Promise.resolve();
async function take(n) {
  const out = new Uint8Array(n);
  for (let have = 0; have < n;) {
    if (!rest.length) rest = (await rd.read()).value;
    const c = Math.min(rest.length, n - have);
    out.set(rest.subarray(0, c), have);
    rest = rest.subarray(c);
    have += c;
  }
  return out;
}
const next = () => (chain = chain.then(async () => {
  rd ??= (await fetch(`/stream/${innerWidth}/${innerHeight}/${AHEAD}`)).body.getReader();
  return take(new DataView((await take(4)).buffer).getUint32(0, true));
}));
let seq = 0, queued = 0;
const ready = new Map();
const fill = (from) => { while (queued < Math.min(pages, from + AHEAD)) ready.set(queued++, next().then((buf) => {
  const p = pool.reduce((a, b) => (b.n < a.n ? b : a)), id = seq++;
  p.n++;
  return new Promise((ok) => { p.q.set(id, ok); p.w.postMessage([id, buf], [buf.buffer]); });
})); };
const canvas = document.createElement("canvas"), ctx = canvas.getContext("bitmaprenderer");
v.append(canvas);
async function prepare(i) { fill(i); (await ready.get(i)).close(); ready.delete(i); fill(i + 1); }
async function show(i) {
  fill(i);
  const b = await ready.get(i), { width: w, height: h } = b;
  ready.delete(i);
  [canvas.width, canvas.height] = [w, h];
  ctx.transferFromImageBitmap(b);
  comieyeBench.onShown(i, [{ page: i, x: 0, y: 0, w, h }], canvas);
  fill(i + 1);
}
addEventListener("keydown", async (e) => {
  if (e.repeat) return;
  const t0 = performance.now();
  for (let i = 1; i < pages; i++) {
    do await new Promise(requestAnimationFrame); while (performance.now() < t0 + (i - 1) * 20);
    await show(i);
  }
});
comieyeBench.attach({ units, prepare });
if (!location.search) show(0);

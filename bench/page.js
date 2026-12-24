// Added to the page before its own scripts. The reader reports to `comieyeBench` when it exists:
//   attach({ units, reset, prepare })  once a book is open. `units` is the turn list. `prepare(n)` resolves when unit n
//                               is decoded, then drops it and moves the look-ahead window to n + 1.
//   onShown(unit, pages, canvas)  whenever a unit is handed to the screen. `pages` is [{ page, x, y, w, h }] in
//                               screen pixels. On a slow network the canvas has fewer.
(() => {
  const CELLS = 16;
  const b = { shown: [], ticks: [], wrong: [], units: null, check: false };
  const attached = new Promise((ok) => { b.attach = (r) => { b.units = r.units; ok(r); }; });
  const tick = (t) => { b.ticks.push(t); requestAnimationFrame(tick); };
  requestAnimationFrame(tick);

  const readCode = (canvas, { x, y, w, h }) => {
    const c = new OffscreenCanvas(CELLS, 1), g = c.getContext("2d", { willReadFrequently: true });
    const onScreen = Math.round(parseFloat(canvas.style.width) * devicePixelRatio), by = canvas.width / (onScreen || canvas.width);
    const at = (i) => Math.floor((x + ((i + 0.5) * w) / CELLS) * by);
    for (let i = 0; i < CELLS; i++) g.drawImage(canvas, at(i), Math.floor((y + h / 80) * by), 1, 1, i, 0, 1, 1);
    const d = g.getImageData(0, 0, CELLS, 1).data;
    const v = Array.from({ length: CELLS }, (_, i) => d[i * 4]);
    const mid = (Math.min(...v) + Math.max(...v)) / 2, bits = v.map((p) => (p < mid ? 1 : 0));
    const n = bits.slice(2, 14).reduce((a, bit) => a * 2 + bit, 0);
    const parity = bits.slice(2, 14).reduce((a, bit) => a ^ bit, 0);
    return bits[0] && !bits[1] && bits[15] && parity === bits[14] ? n : null;
  };
  b.readCode = readCode;

  b.onShown = (unit, pages, canvas) => {
    b.shown.push([unit, performance.now(), pages.length, pages]);
    if (!b.check) return;
    for (const p of pages) {
      if (p.error) continue;
      const got = readCode(canvas, p);
      if (got !== p.page) b.wrong.push({ want: p.page, got });
    }
  };

  b.prepareAll = async () => {
    const r = await attached;
    r.reset?.();
    const t = performance.now();
    for (let i = 0; i < r.units.length; i++) await r.prepare(i);
    return performance.now() - t;
  };
  window.comieyeBench = b;
})();

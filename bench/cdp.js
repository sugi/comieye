// A minimal Chrome DevTools Protocol client, so that headless Chromium and Electron are driven alike.

export async function connect(port, match = () => true) {
  let target;
  for (let i = 0; i < 100 && !target; i++) {
    const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json(), () => []);
    target = list.find((t) => t.type === "page" && match(t.url));
    if (!target) await new Promise((ok) => setTimeout(ok, 100));
  }
  if (!target) throw new Error("no page to connect to");
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok, ng) => { ws.onopen = ok; ws.onerror = () => ng(new Error("DevTools connection failed")); });
  const waiting = new Map(), handlers = new Map();
  let id = 0;
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (!m.id) return handlers.get(m.method)?.(m.params);
    const [ok, ng] = waiting.get(m.id);
    waiting.delete(m.id);
    m.error ? ng(new Error(m.error.message)) : ok(m.result);
  };
  ws.onclose = () => { for (const [, ng] of waiting.values()) ng(new Error("DevTools connection closed")); };
  const send = (method, params = {}) => new Promise((ok, ng) => {
    waiting.set(++id, [ok, ng]);
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  return { send, evaluate, on: (method, f) => handlers.set(method, f), close: () => ws.close() };
}

const form = document.querySelector("form")!, password = document.querySelector<HTMLInputElement>("#password")!;
// Browsers count HTTPS and this computer itself as secure.
document.querySelector<HTMLElement>("#plain")!.hidden = isSecureContext;
const button = document.querySelector("button")!, message = document.querySelector("[role=alert]")!;

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  button.disabled = true;
  message.textContent = "";
  let wait = 0;
  try {
    const r = await fetch("/api/login", {
      method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ password: password.value }),
    });
    // The address stays, so a link to a book opens that book.
    if (r.ok) return location.reload();
    const text = await r.text();
    message.textContent = r.headers.get("content-type")?.includes("json") ? (JSON.parse(text) as { error: string }).error : text;
    wait = Number(r.headers.get("retry-after") ?? 0);
    password.select();
  } catch {
    message.textContent = "comieye does not answer. It may have ended because nobody used it.";
  }
  setTimeout(() => { button.disabled = false; }, wait * 1000);
});

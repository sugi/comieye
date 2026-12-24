import { el } from "../dom.ts";
import { t } from "../i18n.ts";
import type { MenuItem } from "./menu.ts";

/** Shows a message until it is closed. `action` adds a second button. Tells whether that one was pressed. */
export function message(title: string, text: string, action?: string, close = t("Close")): Promise<boolean> {
  const button = (label: string, value: string) => {
    const b = el("button", { type: "button" }, label);
    b.addEventListener("click", () => box.close(value));
    return b;
  };
  const box: HTMLDialogElement = el("dialog", { className: "message" }, el("strong", {}, title), el("p", {}, text));
  box.append(el("div", {}, button(close, ""), ...(action ? [button(action, "action")] : [])));
  document.querySelector("#app")!.append(box);
  box.showModal();
  return new Promise((ok) => box.addEventListener("close", () => { box.remove(); ok(box.returnValue === "action"); }));
}

/** The menu of a book, at a place in the window. */
export function openMenu(menu: MenuItem[], x: number, y: number, choose: (item: MenuItem) => void) {
  const box = el("div", { className: "menu", role: "menu", popover: "auto" });
  for (const item of menu) {
    const b = el("button", { type: "button", role: "menuitem" }, item.label);
    b.addEventListener("click", () => { box.hidePopover(); choose(item); });
    box.append(b);
  }
  box.addEventListener("toggle", (e) => { if (e.newState === "closed") box.remove(); });
  document.querySelector("#app")!.append(box);
  box.showPopover();
  box.style.left = `${Math.max(0, Math.min(x, innerWidth - box.offsetWidth))}px`;
  box.style.top = `${Math.max(0, Math.min(y, innerHeight - box.offsetHeight))}px`;
  box.querySelector("button")!.focus();
}

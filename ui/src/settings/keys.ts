import { el } from "../dom.ts";
import { t } from "../i18n.ts";
import { ACTIONS, keyOf, shown, type Action, type Keys } from "../reader/keys.ts";

interface Source {
  /** The keys with all changes that are not stored yet. */
  keys(): Keys;
  defaults(): Keys;
  /** `undefined` goes back to the default. */
  change(action: Action, keys: string[] | undefined): void;
  /** Shown once the changes are stored. */
  note(text: string): void;
}

const actions = Object.keys(ACTIONS) as Action[];
const isSame = (a: string[], b: string[]) => a.join(" ") === b.join(" ");

/** One row for each action. A key has one action, so adding it takes it away from another one. */
export function keyRows({ keys, defaults, change, note }: Source) {
  /** The defaults are not written to the file. */
  const store = (action: Action, list: string[]) => change(action, isSame(list, defaults()[action]) ? undefined : list);

  function assign(action: Action, wanted: string[]) {
    const now = keys();
    for (const other of actions) {
      const taken = other === action ? [] : now[other].filter((k) => wanted.includes(k));
      if (!taken.length) continue;
      store(other, now[other].filter((k) => !taken.includes(k)));
      note(t("{keys} was taken from “{name}”.", { keys: taken.map(shown).join(", "), name: ACTIONS[other] }));
    }
    store(action, wanted);
  }

  const rows = actions.map((action) => {
    const label = ACTIONS[action];
    const list = el("span", { className: "keys" });
    const add = el("button", { type: "button", ariaLabel: t("Add a key: {name}", { name: label }), title: t("Add a key") }, "+");
    const reset = el("button", { type: "button", ariaLabel: t("Reset {name}", { name: label }), title: t("Back to the default") }, "\u21ba");
    let waits = false;
    const wait = (on: boolean) => {
      waits = on;
      add.textContent = on ? t("Press a key…") : "+";
      add.classList.toggle("waits", on);
    };
    add.addEventListener("click", () => { add.focus(); wait(!waits); });
    add.addEventListener("blur", () => wait(false));
    add.addEventListener("keydown", (e) => {
      // Tab leaves the button, which ends the waiting.
      if (!waits || e.key === "Tab") return;
      e.preventDefault();
      e.stopPropagation();
      const key = e.repeat ? null : keyOf(e);
      if (key === null) return;
      wait(false);
      const now = keys()[action];
      if (!now.includes(key)) assign(action, [...now, key]);
    });
    reset.addEventListener("click", () => assign(action, defaults()[action]));
    const show = () => {
      const now = keys()[action];
      list.replaceChildren(...now.map((k) => {
        const b = el("button", { type: "button", ariaLabel: t("Remove {key}: {name}", { key: shown(k), name: label }), title: t("Remove") }, `${shown(k)} \u00d7`);
        b.addEventListener("click", () => store(action, keys()[action].filter((other) => other !== k)));
        return b;
      }));
      reset.style.visibility = isSame(now, defaults()[action]) ? "hidden" : "";
    };
    return { show, element: el("div", { className: "row" }, el("div", {}, label), el("div", { className: "keys" }, list, add), reset) };
  });

  const resetAll = el("button", { type: "button" }, t("Reset all keys"));
  const changed = () => actions.filter((a) => !isSame(keys()[a], defaults()[a]));
  resetAll.addEventListener("click", () => { for (const a of changed()) change(a, undefined); });
  return {
    elements: [...rows.map((r) => r.element), resetAll],
    show() {
      for (const r of rows) r.show();
      resetAll.disabled = !changed().length;
    },
  };
}

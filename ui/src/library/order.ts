import type { Query, Sort } from "./rows.ts";

type Order = Pick<Query, "sort" | "descending">;

const SORTS: Record<Sort, true> = { name: true, added: true, read: true, size: true };
/** Browsers keep a cookie no longer than 400 days. It is stored again at each visit. */
const SECONDS = 400 * 24 * 60 * 60;

/** The order that this browser or window used last. */
export function orderIn(cookies: string): Partial<Order> {
  const [, sort, way] = /(?:^|; )comieye-order=(\w+)-(up|down)(?:;|$)/.exec(cookies) ?? [];
  return sort && Object.hasOwn(SORTS, sort) ? { sort: sort as Sort, descending: way === "down" } : {};
}

/** A cookie, because the port of the desktop window changes, and `localStorage` belongs to one port. */
export function storeOrder({ sort, descending }: Order) {
  document.cookie = `comieye-order=${sort}-${descending ? "down" : "up"}; path=/; max-age=${SECONDS}; samesite=strict`;
}

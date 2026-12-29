import { cookieIn, storeCookie } from "../cookie.ts";
import type { Query, Sort } from "./rows.ts";

type Order = Pick<Query, "sort" | "descending">;

const SORTS: Record<Sort, true> = { name: true, added: true, read: true, size: true };

/** The order that this browser or window used last. */
export function orderIn(cookies: string): Partial<Order> {
  const [, sort, way] = /^(\w+)-(up|down)$/.exec(cookieIn(cookies, "order") ?? "") ?? [];
  return sort && Object.hasOwn(SORTS, sort) ? { sort: sort as Sort, descending: way === "down" } : {};
}

/** Called at each visit, so that the cookie does not run out. */
export const storeOrder = ({ sort, descending }: Order) => storeCookie("order", `${sort}-${descending ? "down" : "up"}`);

import { answer, t } from "./i18n.ts";
import type { Keys } from "./reader/keys.ts";

export type Fit = "width" | "height" | "both" | "original";

export interface Placed { page: number; x: number; y: number; w: number; h: number; error?: string }
/** `reduced` pages were made smaller for a slow network. */
export interface Header { unit: number; w: number; h: number; reduced?: boolean; pages: Placed[] }

/** The values that apply to one book, named as in the settings file. */
export interface BookSettings {
  enhance: {
    enabled: boolean; auto_level: boolean; target_white: number; target_black: number; page_adapt: number;
    color_pages: boolean; gamma: number; brightness: number; contrast: number; saturation: number; sharpness: number;
  };
  view: { fit: Fit; allow_upscale: boolean; spread: boolean; direction: "rtl" | "ltr"; shift: boolean };
  reading: { open_at: "resume" | "start"; pages_per_second: number; prepared_mb: number };
}
/** `own` holds the values set for this book only, by name, such as `view.fit`. */
export interface Applied { settings: BookSettings; own: Record<string, unknown> }
export interface Session { id: number; started_at: number }
export interface Opened extends Applied { id: number; title: string; pages: number; start: number; session: Session; keys: Keys }

export interface Totals { active_ms: number; pages_read: number; books_finished: number }
export interface BookHistory {
  finished: number;
  sessions: { started_at: number; active_ms: number; pages_read: number; finished: boolean }[];
}
export interface RecentBook { id: number; title: string; page: number; pages: number; read_at: number; finished: number }

/** Sets a value for one book. `undefined` goes back to the global value. */
export function setForBook(id: number, key: string, value: unknown): Promise<Applied> {
  const path = `/books/${id}/settings/${key}`;
  return value === undefined ? send("DELETE", path) : send("PUT", path, value);
}

export class ApiError extends Error {}

async function call(path: string, init?: RequestInit): Promise<Response> {
  const r = await fetch(`/api${path}`, init).catch((e: Error) => {
    // Browsers have their own words for this, in English.
    throw e instanceof TypeError ? new TypeError(t("comieye does not answer.")) : e;
  });
  if (r.ok) return r;
  // The login has ended. The page now shows the form for it, so nobody needs an answer or tries again.
  if (r.status === 401) {
    location.reload();
    return new Promise(() => {});
  }
  const message = await r.json().then((b: { error?: string }) => b.error, () => undefined);
  throw new ApiError(message === undefined ? t("The request failed ({status})", { status: r.status }) : answer(message));
}

export async function get<T>(path: string, signal?: AbortSignal): Promise<T> {
  return (await call(path, signal ? { signal } : {})).json() as Promise<T>;
}

export async function send<T>(method: "POST" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
  // What was changed last is also stored when the page closes at once.
  const init: RequestInit = { method, keepalive: true };
  if (body !== undefined) {
    init.body = JSON.stringify(body);
    init.headers = { "content-type": "application/json" };
  }
  const r = await call(path, init);
  return (r.headers.get("content-type")?.includes("json") ? r.json() : undefined) as Promise<T>;
}

export async function stream(path: string, signal: AbortSignal): Promise<ReadableStream<Uint8Array>> {
  return (await call(path, { signal })).body!;
}

export type Fit = "width" | "height" | "both" | "original";

export interface Placed { page: number; x: number; y: number; w: number; h: number; error?: string }
export interface Header { unit: number; w: number; h: number; pages: Placed[] }
export interface Opened { id: number; title: string; pages: number }

export class ApiError extends Error {}

async function call(path: string, init?: RequestInit): Promise<Response> {
  const r = await fetch(`/api${path}`, init);
  if (r.ok) return r;
  const message = await r.json().then((b: { error?: string }) => b.error, () => undefined);
  throw new ApiError(message ?? `The request failed (${r.status})`);
}

export async function get<T>(path: string, signal?: AbortSignal): Promise<T> {
  return (await call(path, signal ? { signal } : {})).json() as Promise<T>;
}

export async function send<T>(method: "POST" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
  const init: RequestInit = { method };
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

/** Browsers keep a cookie no longer than 400 days. */
const SECONDS = 400 * 24 * 60 * 60;

export const cookieIn = (cookies: string, name: string) => new RegExp(`(?:^|; )comieye-${name}=([^;]*)`).exec(cookies)?.[1];

/**
 * Keeps a choice of this browser or window. An empty one is removed.
 * A cookie, because the port of the desktop window changes, and `localStorage` belongs to one port.
 */
export function storeCookie(name: string, value: string) {
  document.cookie = `comieye-${name}=${value}; path=/; max-age=${value ? SECONDS : 0}; samesite=strict`;
}

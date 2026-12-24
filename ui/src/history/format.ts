import { locale, t } from "../i18n.ts";

export function duration(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return t("under 1 min");
  return minutes < 60 ? t("{m} min", { m: minutes }) : t("{h} h {m} min", { h: Math.floor(minutes / 60), m: minutes % 60 });
}

export const dateTime = (ms: number) => new Date(ms).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });

/** The start of each month from the one with `first` to the one after `now`, in local time. */
export function monthStarts(first: number, now: number): number[] {
  const d = new Date(first), starts: number[] = [];
  // Ends at once for a time that is no date.
  for (let i = 0; i === 0 || starts.at(-1)! <= now; i++) starts.push(+new Date(d.getFullYear(), d.getMonth() + i, 1));
  return starts;
}

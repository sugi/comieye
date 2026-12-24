export function duration(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "under 1 min";
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

export const dateTime = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** The start of each month from the one with `first` to the one after `now`, in local time. */
export function monthStarts(first: number, now: number): number[] {
  const d = new Date(first), starts: number[] = [];
  // Ends at once for a time that is no date.
  for (let i = 0; i === 0 || starts.at(-1)! <= now; i++) starts.push(+new Date(d.getFullYear(), d.getMonth() + i, 1));
  return starts;
}

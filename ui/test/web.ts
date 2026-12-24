import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { connect, createServer, type AddressInfo, type Socket } from "node:net";
import { networkInterfaces, tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import type { Page } from "@playwright/test";
import { program, testBook, watch } from "./app.ts";

export const PASSWORD = "correct horse";

/** Address of this computer in its network. Browsers allow more on 127.0.0.1, so it would hide mistakes. */
export function ownAddress() {
  const found = Object.values(networkInterfaces()).flat().find((a) => a && !a.internal && a.family === "IPv4");
  if (!found) throw new Error("this computer has no network address");
  return found.address;
}

export interface Served { process: ChildProcess; url: string; data: string }

/** A data folder with a password and a library of copied test books. */
export function library(books: Record<string, string>, settings = "") {
  const data = mkdtempSync(join(tmpdir(), "comieye-web-")), root = join(data, "books");
  mkdirSync(root);
  for (const [name, from] of Object.entries(books)) cpSync(testBook(from), join(root, name));
  writeFileSync(join(data, "settings.toml"), `[library]\nroots = [${JSON.stringify(root)}]\n${settings}`);
  setPassword(data, PASSWORD);
  return data;
}

export function setPassword(data: string, password: string) {
  execFileSync(program, ["password"], { input: `${password}\n`, env: { ...process.env, COMIEYE_DATA: data } });
}

/** Starts `comieye serve` on a free port and waits until it prints its address. */
export async function serve(data: string, { host = ownAddress(), idle = 600 } = {}): Promise<Served> {
  const args = ["serve", "--address", `${host}:0`, "--idle-exit-seconds", String(idle)];
  // The trash is in here too, as in `startProgram`.
  const env = { ...process.env, COMIEYE_DATA: data, XDG_DATA_HOME: join(data, "share") };
  const child = spawn(program, args, { stdio: ["ignore", "pipe", "inherit"], env });
  const line = await new Promise<string>((ok, ng) => {
    const lines = createInterface({ input: child.stdout! });
    lines.once("line", ok);
    lines.once("close", () => ng(new Error("comieye ended early")));
  });
  return { process: child, url: line.match(/http:\S+/)![0], data };
}

export async function logIn(page: Page, { url }: { url: string }, password = PASSWORD) {
  await watch(page);
  await page.goto(url);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Log in" }).click();
}

export async function limitNetwork(page: Page, mbit: number) {
  const cdp = await page.context().newCDPSession(page);
  const speed = mbit * 1e6 / 8;
  await cdp.send("Network.emulateNetworkConditions", { offline: false, latency: 10, downloadThroughput: speed, uploadThroughput: speed });
}

/** Another address for the program, with a connection that can be cut. */
export async function throughWire({ url }: { url: string }) {
  const { hostname, port } = new URL(url), open = new Set<Socket>();
  let isCut = false;
  const server = createServer((from) => {
    if (isCut) return void from.destroy();
    const to = connect(Number(port), hostname);
    from.pipe(to).pipe(from);
    for (const s of [from, to]) {
      open.add(s);
      s.on("error", () => {});
      s.on("close", () => { open.delete(s); from.destroy(); to.destroy(); });
    }
  });
  await new Promise<void>((ok) => server.listen(0, hostname, ok));
  const cut = (now: boolean) => { isCut = now; if (now) for (const s of open) s.destroy(); };
  return { url: url.replace(port, String((server.address() as AddressInfo).port)), cut, close: () => { cut(true); server.close(); } };
}

type Point = [number, number];

/** One finger, or several, that move in a straight line. Points are parts of the window from 0 to 1. */
export async function drag(page: Page, ...fingers: { from: Point; to: Point }[]) {
  const cdp = await page.context().newCDPSession(page), { width, height } = page.viewportSize()!, STEPS = 8;
  const points = (i: number) => fingers.map(({ from, to }, id) => ({ id,
    x: (from[0] + (to[0] - from[0]) * i / STEPS) * width, y: (from[1] + (to[1] - from[1]) * i / STEPS) * height }));
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: points(0) });
  for (let i = 1; i <= STEPS; i++) await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: points(i) });
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await cdp.detach();
}

export const tap = (page: Page, x: number, y = 0.5) => {
  const { width, height } = page.viewportSize()!;
  return page.touchscreen.tap(x * width, y * height);
};

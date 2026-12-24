import { cpSync, mkdirSync, rmSync } from "node:fs";
import { build } from "esbuild";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist");
cpSync("src/index.html", "dist/index.html");
await build({
  entryPoints: ["src/main.ts", "src/style.css", "src/reader/decode-worker.ts"],
  bundle: true, outdir: "dist", outbase: "src", target: "chrome140", minify: true, sourcemap: "linked", logLevel: "warning",
});

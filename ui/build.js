import { cpSync, mkdirSync, rmSync } from "node:fs";
import { build } from "esbuild";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist");
cpSync("src/index.html", "dist/index.html");
cpSync("src/login/login.html", "dist/login/login.html");
await build({
  entryPoints: ["src/main.ts", "src/style.css", "src/reader/decode-worker.ts",
    "src/login/login.ts", "src/login/login.css"],
  bundle: true, outdir: "dist", outbase: "src", target: ["chrome140", "safari17"], minify: true, sourcemap: "linked", logLevel: "warning",
});

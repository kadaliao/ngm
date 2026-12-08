// Builds crates/ngm/src/script/runtime.js (the bundle ngm embeds) and
// react-exports.txt (the names the "react" module re-exports).
//
//   npm install && npm run build

import { build } from "esbuild";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const out = new URL("../crates/ngm/src/script/", import.meta.url);

await build({
  entryPoints: [new URL("src/index.js", import.meta.url).pathname],
  bundle: true,
  format: "esm",
  target: "es2022",
  minify: true,
  legalComments: "inline",
  define: { "process.env.NODE_ENV": '"production"' },
  outfile: new URL("runtime.js", out).pathname,
  logLevel: "warning",
});

process.env.NODE_ENV = "production";
const React = createRequire(import.meta.url)("react");
const names = Object.keys(React).filter((n) => n !== "default" && /^[A-Za-z_$][\w$]*$/.test(n)).sort();
writeFileSync(new URL("react-exports.txt", out), names.join("\n") + "\n");
console.log(`runtime.js built; react exports ${names.length} names`);

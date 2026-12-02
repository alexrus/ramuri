// Copies fixtures recorded on branch demo-mode (scripts/demo/record.sh) into the web demo,
// replacing any real home folder with /Users/demo/ (e.g. the detected claude CLI path).
//
//   node scripts/site/import-fixtures.mjs /Users/Shared/RamuriDemo/web-fixtures.json
import { readFileSync, writeFileSync } from "node:fs";

const src = process.argv[2];
if (!src) {
  console.error("usage: import-fixtures.mjs <recorded.json>");
  process.exit(1);
}
const text = readFileSync(src, "utf8").replace(/\/Users\/(?!Shared\/)[^/"]+\//g, "/Users/demo/");
const out = new URL("../../web-demo/fixtures.json", import.meta.url);
writeFileSync(out, JSON.stringify(JSON.parse(text)) + "\n");
console.log(`wrote ${out.pathname} (${text.length} bytes)`);

import fs, { readFileSync } from "node:fs";

console.log(fs.readdirSync("cycle"));
console.log(readFileSync("throws-early.ts", "utf8").trim());
console.log(readFileSync("throws-early.ts").length, String(readFileSync("throws-early.ts")).length);

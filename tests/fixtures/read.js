import fs, { readFileSync } from "node:fs";

console.log(fs.readdirSync("cycle"));
console.log(readFileSync("throws-early.js", "utf8").trim());
console.log(readFileSync("throws-early.js").length, String(readFileSync("throws-early.js")).length);

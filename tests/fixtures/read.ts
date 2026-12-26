import { readDirectory, readTextFile } from "zut:fs";

console.log(await readDirectory("cycle"));
console.log((await readTextFile("throws-early.ts")).trim());

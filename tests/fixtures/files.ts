import * as fs from "node:fs";
import { normalize, resolve } from "node:path";

// Runs in an empty directory.
const code = (action: () => unknown) => {
  try {
    return action();
  } catch (error) {
    return error.code;
  }
};

fs.mkdirSync("a/b", { recursive: true });
fs.writeFileSync("a/one.txt", "\u00e7a \u{1f389}");
fs.appendFileSync("a/one.txt", new Uint8Array([0, 255]));
console.log([...fs.readFileSync("a/one.txt")]);

fs.copyFileSync("a/one.txt", "a/two.txt");
fs.renameSync("a/two.txt", "a/three.txt");
fs.symlinkSync("one.txt", "a/link.txt");
fs.chmodSync("a/three.txt", 0o600);
fs.utimesSync("a/three.txt", 10, new Date(20_000));
console.log(fs.readdirSync("a"));

const { mode, atimeMs, mtimeMs, size } = fs.statSync("a/three.txt");
console.log((mode & 0o777).toString(8), atimeMs, mtimeMs, size);
console.log(fs.statSync("a").isDirectory(), fs.statSync("a/link.txt").isFile());
console.log(fs.lstatSync("a/link.txt").isSymbolicLink());

console.log(code(() => fs.readFileSync("nope")), code(() => fs.mkdirSync("a")));
console.log(code(() => fs.writeFileSync("a", "")), code(() => fs.rmSync("a")));
fs.rmSync("a", { recursive: true });
console.log(fs.readdirSync("."));

console.log(normalize("a//b/../c/"), resolve("/a", "b", "../c"), resolve("x") === `${process.cwd()}/x`);

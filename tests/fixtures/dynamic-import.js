console.log("before");
const [first, again] = await Promise.all([import("./lazy.js"), import("./lazy.js")]);
console.log(first.name, first === again);

const problems = ["./nowhere.js", "./throws-early.js", "./missing-export.js", "node:nope"];
for (const path of problems) {
  await import(path).catch((error) => console.log(path, error instanceof Error));
}
console.log("after");

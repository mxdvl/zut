console.log("before");
const [first, again] = await Promise.all([import("./lazy.ts"), import("./lazy.ts")]);
console.log(first.name, first === again);

const problems = ["./nowhere.ts", "./throws-early.ts", "./missing-export.ts", "node:nope"];
for (const path of problems) {
  await import(path).catch((error) => console.log(path, error instanceof Error));
}
console.log("after");

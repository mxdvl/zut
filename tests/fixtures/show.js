class Point { constructor(x, y) { Object.assign(this, { x, y }); } }
const loop = { name: "loop" };
loop.self = loop;
console.log("text", 1, 2n, null, undefined, [1, "two"], new Point(1, 2), new Map([["k", new Set([1])]]));
console.log(loop, {}, () => 1, Symbol("s"), new Error("shown"), Object.create(null));

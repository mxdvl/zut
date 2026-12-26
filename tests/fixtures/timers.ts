setTimeout(() => console.log("later"), 20);
setTimeout(() => console.log("a"), 0);
setTimeout((name: string) => console.log(name), 0, "b");
const cancelled = setTimeout(() => console.log("never"), 5);
clearTimeout(cancelled);
Promise.resolve().then(() => console.log("microtask"));
console.log("now");

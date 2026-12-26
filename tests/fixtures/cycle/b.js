import { name } from "./a.js";

// `a.js` hasn't run yet, but its functions already exist. The await is here to
// check that a cycle with top-level await doesn't deadlock.
await new Promise((resolve) => setTimeout(resolve, 5));
export const greeting = `hello ${name()}`;
console.log("b runs first");

import fallback, { count, increment, tag, self } from "./all.js";
import * as all from "./all.js";
import Named from "./named.js";
import answer from "./answer.js";

increment();
console.log("live", count, all.count);
console.log("shorthand", { count });
console.log("default", fallback(), new Named().hi, answer);
console.log("this", self());
console.log("tag", tag`a${1}b`);
console.log("names", Object.keys(all));
{
  const count = "shadowed";
  console.log(count);
}
console.log("meta", import.meta.main, import.meta.url.endsWith("/exports/main.js"));

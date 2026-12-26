import fallback, { count, increment, type Shape, Colour, tag, self } from "./all.ts";
import * as all from "./all.ts";
import Named from "./named.ts";
import answer from "./answer.ts";

const shape: Shape = { sides: 3 };
increment();
console.log("live", count, all.count);
console.log("shorthand", { count });
console.log("default", fallback(), new Named().hi, answer);
console.log("enum", Colour.Green, shape);
console.log("this", self());
console.log("tag", tag`a${1}b`);
console.log("names", Object.keys(all));
{
  const count = "shadowed";
  console.log(count);
}
console.log("meta", import.meta.main, import.meta.url.endsWith("/exports/main.ts"));

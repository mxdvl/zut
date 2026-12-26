import {
  count,
  increment,
} from "./exports/counter.js";

const inner = ({ fail }) => {
  if (fail) throw new TypeError("oh no");
  return count;
};

console.log(inner({ fail: true }), increment);

import { odd } from "./tail-calls-odd.js";

export const even = (n) => (n === 0 ? true : odd(n - 1));

console.log(even(10_000_000));

import { odd } from "./tail-calls-odd.ts";

export const even = (n: number): boolean => (n === 0 ? true : odd(n - 1));

console.log(even(10_000_000));

import { even } from "./tail-calls.ts";

export const odd = (n: number): boolean => (n === 0 ? false : even(n - 1));

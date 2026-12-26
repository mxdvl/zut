import { even } from "./tail-calls.js";

export const odd = (n) => (n === 0 ? false : even(n - 1));

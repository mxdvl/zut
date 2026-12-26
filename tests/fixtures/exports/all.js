export * from "./counter.js";
export { default } from "./anonymous.js";
import { count } from "./counter.js";
export { count as total };
export const [one, { two }] = [1, { two: 2 }];
export const tag = (parts, ...values) => parts.join("|") + values;
export function self() { return this; }

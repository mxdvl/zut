export * from "./counter.ts";
export { default } from "./anonymous.ts";
import { count } from "./counter.ts";
export { count as total };
export type Shape = { sides: number };
export enum Colour { Red, Green }
export const [one, { two }] = [1, { two: 2 }];
export const tag = (parts: TemplateStringsArray, ...values: number[]) => parts.join("|") + values;
export function self(this: unknown) { return this; }

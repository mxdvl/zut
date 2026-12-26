import { greeting } from "./b.ts";

export function name() {
  return "zut";
}

export const hello = () => `${greeting}!`;
console.log("a runs second");

import { greeting } from "./b.js";

export function name() {
  return "zut";
}

export const hello = () => `${greeting}!`;
console.log("a runs second");

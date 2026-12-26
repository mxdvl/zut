import process, { env } from "node:process";

console.log(env.ZUT_TEST, "ZUT_NOTHING" in env);
process.env.ZUT_TEST = "changed";
console.log(env.ZUT_TEST);

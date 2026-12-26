// `gleam test` can only start Node, Deno or Bun, so this starts the tests instead.
import { main } from "./build/dev/javascript/app/app_test.mjs";

await main();

// Gleam compiles `main` but doesn't call it, so this file does.
import { main } from "./build/dev/javascript/app/app.mjs";

await main();

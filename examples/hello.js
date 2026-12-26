import { writeFileSync } from "node:fs";

const path = "hello.txt";

writeFileSync(path, "Hello from Zut\n");
console.log(`wrote ${path}`);

import { writeFileSync } from "node:fs";

const path: string = "hello.txt";

writeFileSync(path, "Hello from Zut\n");
console.log(`wrote ${path}`);

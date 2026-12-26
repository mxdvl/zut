import { writeTextFile } from "zut:fs";

const path: string = "hello.txt";

await writeTextFile(path, "Hello from zut\n");
console.log(`wrote ${path}`);

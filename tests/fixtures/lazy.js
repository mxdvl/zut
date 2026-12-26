console.log("lazy runs once");
await new Promise((resolve) => setTimeout(resolve, 5));
export const name = "lazy";

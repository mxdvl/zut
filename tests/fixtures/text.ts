const bytes = new TextEncoder().encode("ça 🎉");
console.log(bytes.length, new TextDecoder().decode(bytes));
console.log(btoa("zut"), atob("enV0"));
process.stdout.write("no newline, ");
process.stdout.write("then exit\n");
process.exit(3);

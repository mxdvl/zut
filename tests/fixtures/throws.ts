interface Lines {
  that: "disappear";
}

const inner = (options: { fail: boolean }): number => {
  if (options.fail) throw new TypeError("oh no");
  return 1;
};

console.log(inner({ fail: true }) + 1);

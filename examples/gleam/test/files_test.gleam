import simplifile

const path = "build/files_test.txt"

pub fn write_and_read_test() {
  assert simplifile.write(to: path, contents: "zut, ça marche 🎉") == Ok(Nil)
  assert simplifile.read(from: path) == Ok("zut, ça marche 🎉")
  assert simplifile.delete(path) == Ok(Nil)
}

pub fn missing_file_test() {
  assert simplifile.read(from: "build/nowhere.txt") == Error(simplifile.Enoent)
}

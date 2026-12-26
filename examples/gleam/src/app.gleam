import gleam/dict
import gleam/int
import gleam/io
import gleam/javascript/promise
import gleam/list
import gleam/string

pub fn main() {
  [1, 2, 3, 4, 5]
  |> list.map(int.multiply(_, 2))
  |> list.map(int.to_string)
  |> string.join(", ")
  |> io.println

  dict.from_list([#("zut", 1), #("avril", 2)]) |> string.inspect |> io.println
  is_even(10_000_000) |> string.inspect |> io.println

  use text <- promise.map(promise.resolve("from a promise"))
  io.println(string.uppercase(text))
}

pub fn is_even(n: Int) -> Bool {
  case n {
    0 -> True
    _ -> is_odd(n - 1)
  }
}

fn is_odd(n: Int) -> Bool {
  case n {
    0 -> False
    _ -> is_even(n - 1)
  }
}

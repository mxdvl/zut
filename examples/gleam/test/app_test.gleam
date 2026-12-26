import app
import gleeunit

pub fn main() {
  gleeunit.main()
}

pub fn recursion_does_not_overflow_test() {
  assert app.is_even(10_000_000)
}

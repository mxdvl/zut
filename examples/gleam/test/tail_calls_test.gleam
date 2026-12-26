//! Each of these overflows the stack in Node and Deno.

import gleam/result

const depth = 1_000_000

pub fn mutual_recursion_test() {
  assert ping(depth) == "done"
}

fn ping(n: Int) -> String {
  case n {
    0 -> "done"
    _ -> pong(n - 1)
  }
}

fn pong(n: Int) -> String {
  case n {
    0 -> "done"
    _ -> ping(n - 1)
  }
}

pub fn continuation_test() {
  assert count(depth, fn(total) { total }) == depth
}

fn count(n: Int, continue: fn(Int) -> Int) -> Int {
  case n {
    0 -> continue(0)
    _ -> count(n - 1, fn(total) { continue(total + 1) })
  }
}

pub fn use_test() {
  assert try_down(depth) == Ok("done")
}

fn try_down(n: Int) -> Result(String, Nil) {
  use next <- result.try(Ok(n - 1))
  case next {
    0 -> Ok("done")
    _ -> try_down(next)
  }
}

pub fn pipe_test() {
  assert pipe_ping(depth) == "done"
}

fn pipe_ping(n: Int) -> String {
  case n {
    0 -> "done"
    _ -> n - 1 |> pipe_pong
  }
}

fn pipe_pong(n: Int) -> String {
  n |> pipe_ping
}

type Machine {
  Machine(step: fn(Machine, Int) -> String)
}

pub fn function_in_a_record_test() {
  let machine = Machine(step: run)
  assert machine.step(machine, depth) == "done"
}

fn run(machine: Machine, n: Int) -> String {
  case n {
    0 -> "done"
    _ -> machine.step(machine, n - 1)
  }
}

pub fn block_and_guard_test() {
  assert block_ping(depth) == "done"
}

fn block_ping(n: Int) -> String {
  let next = {
    let one = 1
    n - one
  }
  case next {
    _ if next < 0 -> "done"
    _ -> {
      let after = next
      block_pong(after)
    }
  }
}

fn block_pong(n: Int) -> String {
  block_ping(n)
}

pub fn boolean_operator_test() {
  assert is_even(depth)
}

fn is_even(n: Int) -> Bool {
  n == 0 || is_odd(n - 1)
}

fn is_odd(n: Int) -> Bool {
  n != 0 && is_even(n - 1)
}

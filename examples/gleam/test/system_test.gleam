//! `mise run gleam` starts these with two arguments: hello --loud

import argv
import envoy

pub fn arguments_test() {
  assert argv.load().arguments == ["hello", "--loud"]
}

pub fn environment_test() {
  let assert Ok(_) = envoy.get("PATH")
  assert envoy.get("ZUT_NOTHING") == Error(Nil)

  envoy.set("ZUT_TEST", "set")
  assert envoy.get("ZUT_TEST") == Ok("set")
}

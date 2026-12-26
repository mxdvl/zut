#!/usr/bin/env zut
import { tag, self as run } from "./exports/all.js"
const seen = []
import {
  increment,
  count
} from "./exports/counter.js"
const see = value => seen.push(value)
let last = see
increment()
last = count
run()
last = count
tag`a`
if (last) increment()
else increment()
switch (last) {
  case 1:
    last = count
    increment()
}
class Box {
  static {
    last = count
    increment()
  }
}
const list = [see]
export { list as default }
;(0, see)("still separate")
list
export * from "./exports/counter.js"
;[1].forEach(see)
const nested = () => {
  see(last)
  run()
}
nested()
console.log(count, last, seen)

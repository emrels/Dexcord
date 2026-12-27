;; The one call of the standard library that src/wasi.rs cannot answer from
;; inside: it seeds hash tables, and there is nothing random to give them.
(module
  (import "env" "memory" (memory 0))
  (func (export "random_get") (param i32 i32) (result i32)
    i32.const 0))

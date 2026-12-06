# scribe-math

Compiled mathematical expressions for Scribe (Rust side).

Pure domain crate — no Tauri / DOM. The FE module `@/lib/math` calls
`evaluate_math_expression` / `compile_math_expression` when Tauri is up, and
falls back to math.js (`src/lib/editor/math-js.ts`) for sync TipTap renders and
browser/unit-test contexts.

## Features

- **Compile once, evaluate many** — `compile` → `CompiledExpr::evaluate(scope)`
- Arithmetic, powers, parentheses, multi-line scripts / assignments
- Builtins: `sin`, `cos`, `tan`, `sqrt`, `log`, `ln`, `abs`, `exp`, `floor`, `ceil`, …
- Constants: `pi`, `e`
- Units (length): `mm`, `cm`, `m`, `km`, `in`, `ft`
- Matrices: nested lists + `det`
- Rationals: `fraction(a, b)`
- Aggregates: `sum(1:10)`, `mean([...])`
- Numeric `integrate` (Simpson), matching the FE helper
- Symbolic subset: `derivative(...)`, `simplify(...)`

## API

```rust
use scribe_math::{compile, evaluate, CompiledExpr};

let result = evaluate("2 + 3 * 4");
assert!(result.ok);

let expr = compile("x^2 + 1").unwrap();
let mut scope = scribe_math::Scope::new();
scope.set("x", 3.0);
assert_eq!(expr.evaluate(&mut scope).unwrap().to_string(), "10");
```

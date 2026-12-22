# Argon audit: placeholders and unconnected syntax

This audit asked a simple question: is anything in Argon promised but not actually wired up? It looked for leftover placeholders, and for syntax that the parser accepts but the rest of the pipeline quietly ignores. Here is what we did, what we found, and what is still on the list.

## How the audit was done

- **Searching for loose ends.** We searched the sources for `TODO`, `FIXME`, `unimplemented!`, `todo!`, placeholder text, `#[allow(...)]` attributes and compiler warnings. We found none, apart from a few misleading lines in the README, which are covered below.
- **Cross-checking every piece.** We compared every token, syntax tree node (expressions, statements, patterns and operators) and instruction against the pipeline stages that have to handle it: the lexer, parser, compiler, interpreter, linker and VM. **Every variant is connected.** Nothing is parsed and then dropped.
- **Testing by example.** We ran about 40 syntax probes on both backends and compared the results. The backends agreed everywhere.

## What we found and fixed

| What we found | How we fixed it |
|---|---|
| Functions couldn't use variables from the code around them. "Closures" were a documented placeholder, because `Closure::captured` was always empty. | Closures now work on both backends, using cells, ten new instructions and bytecode version 11. See "Functions and closures" in [LEARN.md](LEARN.md#8-functions-and-closures). |
| `struct B { v: Any }` rejected every value with "expects a value of type Any, found Int", because `assignability` had no rule for an `Any` target. | We added the missing rule. |
| A function stored in a struct field couldn't be called, because `s.cb()` was treated as an unknown array method. | `value.field(args)` now calls the field, on both backends and with identical errors. |
| `Point[]` and `T[]` were rejected with a message about "arrays of functions". | The message now says what is actually unsupported. |
| The README claimed that structs, maps, foreach loops and imports were "not yet implemented", and it described closures as "closure-ready" placeholders. | The README was rewritten and CHANGES was updated. |

## Left as designed

- `import a, b` is rejected on purpose, with a help message explaining why ("one import per module"). Use `from m import a, b` instead. We checked that the message is clear.

## Added after the audit

The audit suggested a few features, and they have all been added since:

| Feature | How it looks | Notes |
|---|---|---|
| String interpolation | `f"Hello {name}, {a + b}"` | Use `{{` and `}}` for literal braces. The `f` prefix keeps existing strings unchanged. |
| `if` as a value | `if c { a } else { b }` | Both branches are required, and `else if` chains work. |
| Slices | `a[1..3]`, `a[1..<3]`, `a[2..]`, `a[..1]` | Work on arrays and Strings, and negative bounds count from the end. Negative *indexes* already worked. |
| Null default and null-safe access | `a ?? b`, `a?.name`, `a?.method()` | `a` is evaluated once, and `b` only when it is needed. |
| Methods | `impl Name { fn m(self) { } }` | For structs and enums, with generic impls, cross-module use, and both static and dynamic dispatch. |
| Generic arrays | `fn f of T(items: T[]) -> T` | `T[]` fields of generic structs work too. |
| The `gc` module | `from gc import collect, freed, ...` | VM only. The interpreter reports that it is disabled. |

## Still not implemented

- Typed arrays of structs, nested typed arrays (`Int[][]`) and `Fn[]`. Use `Any[]` for these.
- A `?:` ternary (use `if c { a } else { b }`), implicit `String + Int`, and destructuring struct patterns in `switch`.
- User methods named `push`, `pop`, `remove`, `clear` or `contains` are only reachable through typed receivers, meaning a variable or expression whose struct type is known. On an `Any` receiver, the built-in name wins.

## Known limits of the new code

- The syntax-tree interpreter keeps one function record for every closure it creates, because it is the reference and test backend. A program that creates millions of closures will therefore use more and more memory there. The VM frees closures normally.
- The cycle collector covers the VM only, and the interpreter does not collect.

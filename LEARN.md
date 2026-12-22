# Learning Argon

Welcome! This guide walks you through the Argon language from your first program to its more advanced features. If you only want to know what Argon is and how to install it, the [README](README.md) is the place to start. Everything about writing Argon code lives here.

You don't need to read this from top to bottom. Each section stands on its own, so feel free to jump to whatever you're curious about:

1. [Your first program](#1-your-first-program)
2. [Types, inference and null](#2-types-inference-and-null)
3. [Loops, counters and handy built-ins](#3-loops-counters-and-handy-built-ins)
4. [Strings, `if` as a value, slices, `??` and `?.`](#4-strings-if-as-a-value-slices--and-)
5. [Output and input](#5-output-and-input)
6. [Arrays](#6-arrays)
7. [Maps](#7-maps)
8. [Functions and closures](#8-functions-and-closures)
9. [Structs, enums, generics and `defer`](#9-structs-enums-generics-and-defer)
10. [Methods with `impl`](#10-methods-with-impl)
11. [The unified `switch`](#11-the-unified-switch)
12. [Handling errors](#12-handling-errors)
13. [Modules: `import` and `export`](#13-modules-import-and-export)
14. [Built-in modules](#14-built-in-modules)
15. [Async functions and tasks](#15-async-functions-and-tasks)
16. [Error reference](#16-error-reference)
17. [Under the hood](#17-under-the-hood)

Runnable examples for most of these topics live in the `examples/` folder. They are a good way to experiment as you read.

---

## 1. Your first program

Here is a small taste of Argon. It declares a few variables, prints something, and uses `if` and `while`.

```
let name: String = "Argon"      // static: type is fixed
let age: Int = 14
let temperature: Float = 36.5
let active: Bool = true

let data = 100                  // dynamic: type is inferred, but may change
data = "Hello"
data = true

outln("Hello", 1, true)         // prints: Hello 1 true   (newline appended)

if age >= 18 { outln("Adult") } else if age > 12 { outln("Teen") } else { outln("Child") }

let count = 0
while count < 5 {
    count = count + 1
    if count == 2 { continue }
    if count == 4 { break }
    outln(count)
}
```

A few things are worth knowing right away:

- Statements are separated by newlines, or simply by whitespace.
- `//` starts a comment that runs to the end of the line. Comments are dropped by the lexer, so they never become tokens, syntax tree nodes or bytecode. A `//` inside a string is just text, so `outln("https://example.com")` prints the whole address.
- `/* ... */` block comments also work, and they can be nested.
- Operators are listed here from tightest to loosest: unary `-` and `!`; then `*` `/` `%`; then `+` `-`; then `<` `>` `<=` `>=`; then `==` `!=`; then `&&`; and finally `||`. All binary operators group from the left, and parentheses group however you like.
- `&&` and `||` short-circuit, which means the right side only runs when it has to. The `+` operator also joins two Strings together.
- Every block creates a new scope. You may shadow a name in an inner block, but you may not declare the same name twice in the same scope.
- Variables must be given a value when you declare them. (The one exception is a declaration with no initializer, which holds `null`. You will see that in the next section.)

---

## 2. Types, inference and null

Argon lets you choose, variable by variable, whether you want the safety of a fixed type or the freedom of a flexible one.

### The types

| Type | What to know |
|---|---|
| `Int` | A 64-bit signed integer. Overflow is a runtime error, and `/` truncates toward zero. |
| `Float` | A 64-bit IEEE-754 number. It always prints with a decimal point (`2.0`). `Double` is another name for it. |
| `LongInt`, `Decimal`, `LongDecimal`, `LongFloat` | Big integers, exact decimals and extended-precision floats. See [Long numbers](#long-numbers). `LongDouble` is another name for `LongFloat`. |
| `String` | UTF-8 text. |
| `Bool` | `true` or `false`. |
| `Any` | A dynamically typed value. It may also hold null. |
| `T?` | Either a `T` or null, for the scalar types (`Int`, `Float`, `String`, `Bool` and the four long numbers). |
| `T[]` / `Any[]` | An array of `T` (`Int[]`, `Float[]`, `String[]`, `Bool[]`, `LongInt[]` and so on), or an unrestricted array. |
| `Fn` | Any function value. |
| `Null` | The type of `null`. You can't write it in an annotation, so use `T?` instead. |

### Static and dynamic declarations

- A **static declaration** such as `let x: Int = ...` fixes the type for good. If you assign something incompatible, the compiler stops you before anything runs, with a message like `error[Type]: cannot assign a value of type String to variable 'age' of type Int`. There is no silent Int-to-Float conversion in declarations, so `let f: Float = 1` is an error. Write `1.0` instead.
- A **dynamic declaration** (`let x = ...` or `let x: Any = ...`) can be reassigned with a value of any type.
- The type annotations you can write are `Int`, `Float` (or `Double`), `LongInt`, `Decimal`, `LongDecimal`, `LongFloat` (or `LongDouble`), `String`, `Bool`, `Any`, and the nullable form `T?` of every scalar type.

### Inference

The compiler follows the provable type of dynamic variables through straight-line code. So `let a = 10` followed by `a + "x"` is caught at compile time, and `a = "s"` updates what the compiler believes about `a`. After an `if` or `while` that assigns the variable, its type becomes unknown (`Any`), and the checks move to run time.

When the compiler can't be sure of a type, the VM checks at run time instead. If you store a value of unknown type into a statically typed variable, an `ASSERT_TYPE` instruction is emitted to double-check it.

### How operators treat types

- Arithmetic can mix `Int` and `Float`, and the result is a `Float`. The long number types have their own widening rules, described in [Long numbers](#long-numbers).
- Equality never fails. Values of different types are simply unequal, so `1 == 1.0` is `true` and `1 == "1"` is `false`.
- Ordering works on numbers and on strings.
- Conditions, and the operands of `&&`, `||` and `!`, must be `Bool`.

### Long numbers

Four more numeric types cover what `Int` and `Float` cannot. You write their literals with a suffix, directly after the number. The suffix letters are capitals.

| Type | Literal | What to know |
|---|---|---|
| `LongInt` | `123L` | A whole number of any size. `/` truncates toward zero and `%` keeps the sign of the left side, just like `Int`. |
| `Decimal` | `1.25D` | Exact base-10 arithmetic that keeps 34 significant digits (the precision of IEEE-754 decimal128, rounding half to even). So `0.1D + 0.2D` is exactly `0.3D`, and trailing zeros stay (`1.10D + 1.20D` prints `2.30`). |
| `LongDecimal` | `1.25LD` | Exact base-10 arithmetic with no limit on digits. `+`, `-` and `*` are exact, and `/` rounds to 100 significant digits. |
| `LongFloat` | `1.25LF` | Binary floating point with about 31 significant digits (two `Float`s working together). It prints at most 30 digits. |

`Double` is another name for `Float`, which is already a 64-bit IEEE-754 number, and `LongDouble` is another name for `LongFloat`. All six names also work in capitals (`LONGINT`, `LONGFLOAT`, `DECIMAL`, `LONGDECIMAL`, `DOUBLE`, `LONGDOUBLE`), so `fn total(items: DECIMAL[]) -> LONGDECIMAL` is valid.

```text
fn factorial(n: LongInt) -> LongInt {
    if n <= 1L { return 1L }
    return n * factorial(n - 1L)
}
outln(factorial(30L))                 // 265252859812191058636308480000000
outln(0.1D + 0.2D == 0.3D)            // true (with Float it would be false)
outln(1D / 3D)                        // 0.3333333333333333333333333333333333
outln(1LF / 3LF)                      // 0.333333333333333333333333333333
let prices: Decimal[] = [19.99D, 5.01D]
let maybe: LongInt? = null
```

- **Literals.** A suffix goes right after the digits (`1_000L`, `1e3D`, `15e-1LD`). `L` needs a whole number, so `1.5L` is an error. A `D` literal may hold at most 34 significant digits. Use `LD` for more.
- **Mixing types.** `Int` widens into every long type, `Float` widens into `LongFloat`, and `LongInt` with `Decimal` or `LongDecimal` gives a `LongDecimal` (a `Decimal` with a `LongDecimal` gives a `LongDecimal` too). The exact types (`LongInt`, `Decimal`, `LongDecimal`) can't be mixed with `Float` or `LongFloat` in arithmetic. That is an error that tells you which conversion to write, such as `longfloat(x)`, because a silent conversion would lose digits.
- **Comparing.** `==`, `!=` and the ordering operators always work between any numbers, and they compare the exact values. So `5L == 5` and `0.5 == 0.5D` are `true`, while `0.1 == 0.1D` is `false` (the `Float` 0.1 isn't exactly one tenth).
- **No implicit widening in declarations.** As with `Float`, `let x: LongInt = 5` is an error. Write `5L`.
- **Converting.** `longint(x)`, `decimal(x)`, `longdecimal(x)` and `longfloat(x)` take an `Int`, a `Float`, a `String` or another number (`double(x)` is `float(x)` and `longdouble(x)` is `longfloat(x)`). `longint` truncates toward zero. A `Float` becomes a decimal through its shortest text, so `decimal(0.1)` is `0.1`. `decimal` rounds to 34 digits. `int(x)` and `float(x)` accept long numbers too, and raise `InvalidConversion` when the value doesn't fit.
- **Built-in functions.** `abs`, `min`, `max` and `pow` keep the long type (`pow` needs an `Int` exponent, and a `LongInt` can't take a negative one). `floor`, `ceil` and `round` return an `Int` and `sqrt` returns a `Float`, as always. The `numeric` module (see [Built-in modules](#14-built-in-modules)) rounds to a number of places and does number theory.
- **Containers.** Long numbers work in typed arrays (`LongInt[]`), nullable types (`Decimal?`), map values, `switch` type patterns (`case LongInt as n`), default parameter values and `json.stringify`. They can't be map keys.
- **The `math` module** works on `Int` and `Float` only.

### Null

```
let input                 // no initializer: the variable holds null
outln(input)              // prints: null
input = "text"            // dynamic variables may leave null freely
let age: Int?             // nullable static type: Int or null
age = null                // ok
age = 5                   // ok
let n: Int                // error: null is not a valid Int (declare it as Int?)
let m: Int = null         // error
```

- `null` is a literal and a real runtime value of its own (type `Null`). It prints as `null`. A variable that was declared but holds null is not the same as an undefined variable: reading it is fine, while reading a name that was never declared is an error.
- Unannotated and `Any` variables are dynamic, so they may hold null freely. Among static types, only `T?` accepts null (`Int?`, `Float?`, `String?`, `Bool?`). A plain `T` never does, and `let x: T` without an initializer is a compile-time error. `Any?` is rejected because `Any` already accepts null.
- `T?` accepts `null` or a `T`. You can't assign a `T?` to a plain `T`, because Argon never unwraps silently. Storing an unknown-type (dynamic) value into a `T` or `T?` variable inserts a runtime `ASSERT_TYPE`.
- Operators check `T?` operands just as they check `T`. If the value turns out to be null, the VM raises `InvalidOperation` (or `TypeMismatch` for `!` and conditions). A literal `null` operand is rejected at compile time. The `==` and `!=` operators never fail: `null == null` is `true`, and null equals nothing else.

---

## 3. Loops, counters and handy built-ins

```
for (i in 1..5) { out(i) }              // 1 2 3 4 5   (`..` includes the end, `..<` excludes it)
for (i in 10..0 step -5) { }            // 10 5 0      (a negative step counts down; a wrong-way range is empty)
for (x in items) { }                    // every element; also every character of a String
for (i, x in items) { }                 // position and element
let n = 0
n++  n--  ++n  --n                      // statements, not expressions
n += 2  n -= 1  n *= 3  n /= 2  n %= 5  // also on elements: a[i] += 1
```

Some details that make loops easier to reason about:

- The loop variable is declared by the loop itself and is read-only. The bounds and the step are evaluated once, up front.
- `a[i] += x` evaluates `a` and `i` twice, so they may only contain variables, literals, `.length` and arithmetic.
- `n++`, `n--`, `++n` and `--n` are statements, not expressions.

### Literals

Argon accepts `0xFF`, `0b1010`, `0o17`, `1_000`, `1e3` and `-9223372036854775808`. The escapes `\'`, `\x41` and `\u{1F600}` work inside strings.

### Negative indexes

Negative indexes count from the end, so `a[-1]` and `s[-1]` give you the last element or character.

### Strings

Strings support `.length`, `s[i]` and these methods: `upper`, `lower`, `trim`, `contains`, `startsWith`, `endsWith`, `indexOf`, `substring`, `split`, `replace`, `repeat`, `reversed`, `chars` and `isEmpty`.

Writing `"text" + 5` appends the number's text. The String must be on the left, and the right side may be an Int, Float or Bool.

### Array methods

Besides the basics covered in [Arrays](#6-arrays), there are `insert`, `indexOf`, `reverse`, `sort`, `join`, `slice`, `first`, `last` and `isEmpty`.

### Built-in functions

These are always available. Any variable or function you declare with the same name shadows them.

`int`, `float`, `double`, `longint`, `longfloat`, `longdouble`, `decimal`, `longdecimal`, `str`, `tryInt`, `tryFloat`, `len`, `abs`, `min`, `max`, `pow`, `sqrt`, `floor`, `ceil`, `round`, `typeof`, `chr` and `ord`

There are also the strict parsers `parse_int(text)`, `parse_int(text, radix)`, `parse_float(text)`, `parse_bool(text)` and `parse_number(text)`, which are described in [Parsing text](#parsing-text). The usual way to read a number from the keyboard is `int(in())`.

---

## 4. Strings, `if` as a value, slices, `??` and `?.`

**Interpolation.** Put an `f` in front of a string and you can drop expressions straight into it: `f"Hello {name}, {a + b} items"`. Each expression is turned into text the same way `str` does it. Use `{{` and `}}` when you want literal braces. The expressions inside may contain strings and even nested `f"..."` strings. The `f` prefix is required, so existing strings that happen to contain braces are not affected. Interpolation is built on a hidden built-in (`#str`), so a function of your own named `str` can never change what an interpolation does.

**`if` as a value.** You can use `if` wherever an expression is expected: `let label = if score >= 50 { "pass" } else { "fail" }`. Both branches are required, and each one is a single expression. `else if` chains work, and only the branch that is chosen actually runs. The condition must be a `Bool`.

**Slices.** Write `a[1..3]`, `a[1..<3]`, `a[2..]`, `a[..1]` or `a[..<2]` on arrays and Strings. These use the same ranges as `for` loops, so `..` includes the end and `..<` excludes it. Negative bounds count from the end (`a[-2..]`, `a[0..-1]`). A slice is a brand-new array (typed arrays stay typed) or String, and a bound that is out of range raises an `IndexOutOfBounds` error. If you prefer a method, `a.slice(start, end)` and `s.substring(start, end)` are the half-open forms.

**`??` and `?.`.** The expression `a ?? b` gives you `a` unless it is null, in which case you get `b`, which is evaluated only then. Remember that `0`, `""` and `false` are real values, so they are not replaced. `target?.name` and `target?.method(args)` give null when `target` is null, and they evaluate `target` only once. The `??` operator binds as loosely as `||`, so use parentheses when you combine them.

---

## 5. Output and input

```
out("Enter anything: ")   // print, no newline
outln("Welcome!")         // print, then a newline
flush()                   // show pending output now (progress bars, countdowns)
out("a", 1, null)         // several values are separated by a space: a 1 null

let input
in(input)                 // statement: read a line into `input`
let answer = in(input)    // expression: yields the line (and also stores it in `input`)
outln(in())               // no target: just yields the line
```

- `out` and `outln` accept any values: strings, numbers, booleans and null. Output order is always preserved, and the VM flushes pending output before it waits for your input, so prompts show up before you start typing.
- `flush()` writes pending output right away. It takes no arguments and returns `null`. Like other built-in functions, it can be shadowed by a variable or function of your own named `flush`.
- `in(name)` reads one line from standard input, strips the trailing `\n` or `\r\n`, and stores it as a **String**. Input is never converted into numbers or booleans automatically: after `in(x)`, the test `x == 42` is `false`, and `x + 1` is an error. A statically typed target has to be able to hold a String (`String` or `String?`). Targets such as `Int` or `Bool` are compile errors.
- If you call `in(name)` for a name that hasn't been declared, Argon declares it for you as a dynamic variable in the current scope (starting out as null). That is why `let favorite = in(input)` works without a separate `let input`.
- When the input runs out, you get an `EndOfInput` runtime error at the offending `in(...)`. A last line with no trailing newline is still returned. Unreadable or non-UTF-8 input is an `Io` error. Any output produced before the error is kept.

---

## 6. Arrays

```
let numbers = [10, 20, 30]          // dynamic: any mix of values, including null
let mixed = [10, "Hello", true, null, 2.5]
let empty = []
let typed: Int[] = [10, 20, 30]     // typed: every element must be an Int
let none: String[] = []             // empty typed arrays are fine

outln(numbers[0])                   // zero-based indexing -> 10
numbers[1] = 200                    // in-place update
numbers.push(40)                    // append
let last = numbers.pop()            // remove + return the last element (null if empty)
outln(numbers.length)               // element count
numbers.remove(0)                   // remove at an index (returns the removed element)
outln(numbers.contains(30))         // membership, using language equality
numbers.clear()
let both = [1, 2] + [3, 4]          // new array: [1, 2, 3, 4]; neither input changes

let i = 0
while i < numbers.length {          // iteration is a plain while loop
    outln(numbers[i])
    i = i + 1
}
```

| Operation | Result |
|---|---|
| `a[i]` | Element `i`. The index must be a non-negative `Int` (negative indexes count from the end). |
| `a[i] = v` | Stores into the original array, so every alias sees the change. |
| `a.length` | An `Int`. |
| `a.push(v)` | Appends, and yields `null`. |
| `a.pop()` | Removes and yields the last element, or `null` when the array is empty. |
| `a.remove(i)` | Removes element `i`, shifts the rest down, and yields the removed element. |
| `a.clear()` | Empties the array, and yields `null`. |
| `a.contains(v)` | A `Bool`, using `==` semantics (`1` matches `1.0`, and arrays compare element by element). |
| `a + b` | A **new** array holding the elements of `a` and then `b`. |

### Good to know

- Arrays print as `[10, 20, 30]`. Strings inside arrays are quoted and escaped (`["John", "Alex"]`), nested arrays print recursively, and an array that contains itself prints `[...]` at the cycle.
- You can use a method call as a statement (`numbers.push(30)`), and the returned value is simply discarded. Arrays can nest (`grid[1][0] = 5`).
- **Typed versus dynamic.** `T[]` (`Int[]`, `Float[]`, `String[]`, `Bool[]`) restricts the *array object* to elements of type `T`, while `Any[]` and unannotated arrays are unrestricted. Mutability and element typing are independent, and every array is mutable. A literal assigned to a `T[]` variable becomes a typed array (`let n: Int[] = []`). When the types are known, violations are compile-time errors (`numbers.push("Hello")`, `let n: Int[] = [1, "a"]`). Otherwise they are runtime `TypeMismatch` errors, so a typed array reached through a dynamic variable still enforces its type. A `T[]` never holds null. An untyped array is not silently converted into a typed one: `let t: Int[] = untyped` is an error. Build the typed array from a literal, or from `typed + untyped`.
- **Concatenation.** `+` on two arrays copies the elements into a new array. The copy is shallow, so nested arrays are shared rather than deep-copied. A typed operand makes the result typed (`Int[] + Any[]` is `Int[]`, and the elements must fit). Two different typed arrays (`Int[] + String[]`) can't be combined.
- **Aliasing.** `let b = a` copies the reference, not the elements, so `b.push(1)` is visible through `a`.
- **Errors** (category `Array`). `IndexOutOfBounds` comes with a helpful message, such as "index 3 is out of bounds for an array of length 3" or "... the array is empty". `InvalidIndex` means a non-integer or negative index, and `InvalidArgument` means the wrong number of method arguments. Using array operations on a non-array is a `TypeMismatch`, and an unknown method or property is an `InvalidOperation`. Every error carries its line and column.

### Generic arrays

You can write `fn first of T(items: T[]) -> T { return items[0] }`, where `T[]` is an array of the type parameter. Called with an `Int[]`, the parameter is `Int[]` (and `T` is `Int`). Called with an unrestricted array, `T` is `Any`. A returned `T[]` is an `Any[]`. Struct fields can use it too, as in `struct Stack of T { items: T[] }`. Typed arrays of structs, nested arrays (`Int[][]`) and arrays of functions are still not supported, so use `Any[]` for those.

---

## 7. Maps

A map is an insertion-ordered collection of key-value pairs. Like arrays, maps have reference semantics, which means `let b = a` shares the same map.

```
let user = { name: "Jeck", age: 14 }          // identifier keys are String keys
let named = { "user-name": "Jeck", "user-age": 14 } // quoted keys
let scores = Map of String, Int { "Jeck": 95 } // explicit, with the generic `of` syntax
let empty: Map of String, Int = {}             // or a declared type; `Map of String, Int {}` also works
let players = Map of String, Map of String, Int { "Jeck": { "mana": 50 } }
```

- **Literals.** A `{` starts a map literal only where an expression is expected and what follows can be a key (or `}`). A statement that begins with `{` is still a block. A bare name before `:` is a String key, and you can write `(name)` to use a variable's value as the key. Trailing commas are not allowed (just as in array literals), and duplicate constant keys are an error.
- **Types.** `Map of K, V` is built in, so no struct or enum can be called `Map`. The key type `K` is `Int`, `Float`, `String`, `Bool` or `Any`. For inference, the keys must share one type. The value type is the common type of the values, or `Any` when they differ (`T?` when only `null` differs). The inferred type is enforced like a declared one, on every alias. Write `Map of String, Any` if you want to opt out. An empty literal needs a declared or explicit type.
- **Access.** `m[key]` reads a value (a missing key raises `MissingKey`, an `IndexError`), and `m[key] = value` inserts or updates. You also get `m.length`, `m.contains(k)`, `m.remove(k)` (which returns whether anything was removed), `m.clear()`, `m.keys()` and `m.values()`. The last two return arrays in insertion order, typed when the key or value type is a scalar.
- **Keys.** Key equality follows the language's own rules, so `1` and `1.0` are the same key (the spelling that was inserted first is kept). NaN is rejected, and arrays, maps, structs and `null` can't be keys.
- **Iteration.** `for key, value in m { ... }` (the parentheses are optional). Assigning to an existing key while looping is fine. Adding or removing a key makes the next loop step fail with `InvalidMapping`, although leaving the loop with `break` right after the change is fine. Using a single loop variable over a map is an error.
- **Generics and modules.** `fn get of K, V(data: Map of K, V, key: K) -> V` infers `K` and `V` from the argument. Maps are exported and imported like any other value.

---

## 8. Functions and closures

```
fn greet(name: String, message: String = "Welcome") {
    outln(message + ", " + name)
}
greet("Jeck")                          // Welcome, Jeck
greet("Jeck", "Hello")                 // Hello, Jeck

fn factorial(n: Int) -> Int {
    if n <= 1 {
        return 1
    }
    return n * factorial(n - 1)
}
outln(factorial(5))                    // 120

fn multiply(a: Int, b: Int) {          // return type inferred: Int
    return a * b
}

let operation = factorial              // functions are values
outln(operation(5))
let add = fn(a: Int, b: Int) -> Int {  // anonymous function
    return a + b
}
outln(add(5, 10))
```

### Declaring functions

- **Declaration.** Write `fn name(params) [-> Type] { body }` as a statement, or `fn(params) [-> Type] { body }` as an expression. Declarations are **hoisted** to the start of their block, so you can call a function before the line that declares it, and functions can call each other. A `fn` inside a block or another function is visible only there.
- **Parameters.** A parameter can be `name`, `name: Type` or `name: Type = default`. Untyped parameters are dynamic. The types are the usual annotations plus `Fn` (any function value). Duplicate parameter names are an error. Every call gets fresh parameter values, and parameters are ordinary locals that the body may reassign. The caller's variable is unaffected, although arrays are still shared references.
- **Defaults.** Parameters with defaults must come last. Defaults are literals (numbers, strings, `true`/`false`, `null`, or a negated number) and are validated against the parameter type. So `fn f(a: Int = null)` is an error, while `Int? = null` is fine. Keeping defaults to literals avoids any question about scope or evaluation order, and it means a default is never shared between calls. Argument counts are validated against the range from required to total parameters, with messages like `expects 1 to 2 arguments, found 3`.

### Calling functions

You can call `f(args)`, and also `f(1)(2)`, `fs[0](1)` and `make()(1)`.

A call by name to a declared function is checked at compile time: the argument count, the argument types (for example `argument 2 ('b') of function 'add' must be Int, found String`) and the result type. A call through any other value (a variable, an array element, a returned function) only needs to be callable at compile time, and the VM checks the count and types when the call actually happens. If you pass an array literal to a typed array parameter (`Int[]`) of a function called *by name*, it becomes a typed array. When calling through a value, pass an array that is already typed.

### Returning values

- `return value` ends the call immediately. A bare `return`, or simply falling off the end, returns `null`. The value must start on the same line as `return`, because a `return` followed by a newline returns nothing.
- An annotated return type is enforced. A provably wrong `return` is a compile error, and a value of unknown type is checked when the function returns. A non-nullable return type requires a `return` on every path (`while true` without `break` counts).
- Without an annotation, the type is inferred from all return paths, plus `null` for any path that can fall off the end. Equal types merge, `T` and `null` give `T?`, array types give `Any[]`, and `Any` absorbs everything. Incompatible paths (`Int` and `String`, `Int` and `Float`, and so on) are reported at the offending `return`, so annotate the function to choose a type. Inside a function's own body, its inferred type isn't known yet, so recursive calls are dynamic, and a recursive function without an annotation infers `Any`.
- **Function values.** `let f = add` stores the function without calling it. These values print as `<fn name>` or `<fn>`, can live in arrays, can be passed and returned, and are equal when they come from the same declaration.

### Recursion

Each call gets its own frame, with its own locals, parameters and operand-stack window. Calls may nest up to 10,000 deep. Going deeper is a `StackOverflow` runtime error that points at the failing call.

### Closures

A function can use (read and assign) the variables of the code around it, and it *shares* them rather than copying them. Every call of `make_counter()` below creates a new `count`, and the returned function keeps it alive.

```
fn make_counter() {
    let count = 0
    return fn() {
        count += 1
        return count
    }
}
let a = make_counter()
outln(a(), a())          // 1 2
```

The rules are lexical:

- A function sees the variables declared *before* it. A variable declared later in the block is an `undefined variable` error, and an outer variable of the same name is not shadowed by one declared after the function.
- Named functions that use such variables (`let total = 0  fn add(n) { total += n }`) work the same way. They are created where they are declared rather than hoisted, so you can't call one *before* its declaration has run (`variable is used before it is initialized`). Functions that use no outer variables are hoisted as before.
- Every loop iteration has its own copy of the loop variable and of the variables declared in the body, so closures made inside a loop don't all see the last value.
- A `let` function can call itself: `let fact = fn(n: Int) -> Int { ... fact(n - 1) ... }`.
- A captured variable keeps its declared type (`let n: Int` stays an `Int` when a closure assigns it), but it loses the compiler's flow-based narrowing, because a closure might assign it at any time.
- Closures are equal only when they are the same closure. A function that uses no outer variables is equal to every function from the same declaration.
- `value.field(args)` calls the function stored in the field `field` of a struct (when `field` is not a built-in method name). See `examples/closures.arg`.

### Function errors

`UndefinedFunction` means `foo()` with no such function. `InvalidCall` means the wrong argument count or calling something that isn't a function. `TypeMismatch` covers argument or return types, and `DuplicateDeclaration` covers duplicate parameters or names. `UnexpectedSyntax` is raised for a `return` outside a function, a required parameter after a default, or a non-literal default. `StackOverflow` is the recursion limit. All of them carry a line and column.

---

## 9. Structs, enums, generics and `defer`

```
fn identity of T(value: T) -> T { return value }     // generic parameters follow `of`
identity(100)   identity of Int(100)                 // inferred, or explicit type arguments
struct Pair of A, B {                                // fields: `name: Type`, one per line
    first: A
    second: B
}
let p = Pair of String, Int("Age", 14)               // or Pair("Age", 14)
p.second += 1                                        // field read / assignment
enum Result of T, E {                                // variants with optional payload
    Ok(T)
    Err(E)
}
let r = Result of Int, String.Ok(200)                // or Result.Ok(200) when the type is known
switch r {                                           // exhaustive without `default`
    case Result.Ok(value) => outln(value)
    case Result.Err(error) => outln(error)
}
defer { outln("runs when the scope exits") }
```

### Generics

- **Generics are erased and checked at the call site.** A generic function is compiled once, and inside it a parameter behaves like `Any`. Each call infers the parameters from its arguments (or takes the explicit `of` arguments), checks every argument against the substituted parameter type, and gives the call the substituted return type, so `identity(100)` is an `Int`. Conflicting parameters (`same(1, "x")`), unmentioned ones (`make()`) and miscounted ones are compile errors.
- Constraints such as `T: Comparable` are rejected because Argon has no traits.
- `T[]` is supported for generic arrays. See [Generic arrays](#generic-arrays).

### Structs and enums

- Structs and enums are real values. Their arguments live in the static type: `Container of Int` and `Container of String` differ at compile time but share one runtime representation.
- Annotations of struct and enum types are enforced statically. A value of unknown static type is not re-checked when it is stored.
- They must be declared at the top level, in any order.
- `Name.Variant(` in a `case` is always a variant pattern. `Name.Variant` without parentheses is a variant if `Name` is an enum.

### `defer`

A scope that contains `defer` statements gets one error boundary and a flag for each defer. Deferred blocks run last-registered first, exactly once, on normal exit, on `return`, `break` and `continue`, and on errors. Scopes without `defer` are unchanged.

A failing deferred block doesn't stop the others. The first failure is the error that continues, and any others are attached as `secondary` (an error that was already propagating stays the error). `return`, `break` and `continue` are not allowed inside a deferred block. Deferred blocks are compiled where they run, so use only variables that were declared before the `defer`.

### Words to know

`struct`, `enum` and `defer` are keywords. `of` stays usable as a name.

---

## 10. Methods with `impl`

```
struct Rect { w: Int  h: Int }
impl Rect {
    fn area(self) -> Int { return self.w * self.h }
    fn grow(self, by: Int) -> Rect { return Rect(self.w + by, self.h + by) }
}
let r = Rect(2, 3)
outln(r.area(), r.grow(1).area())      // 6 12
```

An `impl Name { ... }` block (top level only, and `impl` is not a reserved word) declares functions whose first parameter is `self`. A method is an ordinary function named `Name.method`, and `value.method(args)` calls it with `value` as `self`.

- When the compiler knows the type of a variable, the call is resolved statically, with full argument checking. Otherwise (for example for the elements of an `Any[]`), the VM finds the method by the runtime type, so `for (s in shapes) { s.area() }` works over a mixed list.
- A method of a struct or enum wins over a built-in method of the same name (a `push` on your own `Stack`) and over a struct field that holds a function.
- Enums can have methods too, and `impl Box of T { ... }` declares methods of a generic struct (`T` is inferred from the receiver).
- Methods work across modules, because they travel with the struct they are declared for. They can only use their own parameters, not variables of the surrounding code.
- When a method is called on an `Any` that holds a built-in array or String, the built-in names (`push`, `pop`, `remove`, `clear`, `contains`) still win. Give struct methods those names only when the receiver is typed.

---

## 11. The unified `switch`

One keyword covers value, alternative, range, type and guarded matching. It works as a statement and as an expression.

```
switch day {                                  // statement: each arm is one statement or a { block }
    case 1 | 2 | 3 | 4 | 5 => outln("Weekday")   // alternatives, tried left to right
    case 6 | 7 => outln("Weekend")
    default => outln("Invalid")                  // optional, only one, always last
}

switch speed {
    case 1..100 as v when v > 50 => outln("fast " + v)  // 1..100 includes BOTH ends; `as` binds the real value
    case Int as n => outln("int " + n)                  // exact runtime type, no conversion
    case Float | Bool => outln("float or bool")
}

let rank = switch score {                     // expression: every arm is a value, `default` is required
    case 90..100 => "Excellent"
    default => "Needs Improvement"
}
```

- The subject is evaluated once. Cases run from top to bottom, the first match wins, and there is no fallthrough.
- The patterns you can use are values (`1`, `2.5`, `"go"`, `true`, `null`, or any expression), alternatives with `a | b`, ranges with `lo..hi` or `lo..<hi` (a test, not a collection), type names (`Int Float String Bool Array Fn Int[]`), and `has Component` (see below).
- `as name` binds the matched value (same type, no copy) for the guard and the body only. It can't be combined with `|`, and it is read-only. `when cond` runs only after the pattern matched, and it can see the binding.
- Ranges accept Ints and Floats, compared exactly. A value that isn't a number simply doesn't match.
- `case 0..<10` excludes the end. An empty range such as `5..<5` is a compile error.
- The compiler also reports duplicate cases, unreachable cases (only when it can prove it, such as literals after an unguarded case), empty ranges (`10..1`), patterns that can never match the subject's type, a missing `default` in an expression (a complete Bool switch is exempt), incompatible result types, and a `default` that isn't last or appears twice.
- `case`, `default`, `when`, `has` and `as` are contextual, so they stay usable as variable names. `switch` is a keyword.
- `case has Position, Velocity as v => ...` is parsed, but this project has no AUPM (no entities, components or API), so it is rejected with a clear error instead of pretending to work.
- Not implemented: jump tables and hash dispatch (cases are tested in order, which is always correct), and block arms in switch expressions.

---

## 12. Handling errors

Argon's error handling uses four words: `contain`, `recover`, `raise` and `ensure`.

```
contain [(true | false)] [as err] { ... }   // runs the block; an error stops it and is contained
recover NetworkError as e { ... }            // typed handler (first match wins)
recover error { ... }                        // general handler: `error` names the captured error
ensure { ... }                               // cleanup, runs exactly once on every path
raise "message"   raise err   raise NetworkError("message"[, "CODE"])
```

- **Containment.** An error inside `contain` skips the rest of the block, and execution resumes after the whole statement. Nothing outside is disturbed.
- **`as err`.** This declares `err` in the enclosing scope. It is `null` after a success and holds the error after a failure (also when a `recover` handled it). Argon has no `?err`, so test with `err == null`.
- **`contain(false)`** is the same as plain `contain`. **`contain(true)`** doesn't contain anything: errors propagate to the enclosing boundary, after its `ensure` has run. It can't have `as` or `recover`.
- **`recover`.** Clauses are tried from top to bottom, and only the first match runs. If nothing matches (and there is no general clause), the error propagates unchanged. Duplicates, and clauses after the general one, are compile errors. The binding exists only inside its clause.
- **`ensure` order.** First the body, then the matching `recover`, then `ensure`. If an error escapes (because it was unmatched, or raised inside `recover`), `ensure` still runs and the error continues. If `ensure` itself fails while an error is propagating, the original error continues, and the failure is available as `err.secondary` (and in the uncaught message).
- **Error values** have the type `Error`, with the fields `message`, `type`, `code`, `location`, `line`, `column`, `stack_trace` (a `String[]`, innermost first) and `secondary`.
- **Error types.** Runtime errors are `ArithmeticError` (division by zero, overflow), `TypeError`, `ValueError` (conversions, bad arguments, ranges), `IndexError`, `CallError`, `InputError` (end of input) and `RuntimeError` (`raise "..."`, recursion limit). `NullError`, `ReferenceError`, `NetworkError`, `PermissionError`, `FileError` and `MemoryError` can be raised and recovered by programs. Argon itself produces only some of them: it never produces `NullError`, `ReferenceError` or `MemoryError`, because it has no such features.
- **Control flow.** `return`, `break` and `continue` may leave a `contain` freely, except one that has an `ensure` clause (rejected at compile time). They may not appear inside an `ensure` block, because they would swallow a pending error.
- Corrupt bytecode, a broken operand stack and failed output are not language-level errors, so they can't be contained.

---

## 13. Modules: `import` and `export`

Modules are `.arg` files. `import math` finds `math.arg`, and dots become directories, so `import collections.arrays` means `collections/arrays.arg`. Everything is private unless you export it.

```text
// math.arg
export fn add(a: Int, b: Int) -> Int { return a + b }      // inline export
fn subtract(a: Int, b: Int) -> Int { return a - b }
export subtract                                              // standalone: export a, b, c

// main.arg
import math                      // math.add(1, 2)       (a nested path binds its last segment)
import math as m                 // m.add(1, 2)
from math import add, subtract   // add(1, 2)
from math import add as sum      // sum(1, 2)
from math import *               // every exported name
```

- `export`, `import`, `from` and `as` are contextual, so `let export = 1` is still valid code. `import` and `export` are only accepted at the top level of a file.
- Imports are resolved from the importing file's directory, then the entry program's directory, then the directories listed in `ARGON_PATH`. A name found in two different places is an ambiguity error.
- Each module runs once, before the modules that import it. Import cycles are fine when at most one module in the cycle runs code at initialization. Otherwise they are a compile error.

### `lazy import`

Write `lazy` before `import` or `from` and the module's top-level code waits until the program first calls one of its exported functions:

```
lazy import report          // report.arg has not run yet
outln("start")
outln(report.build())       // report.arg runs here, once, then build() is called
```

- A module that is never used never runs. A module that is imported without `lazy` anywhere in the program still runs at start.
- A lazy module first starts the modules it imports normally. Modules it imports with `lazy` wait for their own first use.
- Only calling an exported function starts a module. Making a struct or calling a method does not, because methods cannot use module variables.
- A lazy module cannot export a variable (export a function that returns it). Its `let` variables must be untyped or one of `Int`, `Float`, `String`, `Bool`, `Any`, an array or a nullable type, and `contain as` is not allowed at its top level.
- Lazy imports do not count in circular dependency checks, since nothing runs when they are imported. A module that only defines functions, structs and enums has no code to delay, and `lazy` changes nothing for it or for built-in modules.
- Output and errors from a lazy module's top-level code appear when it first starts, so their timing is different from a plain import.
- Imported variables are read-only. Generic structs, enums and functions import like anything else.
- The linker (`src/modules/`) merges the program into one ordinary `Program`, so `argon run` and `argon run --interpret` behave identically. Have a look at `examples/modules/` for a working example.
- `import a, b` is rejected on purpose, with a help message: use `from m import a, b` instead.
- The names `os`, `math`, `timer`, `random` and `gc` belong to the built-in modules (next section). A `.arg` file with one of those names, though, takes precedence. See [Built-in modules](#14-built-in-modules).

---

## 14. Built-in modules

Argon ships with thirteen modules written natively in Rust (`src/builtin_modules/`) and compiled into the binary, so there is nothing to install: `os`, `math`, `timer`, `random`, `gc`, `io`, `network`, `path`, `json`, `encoding`, `numeric`, `binary` and `urandom`. A module named `tasks` is built in as well, and it is covered in [Async functions and tasks](#15-async-functions-and-tasks).

You use them with the ordinary import syntax (`import math`, `import math as m`, `from math import sqrt as root`, `from math import *`). Under the hood they compile to a `CALL_NATIVE` instruction, so `argon run` and `argon run --interpret` behave identically. A built-in function can only be called, not stored in a variable. Argument counts and types are checked at compile time where the types are known and at run time otherwise, and errors point at the call.

```text
from timer import seconds, now, elapsed
from math import sqrt, pow, PI
from random import randint, choice
from os import read_file, write_file

let start = now()
outln(sqrt(16), pow(2, 10), PI)         // 4.0 1024 3.14159...
seconds(1)                              // waits one second (output is flushed first)
outln(elapsed(start))                   // about 1.0
```

### Using your own module with a built-in name

A `.arg` file with the same name as a built-in module takes precedence, so your own `io.arg` or `path.arg` keeps working. If you want the built-in module anyway, put `#builtin` in front of the import:

```text
import io                          // io.arg if it exists next to the program, else the built-in io
#builtin import io                 // always the built-in module
#builtin from path import basename // also for 'from' imports ('#builtin' may stand on the line before)
```

`#builtin` is only allowed in front of an import at the top level, and the name must be a built-in module (`#builtin import calc` is an error that lists the valid names). A module may even wrap the built-in one of its own name, since `io.arg` can start with `#builtin import io as native`. Each import decides for itself.

### What each module offers

| Module | Contents |
|--------|----------|
| `tasks` | `sleep(seconds)`, `yield_now()`, `all(tasks)` and `race(tasks)` (these four return tasks that you `await`), plus `cancel(task)`, `status(task)`, `is_done(task)` and `name(task)`. See [Async functions and tasks](#15-async-functions-and-tasks). |
| `os` | `read_file(path)`, `write_file(path, content)`, `append_file(path, content)`, `delete_file(path)`, `file_exists(path)`, `create_dir(path)`, `delete_dir(path)`, `list_dir(path)`, `file_size(path)`, `get_env(name)`, `set_env(name, value)`, `current_dir()`, `change_dir(path)`, `platform()`, `architecture()`, `hostname()`, `available_parallelism()` |
| `math` | `abs sqrt pow floor ceil round trunc sign sin cos tan asin acos atan atan2 sinh cosh tanh log log10 log2 exp factorial gcd lcm min max`, and the constants `PI E TAU INFINITY NAN` |
| `timer` | `seconds(n)`, `milliseconds(n)`, `microseconds(n)` and `sleep(duration)` (in seconds) all wait. `now()` gives monotonic seconds (a Float), `elapsed(start)` measures from a start time, and `timestamp()` gives Unix seconds (a Float). |
| `random` | `randint(min, max)` (both ends included), `range(min, max)` (`max` excluded), `randrange(start, stop, step)` (`step` is optional), `random()`, `uniform(min, max)`, `bits(k)`, `chance(p)`, `choice(array)` and `shuffle(array)` (shuffles in place and returns the array). New: `seed(n)` and `reseed()`, `shuffled(array)` (a shuffled copy), `sample(array, count)` (no repeats), `choices(array, count)` (with repeats), `weighted(array, weights)`, `permutation(n)`, `gauss(mean, deviation)`, `exponential(rate)`, `bytes(n)`, `string(length, alphabet)` (the alphabet is optional), `longint(bits)` and `longint_below(limit)` |
| `urandom` | Random values straight from the operating system's entropy source, which can't be seeded and is meant for secrets: `bytes(n)`, `hex(n)`, `token(n)` (URL-safe base64 without padding), `uuid4()`, `bits(k)`, `longint(bits)`, `longint_below(limit)` and `string(length, alphabet)`, plus the same toolbox as `random` (`randint`, `range`, `randrange`, `random`, `uniform`, `chance`, `gauss`, `exponential`, `choice`, `shuffle`, `shuffled`, `sample`, `choices`, `weighted` and `permutation`) |
| `gc` | `collect()` runs a collection of cyclic garbage right now, and `enabled()` tells you whether the collector is on. The counters are `collections()`, `freed()` (cyclic containers reclaimed), `tracked()`, `live()`, `pause_total_ms()` and `pause_max_ms()`. The collector belongs to the VM, so under `--interpret` or `--no-gc`, `enabled()` is false and the counters stay at 0. |
| `io` | **File handles:** `open(path, mode)` (modes are `"r" "w" "a" "r+" "w+" "a+"`) returns an Int handle for `close`, `read(h, n)`, `read_all`, `read_line` (null at the end), `read_chunk` (bytes), `write`, `write_line`, `write_chunk`, `sync`, `seek(h, offset, whence)`, `tell`, `eof` and `size`. **Whole files:** `read_lines`, `write_lines`, `append_lines`, `read_bytes`, `write_bytes`, `append_bytes`, `copy`, `rename`, `truncate` and `touch`. **Metadata and trees:** `is_file`, `is_dir`, `is_symlink`, `modified`, `walk(dir)`, `remove_tree(path)` and `temp_dir()`. |
| `network` | `resolve(host)` and `port_open(host, port)`. **TCP:** `tcp_connect(host, port)`, `tcp_listen(host, port)`, `tcp_accept(listener)`, `send`, `send_bytes`, `receive(h, max)`, `receive_line`, `receive_bytes`, `set_timeout`, `local_port`, `peer_address` and `close`. **Plain HTTP:** `http_get(url)` and `http_post(url, body, content_type)`. |
| `path` | `join`, `join_all`, `basename`, `dirname`, `stem`, `extension`, `with_extension`, `normalize`, `absolute`, `is_absolute`, `split` and `separator` |
| `json` | `parse(text)` (objects become `Map of String, Any`), `valid`, `stringify(value)`, `pretty(value, indent)`, `load(path)` and `save(path, value)` |
| `numeric` | Tools for the long numbers (most also take `Int` and `Float`): `round(x, places, mode)` (the places default to 0, and the modes are `half_up`, `half_even`, `down`, `up`, `floor` and `ceiling`), `scale(x)` (the decimal places of a `Decimal`), `sign(x)`, `sqrt(x)` (a `LongFloat`), `isqrt(n)`, `gcd(a, b)`, `pow_mod(base, exponent, modulus)`, `factorial(n)` and `digits(n)`. The number-theory functions return `LongInt`s. |
| `binary` | **Bits on `Int`s** (the 64-bit two's-complement pattern): `band`, `bor`, `bxor`, `bnot`, `shl`, `shr` (keeps the sign), `ushr` (fills with zeros), `rotl` and `rotr` (with an optional width), `popcount`, `leading_zeros`, `trailing_zeros`, `bit_length`, `get_bit`, `set_bit`, `mask` and `bswap`. **Bytes** (`Int[]`): `to_bytes(n, size, order)` (`n` may be a `LongInt`), `from_bytes(bytes, signed, order)`, `from_bytes_long(bytes, signed, order)`, `from_float(x, size, order)` and `to_float(bytes, order)` (4 or 8 bytes), `bytes_and`, `bytes_or`, `bytes_xor`, `bytes_not` and `crc32`. **Text:** `to_binary(n, width)` and `from_binary(text, signed)`. The byte order is `"big"` (the default) or `"little"`. |
| `encoding` | `base64_encode/decode`, `hex_encode/decode` and `url_encode/decode` (these work with Strings), plus `to_bytes`, `from_bytes`, `bytes_to_hex`, `hex_to_bytes`, `bytes_to_base64` and `base64_to_bytes` (these work with `Int[]` bytes) |

### Things worth knowing

- **`os` failures are recoverable.** They are `FileError` (`FILE_NOT_FOUND`, `FILE_ERROR`) or `PermissionError` (`PERMISSION_DENIED`). `delete_dir` removes empty directories only, `create_dir` also creates any missing parents, `get_env` returns `null` for an unset variable, and `list_dir` returns sorted names.
- **`math` never hands you NaN or infinity by itself.** Calls such as `sqrt(-1)`, `log(0)` and `asin(2)` are `ValueError`s, and Int overflow (`factorial(21)`, `pow(10, 30)`) is an `ArithmeticError`. If you pass `INFINITY` or `NAN` as an argument, IEEE 754 rules apply. `floor`, `ceil`, `round` and `trunc` return Ints.
- **`random` uses an operating-system-seeded generator** of the `rand` crate, never the clock. `random.seed(n)` makes it repeat the same sequence for the same `n` (so a program's seeded output is reproducible, though it may change when the `rand` crate is upgraded), and `random.reseed()` goes back to fresh entropy. **`urandom` can't be seeded.** It asks the operating system for every value, so use it for tokens, keys and anything secret. Invalid ranges, counts and empty arrays are errors (`InvalidArgument`).
- **`numeric` rounds the decimal digits you see.** `numeric.round(2.675, 2)` gives `2.68`, because a `Float` is rounded through its shortest text. `Int` stays an `Int`, and `Float`, `Decimal`, `LongDecimal` and `LongFloat` keep their type. A `Decimal` that is rounded to more places than it has gains trailing zeros (`2.5D` to 3 places is `2.500`).
- **`binary` works on 64-bit patterns.** `shl(1, 63)` is the most negative `Int`, shift counts must be from 0 to 63, and `from_bytes` refuses an unsigned value above the largest `Int` (use `signed`, or `from_bytes_long`). `to_bytes` accepts a value that fits the size either as signed or as unsigned, and writes negative numbers in two's complement.
- **`io` and `network` give out Int handles.** Handles belong to the running program (at most 1,024 files and 256 sockets). A closed or unknown handle is a `ValueError`, and whatever is left open is closed when the program ends. `io` failures are `FileError` or `PermissionError`, just like `os`. `network` failures are the recoverable `NetworkError` (`NETWORK_ERROR`), and that includes timeouts. Anything that waits flushes the output first. There is no TLS, so `http_get` and `http_post` accept `http://` URLs only (up to 5 redirects are followed, and a status of 400 or more is a `NetworkError`). There is no UDP either.
- **`json.parse` is strict RFC 8259** and reports the line and column of a problem. Whole numbers that fit become Ints, and other numbers become Floats. `json.stringify` writes maps, arrays and structs, while functions, enums, NaN and infinity are `ValueError`s.
- **`path` works on text only.** It never touches the file system, except for `absolute`.
- **Shadowing.** The global built-ins `sqrt`, `pow`, `abs` and friends still exist, and an import with the same name shadows them. See `examples/builtin_modules.arg`.

### Parsing text

`parse_int`, `parse_float`, `parse_bool` and `parse_number` are strict text-to-value conversions. When they reject something, they raise a `ValueError` (`INVALID_CONVERSION`) that explains *why*. If you would rather get `null` back, use `tryInt` or `tryFloat`. Surrounding whitespace is ignored, and `_` is allowed between digits, just like in literals.

```text
parse_int("42")            // 42
parse_int("ff", 16)        // 255   (radix 2 to 36; 0x / 0b / 0o prefixes match radix 16 / 2 / 8)
parse_int("-1_000")        // -1000
parse_float("1.5e3")       // 1500.0   (no "inf" or "nan"; the value must fit a Float)
parse_bool("Yes")          // true     (true false yes no on off 1 0, any case)
parse_number("12")         // 12 (Int)   parse_number("12.5") // 12.5 (Float)
parse_int("12x")           // ValueError: cannot parse "12x" as an Int in base 10: 'x' is not a digit in base 10
```

`parse_int`, `parse_float` and `parse_bool` have the static types Int, Float and Bool. `parse_number` is `Any`, because it gives an Int when the text is a whole number that fits and a Float otherwise. Like every global built-in, they can be shadowed by a variable or function of the same name. See `examples/stdlib.arg`.

---

## 15. Async functions and tasks

An `async fn` runs *concurrently* with the code that calls it. Calling one doesn't run its body. Instead it creates a **task** (type `Task`) and hands it back immediately. Writing `await task` waits for the task and gives you its result, and while the caller waits, the other tasks get to run.

```text
import tasks

async fn fetch(name: String, seconds: Float) -> String {
    await tasks.sleep(seconds)           // waits without blocking the other tasks
    return "got " + name
}

let slow = fetch("slow", 0.2)            // nothing runs yet: both tasks are created
let fast = fetch("fast", 0.1)
outln(await slow, await fast)            // got slow got fast   (takes 0.2 s, not 0.3 s)
outln(await tasks.all([fetch("a", 0.1), fetch("b", 0.1)]))   // ["got a", "got b"] after 0.1 s
```

- **Where you can use it.** `async fn name(...) { }` works as a statement, as `export async fn`, in `impl` methods, and anonymously as `async fn(x) { }`. `await expr` is a prefix operator, so `await f(x) + 1` means `(await f(x)) + 1`. You can use it inside an `async fn` and in the **top-level code of a module** (the program itself is a task). A plain `fn` can't `await`, and that is a compile-time error. So is awaiting a value whose type is known not to be a `Task`. A value of type `Any` is allowed, and it is simply its own result when it isn't a task. `async` and `await` are only keywords where they start an async function or an await expression, so `let await = 1` still works.
- **Types.** Calling an `async fn` yields a `Task`. `await` yields the function's declared return type, but that is only known at run time, so `await f()` has the static type `Any` (assignable to anything and checked on assignment). A declared `-> Int` is checked when the task returns. Arguments are checked, and defaults applied, at the call.
- **Cooperative scheduling.** Only one task runs at a time, and tasks switch only at an `await` of an unfinished task. A task that never waits runs to the end undisturbed. Ready tasks run first come, first served. Tasks waiting for the same task wake in the order they started waiting, and timers that are due are completed before the next task is chosen. The VM and the interpreter share one scheduler, so they run tasks in the same order. Nothing runs in parallel, which means tasks don't make CPU work faster. Blocking calls (`io`, `network`, `in()` and `timer.sleep`) block *every* task while they wait. `await tasks.sleep(s)` is the kind of sleep that lets the others run.
- **Errors.** A task that fails keeps its error, and every `await` of it raises that error. A `contain` can recover from it in whichever task awaits it. An error that nobody awaits is not reported. When the main code ends, the program ends, and tasks that are still waiting are dropped without running any further.
- **Cancelling.** `tasks.cancel(t)` stops a task. One that hasn't started never runs, and one that is waiting stops instead of continuing (no code of the task runs again, `defer` blocks included). Awaiting a cancelled task raises `CancelledError`, which **can't be caught**, and which ends the awaiting task the same way.
- **Deadlock.** A task that awaits itself, or tasks that wait for each other, raise a `TaskError` instead of hanging. In the main code, a `contain` can catch it.
- **Limits.** There can be at most 100,000 unfinished tasks. Call depth inside a task is limited to 1,000 (10,000 in the main code), and in the interpreter each task has its own stack (128 MiB of address space, committed lazily).
- **Garbage collection.** The cycle collector knows about the values that tasks hold: their function, arguments, results and everything on their stacks while they wait.
- **Bytecode.** Functions carry an `async` flag, and there is an `AWAIT` instruction (format version 13).

| `tasks` function | What it does |
|---|---|
| `sleep(seconds)` | Returns a task that finishes after that time (`await tasks.sleep(1)`). |
| `yield_now()` | Finishes at once, after the ready tasks have had their turn. |
| `all(tasks)` | Finishes with the array of results (in order), or with the first failure. |
| `race(tasks)` | Finishes like the first task to finish. The others keep running. |
| `cancel(task)` | Stops a task, and gives `true` when it was not already finished. |
| `status(task)` | Gives `"pending"`, `"running"`, `"waiting"`, `"done"`, `"failed"` or `"cancelled"`. |
| `is_done(task)`, `name(task)` | Tells you whether the task finished in any way, and the name of its function. |

See `examples/async.arg`. The interpreter's tasks run on coroutines using the `corosensei` crate, which is the only new dependency. It supports x86-64, AArch64, ARM, RISC-V and LoongArch on Linux, macOS, Windows and the BSDs.

---

## 16. Error reference

Every error has a category, a message and, when it is available, a line and column.

| Category | Kinds |
|---|---|
| Lexical | `InvalidToken` |
| Syntax | `UnexpectedSyntax`, `MissingExpression` |
| Name | `UndefinedVariable`, `UndefinedFunction`, `DuplicateDeclaration` |
| Type | `TypeMismatch` |
| Arithmetic | `DivisionByZero`, `InvalidOperation`, `IntegerOverflow` |
| Bytecode | `InvalidBytecode` |
| Runtime | `StackUnderflow`, `StackOverflow` |
| Function | `InvalidCall` |
| Array | `IndexOutOfBounds`, `InvalidIndex`, `InvalidArgument` |
| IO | `EndOfInput`, `Io` |
| Async | `TaskError` (recoverable), `CancelledError` (not catchable), `InvalidAwait` (compile time) |
| Files and network | `FileError`, `PermissionError` and `NetworkError`, all recoverable |

The command-line tool prints a source excerpt with a caret under the offending column. Compile errors stop execution before anything runs, while output produced before a runtime error is still flushed.

---

## 17. Under the hood

This last section is for the curious. You never need it to write Argon programs, but it explains how the pieces fit together.

### Limits

Function calls nest at most 10,000 deep. The parser rejects absurdly deep programs (about 130 nested blocks, parentheses or array literals, or about 400 chained operators or indexes in one expression) with a normal `UnexpectedSyntax` error, so malicious input can't overflow the stack of the parser, the compiler or the syntax tree's drop.

### Not implemented yet, by design

- Classes (structs have `impl` methods, but there is no inheritance).
- A `?:` ternary. Use `if ... { } else { }` as a value instead.
- Arrays whose element type isn't `Int`, `Float`, `String`, `Bool`, one of the four long numbers, `Any` or a type parameter (typed arrays of structs, nested arrays).
- Destructuring struct patterns in `switch`.
- Graphics, and native code generation.

### The AST interpreter

`argon run --interpret` (or `argon::interpret_source`) executes the syntax tree directly. It shares, rather than duplicates, the parts that define the language. The compiler's analysis pass runs first, so both backends reject the same programs with the same diagnostics. Values, operators, arrays, calls (argument binding, defaults, type and return checks), input and output all come from the same `vm` modules.

`tests/interpreter_tests.rs` and `tests/function_tests.rs` run about 170 programs, error cases included, on both backends. They require identical output **and** identical errors (kind, message, line and column). The interpreter is recursive, so it runs on a thread with a large stack and honors the same call-depth limit as the VM.

### Array representation and concurrency

`Value::Array` holds an `Rc<RefCell<ArrayData>>`, where `ArrayData { elem: Option<BaseType>, items: Vec<Value> }` (see `vm/value.rs`, with the operations in `vm/arrays.rs`). The `Rc` gives the shared reference behavior described above without copying. Indexing and mutation borrow the array in place and clone only the single element they return, and copying a `Value` copies a pointer. The `RefCell` provides interior mutability. Every access uses `try_borrow(_mut)` and reports a runtime error instead of panicking, although the VM never holds two borrows across instructions.

What this means for future concurrency: `Rc<RefCell<_>>` is neither `Send` nor `Sync`, so a VM and every value it holds stays on one thread. To run Argon code in parallel, you would either run one VM per thread and exchange deep-copied values or messages (no shared mutable state, no locking), or change the `ArrayRef` alias to `Arc<RwLock<ArrayData>>` or `Arc<Mutex<_>>`. That representation is only touched by `value.rs`, `arrays.rs` and the equality and printing helpers, so the change would stay local.

Reference counting can't free cycles on its own (`a.push(a)`), which is why the VM has a backup cycle collector. Dropping deeply nested arrays, maps, structs, enums and closures is iterative, so nesting depth can't overflow the stack.

### Map implementation

The syntax tree has `ast::Expr::Map`, plus `Type::map_of` and `map_parts` (a map type is the interned generic type `Map` with two arguments, in `ast/generic_types.rs`, whose table is shared by all threads). The pieces are `parser/maps.rs`, `compiler/compiler/maps.rs` (inference, assignability, loops) and `vm/maps.rs`. Storage is an entry vector plus a hash index keyed by `builtins::MapKey`, so equality and hashing can't disagree, and all runtime operations are shared by the VM and the interpreter.

A map object carries its key and value types and enforces them in `SET_INDEX`. The interpreter reads the types the compiler decided from `compiler::Analysis`, so both backends build identical maps.

Known limits: struct and enum value types are checked by name only. Maps built *inside* a generic function have unfixed key and value types until they reach a typed caller (the call site then fixes them), so they aren't enforced inside the function.

### Function representation and closures

A function has two halves. The *prototype* (`compiler::bytecode::FunctionProto`) is immutable and shared. It holds the name, parameters (with types and defaults), declared return type, local slot count, and code with its own source positions. The *value* (`vm::Closure`) is `{ id, name, captured }`, which is a prototype index plus the *cells* it captured (empty for a function that uses no outer variables).

`MAKE_FUNCTION f` creates a plain value, and `MAKE_CLOSURE f/n` creates a closure over `n` cells. `CALL n` binds arguments, opens a frame and makes the closure's cells the callee's capture table, and `RETURN` closes it.

A variable that a nested function uses lives in a *cell* (`Value::Cell`, a shared `Rc<RefCell<Option<Value>>>`) instead of directly in its local slot. `NEW_CELL` declares it (each execution makes a fresh cell, which is what gives every loop iteration its own variable), and `LOAD_CELL` and `STORE_CELL` access it. `BOX_LOCAL` wraps a parameter, `PUSH_CELL` and `PUSH_CAPTURE` hand a cell to a closure being created, and `LOAD_CAPTURE` and `STORE_CAPTURE` access one from inside it.

The compiler doesn't know which variables are captured until it compiles the nested function. So it compiles a program again (at most a handful of passes, and not at all for programs without captures) using what the previous pass found. The interpreter shares the creating scope instead and resolves names in declaration order, so both backends agree.

### Call frames

All frames share one operand stack and one local-slot array. `CALL` pops the callee and its arguments, validates and binds them (`vm/calls.rs`), pushes a `Frame` (code, instruction pointer, local window, stack base), and starts the callee with a fresh window of locals holding its parameters. `RETURN` checks the declared return type, discards the callee's operand stack and locals, restores the caller exactly where it was, and pushes the result. The locals of one invocation can never be seen by another, so recursion needs no global table, and a finished call leaves nothing behind.

### How the project is laid out

```
src/
  lexer/          token.rs, lexer.rs                 source text -> tokens
  parser/         one file per language area         tokens -> syntax tree
                  (functions, arrays, maps, switch, generics, structs, enums,
                   defer, contain/recover/raise, impls, modules, loops, ...)
  ast/            nodes.rs, generic_types.rs, walk.rs  the syntax tree and shared queries
  compiler/       compiler.rs                        syntax tree -> bytecode, static type checking
                  instructions.rs                    the instruction set
                  bytecode.rs                        Chunk, validation, binary format, disassembler
                  arrays.rs, constants.rs            array rules, deduplicating constant pool
                  compiler/                          maps, generics, switch, contain, defer
  vm/             machine.rs                         the dispatcher, locals, instruction pointer
                  stack.rs, value.rs                 operand stack, tagged runtime values
                  operations.rs, arrays.rs, maps.rs  value-level semantics
                  calls.rs, io.rs, builtins.rs       calling convention, input/output, built-in functions
                  gc.rs                              the backup cycle collector
                  machine/tasks.rs                   parking and resuming tasks
  interpreter/    mod.rs, eval.rs, scope.rs ...      the syntax-tree interpreter backend
  modules/        resolver, loader, linker, cache    import/export handling
  numeric/        bigint.rs, decimal.rs, longfloat.rs, num.rs   LongInt, Decimal, LongDecimal and LongFloat arithmetic
  builtin_modules/ os, math, timer, random, gc, io, network, path, json, encoding, tasks,
                  numeric, binary, urandom (random and urandom share rng.rs)
  tasks.rs        the shared task scheduler
  errors/         error.rs                           structured errors
  lib.rs, main.rs                                    library API and command-line tool
examples/         runnable .arg programs
tests/            lexer, parser, compiler, vm, interpreter, cli and feature tests
bench/            benchmark programs and scripts
```

Dependencies point one way. The compiler knows only the syntax tree and errors. The VM consumes the compiler's bytecode types. The parser knows only tokens and the syntax tree. The interpreter consumes the syntax tree and the VM's shared value modules. The syntax tree is the interface for any further backend (for example a native code generator), and `vm/operations.rs`, `vm/arrays.rs`, `vm/calls.rs` and `vm/io.rs` hold the semantics so that such a backend can reuse them.

The library entry points are `argon::compile_source`, `argon::run_source`, `argon::run_source_to`, `argon::run_chunk`, and `Chunk::to_bytes`, `Chunk::from_bytes` and `Chunk::disassemble`.

The function system keeps the places where larger designs could plug in explicit: function values carry their captured cells (closures), the prototype/value split separates code from instances, calls go through one binding routine shared by both backends, and name resolution distinguishes variables from function bindings. Nothing in this release implements or assumes a particular object or component model. The representation was kept small and general so that one can be layered on later.

### Bytecode

Jump operands are relative to the *next* instruction: `JUMP n` continues at `ip + 1 + n`, and `LOOP n` at `ip + 1 - n`. Statements leave the operand stack empty, so `break` and `continue` need no stack cleanup.

| Instruction | Effect |
|---|---|
| `CONSTANT i` / `LOAD_LOCAL s` | Push constant `i` / local `s`. |
| `NULL` | Push null. |
| `STORE_LOCAL s` | Pop into local `s`. |
| `POP`, `DUP` | Discard / duplicate the top of the stack. |
| `ADD SUB MUL DIV MOD` | `a b -> a op b` |
| `NEGATE` | `a -> -a` |
| `EQUAL NOT_EQUAL GREATER LESS GREATER_EQUAL LESS_EQUAL` | `a b -> Bool` |
| `AND OR` | Eager boolean operations (`a b -> Bool`). |
| `NOT` | `a -> !a` |
| `JUMP n` / `JUMP_IF_FALSE n` / `LOOP n` | Forward jump / pop a Bool and jump if false / backward jump. |
| `ASSERT_TYPE t` | Runtime check that the top of the stack has type `t`. |
| `PRINT n` | Pop `n` values and print them space-separated, with no newline (`out`). |
| `PRINT_LINE n` | The same, plus a newline (`outln`). |
| `READ_INPUT` | Flush output, read one line, and push it as a String (`in`). |
| `BUILD_ARRAY n [T]` | Pop `n` values into a new array (typed `T[]` when `T` is given, and the operand packs `n << 3 \| type`). |
| `GET_INDEX` | `array index -> element` |
| `SET_INDEX` | `array index value ->` |
| `ARRAY_PUSH` / `ARRAY_POP` | `array value -> null` / `array -> last element or null` |
| `ARRAY_LENGTH` | `array -> Int` |
| `ARRAY_REMOVE` | `array index -> removed element` |
| `ARRAY_CLEAR` | `array -> null` |
| `ARRAY_CONTAINS` | `array value -> Bool` |
| `ARRAY_CONCAT` | `left right -> new array` |
| `MAKE_FUNCTION f` | Push a function value for prototype `f`. |
| `CALL n` | `callee arg1 .. argn -> result`, and opens a frame for the callee. |
| `RETURN` | `value ->`, which ends the call and gives `value` to the caller. |
| `HALT` | Stop. |

Newer instructions have been added over time and are described in the sections above: error handling (`TRY_ENTER`, `TRY_LEAVE`, `RAISE`, `RAISE_AS`, `MATCH_ERROR`, `ERROR_FIELD`, `ATTACH_CLEANUP`), structs and enums (`NEW_STRUCT`, `GET_FIELD`, `SET_FIELD`, `NEW_VARIANT`, `MATCH_VARIANT`, `GET_PAYLOAD`), switch matching (`MATCH_RANGE`, `MATCH_RANGE_EXCL`, `MATCH_TYPE`), maps (`NEW_MAP`, `ASSERT_MAP`, `ITER_INIT`, `ITER_TEST`, `ITER_ENTRY`), closures (`NEW_CELL`, `NEW_EMPTY_CELL`, `BOX_LOCAL`, `LOAD_CELL`, `STORE_CELL`, `PUSH_CELL`, `LOAD_CAPTURE`, `STORE_CAPTURE`, `PUSH_CAPTURE`, `MAKE_CLOSURE`), native calls (`CALL_NATIVE`), dynamic method calls (`CALL_METHOD_DYN`) and tasks (`AWAIT`).

A few more notes on how the compiler uses these:

- Existing opcodes have never changed meaning since version 2, so older bytecode keeps running.
- `in(name)` compiles to `READ_INPUT; STORE_LOCAL`, and the expression form compiles to `READ_INPUT; DUP; STORE_LOCAL`.
- An uninitialized declaration compiles to `NULL; STORE_LOCAL`.
- The compiler lowers `&&` and `||` to short-circuit jumps (`DUP`, `JUMP_IF_FALSE`, `POP`). `AND` and `OR` remain in the instruction set and are fully implemented in the VM.
- `POP` is implemented but currently unused by the compiler, because every statement leaves the stack empty.
- `Chunk::validate` runs before execution. It checks operand ranges (constants, locals, jump targets, type tags), the position table, and the terminating `HALT`.

### Bytecode format versions

| Version | What arrived |
|---|---|
| 4 | A function section after the top-level code. Files of versions 2 and 3 simply have none. |
| 5 | Loops, new string and array methods, and built-in functions. |
| 6 | `switch`, with `MATCH_RANGE` and `MATCH_TYPE`. |
| 7 | Error handling (`contain`, `recover`, `raise`, `ensure`). |
| 8 | Structs and enums. |
| 9 | Half-open ranges in `case` (`MATCH_RANGE_EXCL`). |
| 10 | Maps, with a table of map types. |
| 11 | Closures. |
| 12 | Methods (`CALL_METHOD_DYN`). |
| 13 | Async functions (`AWAIT`, plus an `async` flag on functions). |
| 14 | Long numbers: constants of tag 4 and default values of kind 6 hold a number kind and its text, type tags 18 to 29 name the four long types with their nullable and array forms, and `BUILD_ARRAY` can carry the new element types. |

The current format is version 14. The loader accepts versions 2 through 14.

### The `.argc` file layout

The `.argc` format is little-endian. The sketch below shows the original core of the layout, which later versions extend with their extra sections (functions, struct and enum tables, map types, and so on).

```
"ARGC" | version u16 | local_count u32 | const_count u32
constants: { tag u8 (0 Int i64, 1 Float f64 bits, 2 Bool u8, 3 Str u32-length + UTF-8) } ...
code_count u32
code: { opcode u8, [operand u32], line u32, column u32 } ...
```

Run `argon build`, then inspect the result with `Chunk::disassemble()` to get a listing like this:

```
0000  1:9      CONSTANT 0          ; Int(10)
0001  1:1      STORE_LOCAL 0
...
```

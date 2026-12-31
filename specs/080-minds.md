# 080 Minds

## Goal
What a character does next, in words a beginner can read and with next to no time per character. `thrust-minds` reads behaviour from a text and walks through it once per step. The crate is optional and depends on `thrust-core` alone.

## Text
```
mind guard {
    when health < 20 until health > 80 { flee }
    when can_see(player) { chase hit }
    choose {
        want 100 - food { walk_to("Kitchen") eat }
        want tired * 2 { sleep }
        want 5 { walk_to("Gate") wait 2 }
    }
}
```
- A block holds `when` parts and steps. In every step of the game the `when` parts are asked from top to bottom, and the first true one runs. If none is, the steps run one after the other. So what stands higher interrupts what stands lower, and an interrupted block starts again from its beginning.
- `until` keeps a part going until another condition is true, which stops a character from changing its mind at every step.
- `choose` asks what each `want` is worth, takes the highest above 0 and stays with it until it is done.
- `repeat 3 { }`, `wait 2`, `if a { } else if b { } else { }`. A mind that is through begins again.
- Every other word is a deed of the game, with or without values: `hit`, `follow(player, 3)`.
- `mood = 2` is short for `set(mood, 2)`. In a formula one `=` compares like `==`, as in ThrustScript, and `wait(2)` is the same as `wait 2`.
- A formula has `+ - * /`, `= == != < <= > >=`, `and or not`, brackets, numbers, `true`, `false` and questions to the game such as `health` or `near(door, 3)`. What stands right of `and` and `or` is asked only if it matters. Division by 0 gives 0.
- `//` and `#` start notes. At most 12 blocks inside each other and 16 `when` in a block.

## Use
- `read(text)` gives all minds of a file or an error `minds.text` with its line. `Formula::read` reads one formula, for links between values.
- The game implements `Host`: `value` answers a question, `act` does a deed and tells `Busy`, `Done` or `Failed`, `leave` is called for a deed that was interrupted. `fresh` is true in the first step of a deed.
- A deed that failed ends its block. A `when` that failed lets the next one run, and is tried again when that one is through or its condition was false in between.
- `Mind::resolve` calls the game once for every question and deed of a mind and keeps the number it answers in `Ask::id`, so the game compares numbers instead of names while it runs. `Formula::resolve` does the same for one formula. Without it the id is `UNRESOLVED`.
- `Mind::line` tells the line that a state is at, `Ask::line` where a question or deed stands.
- `State` is 14 numbers, can be copied, and is all that has to be saved. After a new text it still fits or starts again, it never breaks.

## Cost
`cargo run --release -p thrust-minds --example minds_cost` on a Core i7-12700K: 10 000 characters with this mind take 0.22 ms a step, 22 ns and 56 bytes each, without heap allocations.

## Acceptance
`cargo test -p thrust-minds`: order, interruption, `until`, failures, wishes, repeats, wrong texts with lines, and deep nesting refused.

# 075 Rules

## Goal
Decisions of a game that are easier to say than to program: quests, dialogues, crafting, who fights whom, what a character does next. `thrust-rules` takes facts from the game and rules from a text, in the way of Datalog, a small Prolog that always comes to an end. The crate is optional and depends on `thrust-core` alone. A program that does not use it does not grow.

## Text
```
war(orcs, humans).
war(A, B) :- war(B, A).
attacks(X, Y) :- near(X, Y), side(X, A), side(Y, B), war(A, B), health(X, H), H >= 20, not hidden(Y).
```
- Words that start small are names, words that start with a capital letter or `_` are variables, `_` alone fits anything. Names with other signs stand in `'quotes'`. Numbers are whole. `%` starts a note to the end of the line.
- Conditions are relations, `not` relations and the comparisons `< <= > >= = !=`. Order matters only between numbers. There is no arithmetic, the game counts and sets the result as a fact.
- A relation has one number of columns, at most 8. A rule has at most 16 variables. Every variable of the result, after `not` and in a comparison has to stand in an ordinary condition too.
- Rules may use their own result (`way(A, C) :- way(A, B), road(B, C).`), but not under `not`.

## Use
- `Rules::new(text, limits)`, then `relation(name, columns)` and `name(text)` give handles that stay valid. `undefined()` lists relations that no rule, fact or program knows, mostly misspelt ones.
- `put`, `remove`, `clear`, and `set`, which replaces the fact with the same first columns: `set(health, &[orc, 10.into()])`. `Value::Thing` holds the number of an entity.
- `solve` computes what follows. `has`, `rows` and `find` read it, `changed` and `appeared` tell what the last `solve` did, so a quest can end once.
- `explain` gives the facts and lines a result came from, as a tree that prints itself.
- `explain_missing` tells why something is not true: what each rule for it lacks, the rule that came furthest first, and the same again for what it lacks. The line is that of the rule. A fact that forbids it comes with its own reason. What waits for itself ends there. `explain_whole` is `explain` with the `not` conditions as well. Both look at no more than 96 parts and 65 536 steps and run only when they are called, `solve` knows nothing of them.
- `reload` takes a new text while the game runs and keeps facts, handles and results. A wrong text changes nothing.

## Design
Relations are ordered by what they need, and those that need each other share a level. `solve` skips each level whose inputs did not change. Inside a level only new rows meet the rules again.

Every relation remembers which rows came and went, up to an eighth of its size and eight more. While that holds for all inputs of a level, only the results that touch those rows are looked at:
1. A result that used a lost row, or a row that a new one now forbids, goes too, unless it still follows from rows that were derived before it. Asking for earlier rows keeps circles from proving themselves.
2. What went but follows in another way comes back.
3. New rows meet the rules.

With more changes the level is computed whole and compared with the last one. Both ways give the same rows, in an order that depends on the calls so far. Rows are found through small tables of chains, one for each set of known columns. Nothing depends on addresses or the order of a hash table: the same calls give the same rows in the same order.

## Errors
`rules.text` with the line, `rules.relation` for a wrong number of columns or setting a result, `rules.limit` for more than `Limits::facts` rows in a relation (65 536) or `Limits::work` steps in a `solve` (4 194 304). After such an error the next `solve` computes everything again.

## Cost
`cargo run --release -p thrust-rules --example rules_cost` on a Core i7-12700K, 1000 fighters, 5000 facts and 7 rules, median of 600 calls, against the version that computed every changed level whole:

| Fighters that moved and were hurt | Whole levels | Now |
|---|---|---|
| 1 | 0.27 ms | 0.002 ms |
| 10 | 0.27 ms | 0.011 ms |
| 100 | 0.27 ms | 0.22 ms |
| 1000 | 0.27 ms | 0.33 ms |

Nothing when nothing changed. No heap allocations once the tables have their size, 880 KiB. 

## Limits
Facts of which more than an eighth change in each frame cost a whole solve, so thousands of them belong into ordinary code. One thread.

## Acceptance
`cargo test -p thrust-rules`: ways through a graph of changing roads agree with a plain search over 400 rounds, each result can be explained, what is missing is named through several rules, 280 rounds of random changes give the same results, reasons and news as a fresh start, circles end, wrong texts name their line, limits hold.

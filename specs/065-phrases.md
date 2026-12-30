# 065 Phrases

## Goal
A game in any language: translators work in plain text files, grammar of numbers included, and the game asks by an index.

## Interface
`Phrases` in `thrust-text`, `languages` in `thrust-platform`.
```
# English
apples = {count} apple | {count} apples
greeting = Hello, {name}!
# Russian
apples = {count} яблоко | {count} яблока | {count} яблок
```
- `Phrases::new(NAMES, "en", text)` reads the first language, which steps in where another one has a hole. `change("ru", text)` switches at any time. `missing` lists the holes for a test of the game.
- `get(APPLES, &[("count", Value::Count(3))])` returns a text, `write` adds to one that is kept, without an allocation.
- `Value::Count` is a whole number and chooses the form. `Value::Number(number, decimals)` and counts are written with the separators of the language, `Value::Text` as it is.
- `form("ru", 5)` is the place of the form a number needs, `forms` lists them, for a game that keeps its own table.
- `Phrases::choose(&languages(), &["en", "de", "pt-BR"])` finds the best offer for the player's system, an equal language in another country included.

## Rules
- A line is `name = text`. `|` separates forms, `\` in front of `| { } \` takes them as letters, `\n` starts a new line, `#` a remark.
- A phrase has one form or as many as the language needs, in the order zero, one, two, few, many, other of Unicode CLDR. 13 rules cover about 60 languages, others follow the English one. A wrong number of forms is an error with its line.
- Names the game does not know are skipped, so files may be ahead of the game.

## Limits
- Forms for whole numbers only. No forms by gender, no dates.
- Android tells no language yet, the game has to offer a choice.

## Acceptance
Headless tests: forms of numbers for all rules, numbers with separators, holes, mistakes with their line, the choice of a language.

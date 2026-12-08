# Vendored crates

## taffy 0.16.1

[Taffy](https://github.com/DioxusLabs/taffy) (MIT, see `taffy/LICENSE`), as
published on crates.io, with one change: `TaffyTree` resolves `calc()`
values instead of treating them as 0. A calc handle points at a value whose
first field is the function that resolves it
(`src/tree/taffy_tree.rs`, `resolve_calc_value`); ngm makes those values
(`crates/ngm/src/dom/paint.rs`, `CalcBox`). Benches, tests and examples are
left out.

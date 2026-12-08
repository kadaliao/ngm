# Vendored crates

## taffy 0.16.1

[Taffy](https://github.com/DioxusLabs/taffy) (MIT, see `taffy/LICENSE`), as
published on crates.io, with these changes:

- `TaffyTree` resolves `calc()` values instead of treating them as 0. A calc
  handle points at a value whose first field is the function that resolves
  it (`src/tree/taffy_tree.rs`, `resolve_calc_value`); ngm makes those
  values (`crates/ngm/src/dom/paint.rs`, `CalcBox`).
- A leaf's aspect ratio sets its height only when the height is otherwise
  unknown (`src/compute/leaf.rs`). As published, a picture in a block with
  both `width` and `height` given came out as tall as its own proportions
  said, not as tall as `height`.
- A replaced element (a picture) with a percentage `width` adds nothing to
  the min-content width of a box sized to its content, as in Chromium
  ([css-sizing-3](https://drafts.csswg.org/css-sizing-3/#min-content-zero)):
  the percentage resolves against zero before the aspect ratio can carry a
  `height` across. As published, Taffy carried the height across first, so
  an `<img style={{width: "100%", height: 300}}>` in a `1fr` grid column
  widened the column to the picture's proportions. Changed where grid items
  (`src/compute/grid/types/grid_item.rs`, `minimum_contribution`), flex
  items (`src/compute/flexbox.rs`, `generate_anonymous_flex_items`) and
  block children (`src/compute/block.rs`,
  `determine_content_based_container_width`) are sized.

Benches, tests and examples are left out.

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
- A flex item whose cross size is a sizing keyword (`width: min-content`
  in a column, `height: fit-content` in a row…) is measured at that size
  when its flex basis is found (`src/compute/flexbox.rs`,
  `determine_flex_base_size`). As published, the keyword was resolved only
  for the cross size afterwards, so a column's `width: min-content` item
  was as narrow as its narrowest word but only one line tall.
- A stretched flex item's cross size is given when its flex basis is
  measured only where it is definite: in a single-line container with a
  definite cross size (`src/compute/flexbox.rs`,
  `determine_flex_base_size`; [css-flexbox-1](https://www.w3.org/TR/css-flexbox-1/#definite-sizes)).
  As published, it was the room the container had in any case, so a
  `<canvas width={400} height={200}>` in a wrapping row 300px tall, or in
  a row of no height given with 400px below it, was 600 or 800 wide
  through its proportions; in Chromium it is 400.
- A grid can be given its columns' widths by the caller (`Style::table_columns`,
  `TableColumns` in `src/style/grid.rs`; read in `src/compute/grid/mod.rs`):
  the table's narrowest and widest widths, the gaps between columns, and a
  function from the width the columns share to each column's width. When
  set, the grid's columns are those fixed widths, worked out from the grid's
  own width when it has one, else from what it is laid out at (the narrowest
  at min-content, the widest at max-content, the room it has up to the widest
  otherwise), never under the narrowest. ngm lays tables out as grids this
  way (`crates/ngm/src/dom/table.rs`), with Chromium's table algorithm for
  the widths.

Benches, tests and examples are left out.

## vello_shaders 0.12.1

[Vello](https://github.com/linebender/vello)'s shaders (MIT or Apache-2.0,
see `vello_shaders/LICENSE-MIT` and `LICENSE-APACHE`; the shaders also
under the Unlicense), as published on crates.io, with these changes:

- Curves are flattened to within 0.05px, not 0.25px (`shader/flatten.wgsl`,
  the two `tol`). The line segments lie inside a convex curve, so a coarse
  tolerance made every curved edge lighter than its true coverage: an
  edge pixel of a 10px circle came out 0.87 covered where exactly it is
  about 0.95, and Chromium's edges are a little fuller than exact.
  Measured against Chromium: Features 0.69 to 0.65, Typography 1.50 to
  1.46, Type 2.45 to 2.40, Showcase 1.43 to 1.38 (mostly glyph edges).
  No difference in render time was measurable.
- A fill can bend its coverage, as Chromium's Skia bends a glyph's mask
  on macOS (`bend` in `shader/fine.wgsl`, and in `src/cpu/fine.rs`). Four
  reserved bits of the style's flags (`STYLE_FLAGS_COVERAGE_MASK`) name
  how; `flatten` passes them on in the draw's flags, `coarse` in the fill
  command's `size_and_rule` (the segment count now starts at bit 5), and
  `fine` bends each pixel's area after the fill. Tiles a path covers
  whole (`CMD_SOLID`) are left alone: every bend keeps 1 at 1.
- Gradients are drawn as Chromium's Skia draws them, measured
  (`shader/fine.wgsl`, `ramp`, `dither`). A gradient's row in the ramp
  texture holds its stops (offset, color as 8-bit sRGB, alpha as a float;
  up to 170), not 512 samples: each pixel's color is mixed from the two
  stops around it at its center, unrounded (premultiplied, or straight
  for a canvas's gradient). Then it is dithered as Skia dithers it: an
  8×8 ordered matrix, (2m − 63) / 128 of a level, kept within the alpha.
  The matrix starts at the raster tile's corner (`Config::dither`,
  `dither_rows`: Chromium's tiles are bands as wide as the page, of a
  height that grows with it, overlapping a pixel), or at a layer's (below).
  With the samples, Steep's colors were up to 4 levels off; undithered,
  every gradient was a level off on half its pixels. A thread finds the
  two stops around its first pixel's `t` once and keeps them (`seg_*`)
  for the pixels after it that fall between the same two, which is
  nearly all: read again for each pixel, a gradient over the whole frame
  took more GPU time than everything else in it. The stops are found by
  a binary search.
- A layer can be one of Chromium's (`CMD_BEGIN_CLIP` carries its blend
  word; `coarse` writes it). Its parameters are in a row of the ramp
  texture, named in the blend word's top bits: where its dither starts
  (its corner, or the tile's, less an outset), and its color steps
  (`LayerColor`: matrices, and tables of 256 bytes for red, green and
  blue and for alpha). Its content is held in 8 bits at `CMD_END_CLIP`,
  unpremultiplied, changed by each step in turn (a matrix clamped after
  it, a table read at the nearest byte), then premultiplied and held in
  8 bits again, put down, and the result held in 8 bits. `src/cpu/coarse.rs` writes the
  blend word too (the CPU fine stage doesn't do layers).
- The fine stage comes in two permutations (`shader/permutations`):
  `fine_exact` (`#ifdef exact`) has the raster layers and gradients as
  above; `fine_area` reads no layer row and keeps no stops between
  pixels, and every pixel is drawn faster for its fewer registers. It
  draws a gradient from the colors sampled after its stops (2048 a row,
  premultiplied 8-bit, `ramp_cache.rs`), mixing the two around a pixel:
  two reads where finding the stops is a chain of them that a whole SIMD
  group waits on when one pixel crosses a stop (a third of the GPU's
  time in Dense). It dithers once, as it writes a pixel, from the
  target's corner, when the frame has a gradient (`ConfigUniform::dither`
  says so there): under half a level, so a whole level stays put. Each
  gradient dithered as above cost 5% of the GPU's time; a bit kept for
  the pixels a gradient touched, 11% (the shader is at the edge of a
  register step).
- `fine_area` comes in eight permutations more, by what a scene draws
  (`image`: pictures; `blend`: blend modes other than source over, and
  luminance masks; `rare`: sweep gradients and bicubic pictures), and
  `fine_exact` has all of them. Code a scene never runs still costs:
  with it all, the shader took 75% longer on a frame of gradients, text
  and shadows; over whole renders the GPU's time fell by 18 to 28% with
  pictures or video too, 2 to 15% with blend modes. Without `blend`, a
  layer is put down source over.
- Nearest-neighbor image sampling (`IMAGE_QUALITY_LOW` in
  `shader/fine.wgsl`) rounds the coordinate to 1/256 of a texel first, as
  a GPU's sampler takes it: a pixel center that is a rounding error short
  of a texel's edge (a picture at 0.3 from 500.4: 16.99999) is in the
  next texel, as in Chromium, not every third column off.

## vello 0.12.1 and vello_encoding 0.12.1

[Vello](https://github.com/linebender/vello) (MIT or Apache-2.0, see
`vello/LICENSE-MIT` and `LICENSE-APACHE`), as published on crates.io, with
its working buffers checked (changes marked `ngm:`):

- Vello's bump allocated buffers (tiles, line segments, tile commands…)
  have sizes picked by hand, and Vello doesn't look whether a frame fits:
  a stage that runs out leaves the frame blank or with shapes missing,
  and `segments` isn't even checked by the shaders. `render_to_texture`
  now downloads the bump counters with each render (as Vello's own robust
  path does, in the same submission), and `Renderer::verify` reads them
  once the GPU is done: if any buffer was short, the room is made a
  quarter more than it needed (twice as much where a stage ran out
  without saying), and it says to render again (`vello/src/lib.rs`).
- `RenderConfig::with_room` and `BufferSizes::with_room` make the buffers
  at least that big (`vello_encoding/src/config.rs`); `Render::room`
  carries it there (`vello/src/render.rs`). They start at an eighth of
  Vello's sizes, the tile commands at 64 words a tile and 2 MB more:
  about 22 MB a renderer at 1080p, where Vello's took 165 whatever the
  scene, and a frame that needs more is drawn again.
- What coarse writes when the tile commands run out can't be followed:
  it jumps to word 0 (`alloc_cmd`), and fine, following that, went round
  for ever, holding the GPU at 100% after the process was killed. Fine
  now stops a tile at a jump to 0, at more jumps than the buffer has
  blocks, and at a tag it doesn't know (`default`, which didn't move on
  either) (`vello_shaders/shader/fine.wgsl`).
- The engine keeps the index of its last submission, to wait for it alone
  (the queue is shared with other threads), and lends downloads out and
  takes them back into its pool (`vello/src/wgpu_engine.rs`).
- A recording's dispatches go in one compute pass until a command records
  into the encoder (a copy, a clear): on Metal each pass is an encoder,
  and making them took a tenth of a drawing thread's time. Images freed
  (the gradient ramps, the picture atlas) are kept, up to eight, to be
  used again: destroying a texture waits for every thread recording on
  the device (`wgpu_engine.rs`, `new_image`).
- The glyph cache prunes when it has doubled since the last prune, or
  every 64 resolves; Vello pruned every resolve once it held 256 glyphs,
  which text changing size each frame keeps it above
  (`vello_encoding/src/glyph_cache.rs`).
- Gradients: `RenderParams::dither` turns the dither on and gives the
  height of the raster tiles (`ConfigUniform::dither`, `dither_rows`);
  the ramp cache writes stops instead of samples (`make_ramp`), and keeps
  rows of words for layers too (`RampCache::add_words`).
- `Render::exact` picks `fine_exact` for a scene that has raster layers
  or is dithered, `fine_area` for any other (`vello/src/render.rs`,
  `FullShaders::fine_exact`); for `fine_area`, `ConfigUniform::dither`
  is whether the scene has a gradient. `Render::fine` picks which of the
  eight `fine_area` shaders from the scene's draw tags, its pictures'
  quality and its layers' blend words (`render.rs`, `fine`).
- `Scene::push_raster_layer` pushes a layer as Chromium's raster makes
  one (above): its dither's corner and outset and its color matrix go in
  a `Patch::Layer` (`vello_encoding/src/resolve.rs`), which the resolver
  turns into a ramp row and puts in the begin clip's blend word
  (`DrawBeginClip::LAYER_ROW_SHIFT`).

And for text drawn as Chromium draws it on macOS:

- `DrawGlyphs::coverage` sets how a run's glyphs are bent (above); the
  glyph cache puts it in each glyph's style (`GlyphRun::coverage`,
  `vello_encoding/src/glyph_cache.rs`).
- `FontEmbolden::frame` and `shift` grow a glyph's outline by a box
  instead of kurbo's ellipse (`vello_encoding/src/expand.rs`): its
  Minkowski sum with the box, in the space the frame takes the glyph to
  (the page's pixels), cut where it runs level or upright and each piece
  moved by the corner farthest out. Exact, as only translations are
  involved; both are in the glyph cache's key.
- `set_outline_source` gives the glyph cache somewhere to get outlines
  skrifa can't read (`OutlineSource`): ngm asks CoreText for Apple's
  `hvgl` glyphs (PingFang UI, which the system font falls back to for
  Chinese).
- A picture glyph (Apple Color Emoji) takes the run's glyph transform in
  the glyph's space (y up, about its origin), as an outline does; it was
  taken in the picture's pixels, about its bottom corner, so a slant
  moved it sideways and a quarter turn turned it the wrong way
  (`vello/src/scene.rs`).
- A dashed stroke's path is put in order after kurbo's `dash`
  (`closed_in_order`): kurbo 0.13.1, where one dash covers a whole
  closed subpath (a circle with `stroke-dasharray` its circumference or
  more), puts the `ClosePath` before the last segment, which drew a
  chord across the circle (`vello/src/scene.rs`).

## parley_engine 0.14.0

[Parley](https://github.com/linebender/parley)'s shaping engine (MIT or
Apache-2.0, see `parley_engine/LICENSE-MIT` and `LICENSE-APACHE`), as
published on crates.io, with seven changes (marked `ngm:`):

- Text is shaped in 64ths of a font unit (`shape::subunits_per_em`),
  not font units. harfrust rounds each scaled advance; in font units a
  variable font's advance, which HVAR makes fractional (Noto Sans' `n`
  at `wdth` 87.5 is 558.6), became a whole unit (559), where Chromium
  keeps it (measured: ten of them are 5586.05 at 1000px). Lines of
  interpolated instances drifted by up to half a pixel.
- Blink on macOS gives Times, Helvetica and Courier more ascent than the
  fonts say: 15% of their ascent and descent, each rounded at the size,
  rounded (`SimpleFontData::PlatformInit`). Being whole pixels at each
  size, it can't be patched into the font once; ngm marks its copies of
  the three (`ngm!` in reserved fields of `hhea`), and
  `FontMetrics::from_harfrust_font` adds it for marked fonts
  (`src/shape/shaped_text.rs`, `blink_raised`).
- Vertical text, as Blink sets it (`src/shape/mod.rs`, `Vertical`). Two
  marks among a run's font features, which never reach harfrust: `ngmU`
  shapes the run upright, top to bottom (so `vert` applies), with
  Blink's vertical metrics (`vmtx`, `VORG`; a font without them advances
  each glyph by its ascent and descent, each rounded, its origin that
  ascent down), each glyph placed from its vertical origin
  (`ShapedRun::upright`); `ngmC` sets the run about the central
  baseline: its ascent and descent are each half its height, unrounded
  (`FontMetrics::central`), and its sideways glyphs are moved down to
  their alphabetic baseline (`ShapedRun::shift`).
- Fullwidth punctuation trimmed, as Blink's `HanKerning` does
  (`src/shape/han.rs`, ngm's own): what a font's brackets, quotes and
  dots are is read from its glyphs' ink, and where two meet (`（「`,
  `」，`) one is shaped with `halt` (`vhal` upright) on it alone, if the
  font has the feature. The shaper and reshaper ask `han::trims` which
  characters of a run to trim, with the characters around it (not the
  one before at a line's start; with `trim`, the run's last too, for a
  line end), and mark the place before each unsafe to break, so a line
  starting or ending there is reshaped. `chws`/`vchw` are turned on as
  Blink turns them on; a font with them trims only at the run's edges.
  Two marks among the font features: `ngmS` (`space-all`) trims
  nothing, `ngmW` (a canvas's text, which Blink shapes a word at a time)
  trims nothing across a word's end. harfrust's `Feature::new` takes a
  range's end as inclusive but applies it as exclusive: a feature on
  `i..i + 1` is on nothing, so `han::on` gives `i..=i + 1`.
- Lines broken by Unicode 17's rules (`src/analysis.rs`, ICU4X's
  `new_17_for_non_complex_scripts`, behind its `unstable` feature), as
  Chromium's ICU breaks them: the published one used older rules, with
  no break beside a quotation mark between Chinese characters (`晓”夜`;
  LB19a).
- `shape::is_cjk` is Blink's `IsCjkIdeographOrSymbol` (all of its
  tables now), for ngm's skip-ink too.
- `Reshaper::hyphen` is the hyphen a line broken at a soft hyphen ends
  with: U+2010 where the font of the run there has it, else `-`, as
  Blink's `HyphenString` chooses it.

## parley 0.14.0

[Parley](https://github.com/linebender/parley) (MIT or Apache-2.0, see
`parley/LICENSE-MIT` and `LICENSE-APACHE`), as published on crates.io,
with six changes (marked `ngm:`):

- Lines start where the lines above end, as in Blink, whose line boxes
  are in 1/64 px, also when quantizing (`src/layout/line_break.rs`).
  Rounding each line's top, as published, put every other line of
  `line-height: 27.5px` text 1px off Chromium's wherever the text didn't
  start on a whole pixel. What is drawn puts the baseline on a whole
  pixel in the page.
- Vertical text (see parley_engine above): metrics about the central
  baseline aren't rounded again (`FontMetrics::central`, in
  `layout/style_metrics.rs` and `style/mod.rs`), and a run says whether
  it is set upright and how far its font's alphabetic baseline is from
  the central one (`Run::upright`, `Run::shift`).
- A closing bracket or quote that overflows a line fits trimmed to half
  its width, when the line can end after it (`BreakLines::trimmed_end`,
  as Blink's `ShapingLineBreaker` does): it goes on the line, which ends
  there (the next line starts after it, unless the text ends with it),
  and is reshaped with its end trimmed (`LineState::trim_end`,
  parley_engine's `Reshaper::measure_end_trimmed`).
- Fonts are picked by the platform when one is set (`set_platform`,
  `Platform`, in `src/shape/mod.rs`): a cluster no font of the family
  list has asks it for a font from the list's first (fontique's own
  fallback by script ignores the list), a list with no font asks it for
  its standard font (`standard`, also for the line's strut in
  `layout/style_metrics.rs`), and it says what is synthesized on each
  font chosen (fontique's own rules aren't Chromium's). Emoji keep
  fontique's.
- `GlyphRun::positioned_glyphs_at` gives each glyph with where its
  cluster starts in the text (`src/layout/line.rs`, `run.rs`).
- Lines broken at soft hyphens as Blink breaks them
  (`src/layout/line_break.rs`, `data.rs`). A line ending at one is
  reshaped with a hyphen in its place (`LineState::hyphen_end`,
  parley_engine's `Reshaper::hyphen`), and one that fits only without
  it is broken again in the width less the hyphen (`hyphen_overflows`).
  `Layout::set_hyphen_points` says which lines each soft hyphen put by
  hyphenation may end (`HyphenPoint`: by where the line starts, as Blink
  hyphenates what is left of a word on a line starting inside it, and a
  paragraph's last word only on a line it starts). Content widths count
  the hyphen at a word's own places, and only there. `Line::hyphen` and
  `LineBreakData::hyphen` are the hyphen's advance.

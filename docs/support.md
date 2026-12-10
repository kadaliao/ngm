# What's supported

**English** · [简体中文](support.zh-CN.md)

What ngm draws, in detail, and what stops a render. For how to use ngm, see
the [guide](guide.md).

Each area has a test: a composition in [`bench/`](../bench) that draws
every case, rendered by ngm and by Chromium (through Remotion's render)
and compared pixel by pixel (`python3 bench/compare.py <Composition>`), to catch anything out of place,
missing or the wrong color; ngm doesn't aim to match Chromium pixel for
pixel. The current difference for each is in
[the table in DEVELOPING.md](DEVELOPING.md#checking-against-chromium).

- [Styles and the cascade](#styles-and-the-cascade)
- [Layout](#layout)
- [Boxes](#boxes)
- [Text](#text)
- [Effects](#effects)
- [Lists and generated content](#lists-and-generated-content)
- [Pictures](#pictures)
- [Inline SVG](#inline-svg)
- [Canvas](#canvas)
- [Video and sound](#video-and-sound)
- [The page from code](#the-page-from-code)
- [What stops a render](#what-stops-a-render)
- [Tests](#tests)

## Styles and the cascade

- Sheets from CSS files, CSS modules, `<style>` elements, `<link
  rel="stylesheet">` (in a component, or added to `document.head` by code),
  rules code writes into a sheet (`insertRule`, as styled-components and
  emotion do), Tailwind 3 and 4, and inline styles. A sheet that is linked
  or imported and can't be had stops the render.
- Selectors: `:is`, `:where`, `:not`, `:has`, `:nth-child`, attributes,
  combinators; specificity, `@layer`, `!important`, nesting, `@media`
  (against the video's size), `@supports`, `@import`, `@property`.
- Colors: names, hex, `rgb()`, `hsl()`, `oklch()`, `color-mix()` and the
  rest; `calc()`, `min()`, `max()`, `clamp()`; custom properties and `var()`.
- Lengths in `px`, `em`, `rem`, `%`, the viewport's units (`vw`, `vh`,
  `vmin`, `vmax`, and their `s`, `l` and `d` forms), `pt`, `pc`, `in`,
  `cm`, `mm`, `Q`, and the font's `ch` and `ex` as Chromium measures them.
  The others (`lh`, `cap`, `ic`, `cqw`…) stop the render.
- CSS that Chromium drops (a misspelled value, an unknown function) is
  dropped the same way; which values Chromium takes is checked against
  Chromium itself.
- CSS animations (`@keyframes`, `animation`), on the video's clock: the
  seconds since the start of the `<Sequence>` an element is in. Timing
  functions (`steps()`, `linear()`, per keyframe too), delays, counts,
  directions, fill modes, `paused`; values interpolated as CSS has it
  (lengths, colors, transforms, filters, shadows, `clip-path`…), and in
  `<svg>` and on `::before` and `::after` too. `animation-timeline` and
  `animation-composition` other than `replace` stop the render, as do
  animations on `<html>` or `<body>` and in an SVG file used as a
  picture.

## Layout

- Block, flexbox and grid ([Taffy](https://github.com/DioxusLabs/taffy));
  grids placed by name (`grid-template-areas`, named lines, the `grid` and
  `grid-template` shorthands); `order`.
- `position` relative, absolute and fixed, each placed in its containing
  block as in a browser; `z-index` and stacking contexts, painted in a
  browser's order.
- Margins, padding, borders, `box-sizing`; sizes by content
  (`min-content`, `max-content`, `fit-content`, `stretch`), in `min-width`
  and `max-width` too, `min-` and `max-` sizes, `aspect-ratio`; `min()`,
  `max()`, `clamp()` and `calc()` in all of them; `display: none` and
  `contents`.
- `inline-block`, `inline-flex` and pictures standing in lines of text, with
  `vertical-align`.
- Floats (`float: left` and `right`, Tailwind's `float-left`) with text
  wrapping around them, line by line, paragraphs after them too; `clear`;
  drop caps (a floated `::first-letter`); boxes that hold their floats
  (`display: flow-root`, `overflow: hidden`, flex and grid items).
- Tables, as `<table>` or `display: table` and the rest: column widths by
  Chromium's algorithm (`table-layout: auto` and `fixed`, `colspan`,
  `rowspan`, `<col>` widths), `border-spacing`, `border-collapse`
  (solid borders, the winner of each edge as Chromium picks it),
  `vertical-align` in cells, row and row-group backgrounds, `<thead>`
  first and `<tfoot>` last; `inline-table` in a line. KaTeX's formulas,
  which are laid out with tables.
- Multiple columns (`columns`, `column-count`, `column-width`,
  `column-gap`): the content broken between lines and boxes and
  balanced as Chromium balances it (`orphans`, `widows`, `break-inside:
  avoid`), or filled to the height (`column-fill: auto`); `column-rule`
  in every style; a box broken across columns is sliced.
- Relatively positioned inline elements (`<span style={{ position:
  "relative", top: -4 }}>`), moved where they are in the line.
- Boxes positioned absolutely inside a line of text (a badge, a bar under
  a word, a highlight behind it): where they would have been in the
  line, or placed against the relatively positioned inline element they
  are in; with a z-index, that element is a stacking context.
- A composition's children are flex items in a column as big as the video,
  as in Remotion.
- Where elements are, read from code as Chromium gives it:
  `getBoundingClientRect()` and `getClientRects()` (transforms in; an
  inline element's lines), `offsetLeft`, `offsetTop`, `offsetWidth`,
  `offsetHeight`, `offsetParent`, `clientWidth`, `clientHeight`,
  `scrollWidth`, `scrollHeight`; `ResizeObserver`, told before the frame
  is drawn. An SVG shape's `getTotalLength()`, `getPointAtLength()` and
  `getBBox()`.

## Boxes

- Backgrounds: colors, gradients (linear, radial and conic, repeating or
  not, with transition hints) and pictures, sized, placed and tiled
  (`background-size`, `-position`, `-repeat`).
- Borders of every style (solid, dashed, dotted, double, groove, ridge,
  inset, outset, shaded as Chromium shades them), per-side colors and
  styles; `border-radius` (elliptical too).
- `box-shadow` (inset too); `outline` (every style) and `outline-offset`;
  `overflow: hidden`.
- Edges snapped to whole pixels where Chromium snaps them.

## Text

- Runs of text with inline elements (`<b>`, `<span style>`…) in one
  paragraph, those with backgrounds, borders or padding too.
- Font family, size, weight, style; `line-height`, `letter-spacing`,
  `word-spacing`, `text-align`, `text-indent`, `text-transform`,
  `white-space`. Lines are where Chromium puts them, to 1/64 of a pixel.
- Lines broken where Chromium breaks them (not after the `/` of a URL),
  with `word-break`, `overflow-wrap`, `line-break` and `text-wrap: balance`
  or `pretty` (evened out as Chromium evens them).
- Hyphenation: lines broken at soft hyphens (`&shy;`, U+00AD) end with a
  hyphen, and `hyphens: auto` breaks words where Chromium on macOS does,
  in the element's language (`lang`; English when none is given), with
  `hyphenate-limit-chars`.
- `text-decoration`: underline, overline and line-through; solid, double,
  dotted, dashed and wavy; color, thickness and `text-underline-offset`;
  broken around descenders.
- `text-shadow`, `-webkit-text-stroke` (with `paint-order`),
  `text-overflow: ellipsis`, `-webkit-line-clamp`, `background-clip: text`.
- OpenType features: `font-variant-numeric` (`tabular-nums`…),
  `font-variant-ligatures`, `font-kerning`, `font-feature-settings`;
  `font-stretch`; variable fonts' axes (`font-variation-settings`).
- Fonts fall back as Chromium's do on macOS, and bold and italic are made
  up where a font has none, as Chromium makes them.
- Glyphs are rasterized as Chromium's Skia does on macOS, so text has the
  same weight and the same edges.
- Chinese and Japanese:
  - vertical text (`writing-mode: vertical-rl`, `sideways-rl`,
    `sideways-lr`, and `vertical-lr` in one line), characters set upright
    with the fonts' vertical forms and metrics (`text-orientation: mixed`
    or `upright`);
  - fullwidth punctuation trimmed as Chromium trims it
    (`text-spacing-trim: normal` or `space-all`).

## Effects

- `opacity`; `transform`, `translate`, `rotate` and `scale` with
  `transform-origin`.
- 3D: transforms flattened onto the page as Chromium does, or seen in
  perspective (the parent's `perspective` and `perspective-origin`, or
  `perspective()`); boxes sharing one 3D space with `transform-style:
  preserve-3d`, drawn back to front; `backface-visibility`.
- `filter`: `blur`, `drop-shadow`, `brightness`, `contrast`, `saturate`,
  `grayscale`, `sepia`, `invert`, `hue-rotate`, `opacity`; an SVG filter
  by `url(#id)`, with what ngm draws of SVG filters (below), a blur of
  its own amount each way too (`stdDeviation="0 8"`, a motion blur),
  alone or in a list with the functions (`url(#a) blur(2px)`).
- `backdrop-filter` with the filter functions (frosted glass,
  `backdrop-blur` in Tailwind): what is behind the box, its edges
  mirrored, turned and scaled with it, under its background and inside
  its opacity.
- `mix-blend-mode` (every mode) and `isolation`; `background-blend-mode`,
  each background layer blended with the ones under it and the color.
- `clip-path` with `inset()`, `rect()`, `xywh()`, `circle()`, `ellipse()`,
  `polygon()`, `path()` and boxes.
- Masks: `mask-image` with gradients or pictures, `mask-size`,
  `-position`, `-repeat`, `-origin`, `-clip`, `-composite` and `-mode`, the
  `mask` shorthand, and the `-webkit-` names.
- Gradients in any color space (`in oklab`), dithered as Chromium dithers
  them.

## Lists and generated content

- `::before` and `::after` with `content` (strings, `attr()`, quotation
  marks, `<q>`'s too, in the marks of the element's `lang`: 「」 for
  `zh-Hant` and `ja`, «» for `fr`, „“ for `de`…), laid out like any element: inline, as blocks, flex
  or grid items, positioned overlays.
- Counters: `counter-reset`, `counter-increment` and `counter-set`, read
  by `counter()` and `counters()` (nested numbering such as 2.1.3) in
  `::before`, `::after` and `::marker`, in the counter styles markers
  have; the list-item counter too.
- `::first-letter`: a block's first letter with the punctuation around
  it, wherever it is (in a span, the block's first paragraph, what
  `::before` adds), with what Chromium applies there: fonts, colors,
  backgrounds, borders, padding, margins, decorations, shadows, `float`
  (a drop cap, when the letter is straight in its block).
- List markers placed and sized as Chromium draws them: discs, circles and
  squares, numbers in CSS's predefined counter styles (decimal, roman,
  alphabetic, Greek; Chinese, Japanese and Korean numbers such as
  `simp-chinese-informal`'s 十一、 and `cjk-decimal`; kana; Arabic,
  Persian, Devanagari, Thai and other scripts' digits; Hebrew, Armenian,
  Georgian, Ethiopic) with their suffixes, and strings, outside or
  inside the item, numbered by the list's `start`
  and `reversed` and the items' `value`, styled by `::marker` (Tailwind's
  `marker:`).

## Pictures

- `<img>` with `object-fit`, `object-position` and `image-rendering:
  pixelated` (or `crisp-edges`).
- PNG, JPEG, WebP, GIF, AVIF; scaled up bilinearly, shrunk from copies
  halved as often as fits, as Chromium does.
- SVG files drawn as vectors, in an `<img>` or as a background or mask
  picture, sized and fitted as Chromium does.

## Inline SVG

- Shapes, paths, groups, nested viewports, transforms; strokes with caps,
  joins, miters and dashes (`pathLength` too, for lines that draw
  themselves), `vector-effect="non-scaling-stroke"`; `paint-order`;
  `mix-blend-mode` and `isolation` on the elements in it.
- Linear and radial gradients (with focal points), `<pattern>` fills,
  clip paths (a `<clipPath>`, or a CSS shape such as `inset()` in the
  element's stroke, fill or view box), masks, `<use>`, `<symbol>` and `<image>`; what `url(#id)`
  and `<use>` name can be in another `<svg>` of the page (a hidden one
  of defs too), as in Chromium.
- Markers (arrowheads, dots at vertices) on paths, lines, polylines and
  polygons: turned with the path (`orient="auto"`,
  `auto-start-reverse`, an angle), scaled by the stroke or in user
  units, cut to their box or not, `context-fill` and `context-stroke`
  (in what a `<use>` draws too), `paint-order: markers`.
- Text with `<tspan>`s, each placed (`x`, `y`, `dx`, `dy`: lines,
  superscripts) or not, `text-anchor` and `dominant-baseline`, with its
  font's features (`tabular-nums`…) and variation settings;
  `xml:space="preserve"`.
- Filters: blurs (each way its own amount, too), glows and shadows
  (`feDropShadow`, the same made of primitives, Figma's, several under
  one picture), inner shadows (Figma's), color
  matrices (the gooey look's threshold too), `feComponentTransfer`
  (posterizing, duotones, the gooey look, alpha turned inside out as
  lottie-web's inverted mattes do), `feMorphology` (thicker and thinner; outlines, glows with a
  spread), CSS's filter functions;
  `feTurbulence`'s noise for film grain and paper, as it is or through
  color matrices, floods, merges and `feBlend`'s modes; lit by
  `feDiffuseLighting` and `feSpecularLighting` (distant, point and spot
  lights) for crumpled paper, stone and relief; `feDisplacementMap`
  by noise or a flood (ripples, heat haze, torn edges, glitches, a
  sticker's torn border under the picture).
- Style sheet rules and Tailwind classes on the elements in it; CSS
  transforms about `transform-origin`.

## Canvas

`<canvas>` with its 2D context:

- Paths (arcs, curves, `roundRect`, `Path2D`, SVG path data too), fills and
  strokes (caps, joins, miters, dashes), transforms.
- Linear, radial and conic gradients, clips, `globalAlpha` and the
  composite operations.
- Patterns (`createPattern` of a picture or a canvas, each repetition,
  `setTransform`) and shadows (`shadowBlur`, `shadowColor`,
  `shadowOffsetX`/`Y`), for fills, strokes, text and pictures.
- Text: `fillText` and `strokeText` (with `textAlign`, `textBaseline`,
  `maxWidth`, `letterSpacing`; in a color, a gradient or a pattern; a
  stroke with its `lineWidth`, `lineJoin` and `miterLimit`) and
  `measureText`, whose numbers are Chromium's to the font unit.
- Pictures: `drawImage` of a `new Image()`, an `<img>`, another canvas or an
  `OffscreenCanvas`, whole or in part, with `imageSmoothingEnabled` and
  `imageSmoothingQuality`, sampled and shrunk as Chromium draws them.
- Video frames (`onVideoFrame` of `<OffthreadVideo>` and `<Video>`, in
  Chromium's colors for each).
- `filter`, with every CSS filter function.
- Pixels: `ImageData`, `createImageData` and `putImageData` (a part of the
  pixels too; they replace what was there, the transform, clip and
  `globalAlpha` left out, as in a browser), and reading them back:
  `getImageData` and `toDataURL` (PNG or JPEG) draw the canvas and read
  it, so particles sampled from text or a picture, filters written a
  pixel at a time, and a canvas shown as an `<img>` work.

A picture set as `src` is read at once (one that can't be had stops the
render) and its `load` fires on the next turn, an `<img>`'s `onLoad` too.

## Video and sound

See the [guide](guide.md#video-and-sound): `<Video>`, `<OffthreadVideo>` and
`<Audio>`, with Remotion's colors and Remotion's mix.

What ngm writes ([Output](guide.md#output)): H.264 or HEVC in MP4,
ProRes or HEVC in a `.mov`, GIFs, PNG frames and stills; with sound in
AAC. With `--transparent`: ProRes 4444, HEVC with alpha, GIFs, PNGs. Not
VP8 or VP9 (WebM), AV1 or audio alone: asked for by the path or
`--codec`, they are an error.

## The page from code

Code sees the page as a browser's, for what libraries reach for:

- Elements through refs, their attributes and inline style live; the tree
  (`children`, `childNodes`, `parentNode`, siblings), `querySelector()`
  and `querySelectorAll()`, `matches()`, `closest()`,
  `getElementById()`; elements, text and fragments made and moved.
- HTML given as a string (`dangerouslySetInnerHTML`, `innerHTML`),
  parsed as Chromium parses it: what KaTeX, shiki, highlighters and
  markdown make. Scripts in it aren't run.
- `getComputedStyle()`: `width`, `height`, padding and borders as laid
  out, and keywords, numbers, colors (as `rgb()`), lengths (in px) and
  custom properties as the cascade has them.
- The window as a page the video's size: `innerWidth`, `innerHeight`,
  `devicePixelRatio` (1), `matchMedia()` (light mode, no reduced
  motion), `navigator`. Listeners are taken and never called: nothing
  is resized, scrolled or clicked.
- Portals (`createPortal`) render into the element given. What code adds
  to `document.body` is laid out after the composition, as in the page:
  drawn where it is placed on the frame; an element put far off it to
  measure text with isn't seen.
- Text hidden for screen readers (`clip: rect(0 0 0 0)` or `clip-path:
  inset(50%)` on an absolutely positioned box, KaTeX's MathML) isn't
  drawn.
- `XMLHttpRequest`, on the same requests as `fetch()`; an SVG
  `<image>`'s `load`, as an `<img>`'s; namespaced attributes
  (`setAttributeNS`); `getComputedTextLength()` of SVG text, in a
  `<defs>` too. Lottie animations play through lottie-web, its SVG or
  canvas renderer ([guide](guide.md#lottie)).
- Code that catches an error ngm raised for something it can't do
  (lottie-web catches whatever its frames throw) doesn't hide it: the
  frame stops with it all the same.

## What stops a render

These stop the render with an error that names what and where. Most are
planned, except what is Remotion's (under Code): ngm keeps Remotion's
core API and doesn't follow it further. None is drawn wrong instead.

**Layout and CSS**

- `subgrid`, `masonry`; MathML.
- In columns: `column-span: all`, a forced break (`break-before:
  column`), `column-height`, `column-wrap: wrap`; columns in columns, in
  an inline-block, in vertical writing or right to left; a flex box, grid
  or table taller than its column (ngm doesn't break them).
- A float after text in its line, or inside an inline element (put it
  first in its block); a float in vertical text; `shape-outside`.
- In tables: captions, column and column-group backgrounds, collapsed
  borders other than solid (dashed, double…), percentage heights on rows
  and cells, `empty-cells: hide`; a table part (`display: table-row`…)
  outside a table.
- On an inline element: `box-shadow`, `backdrop-filter`, a relative
  offset in percentages.
- `backdrop-filter` on a box in perspective (or inside one), or with an
  SVG filter (`url()`).
- `hyphenate-character` other than `auto`; `min-content` and other
  keywords in `min-height` and `max-height`.
- Pictures in `content`, `::first-line`, `initial-letter`; counter styles of the page's own
  (`@counter-style`), list markers that are pictures or disclosure
  triangles; `counter-reset` and the rest of the list-item
  counter (renumbering list items).
- Boxes in `preserve-3d` that cut through each other; a box in perspective
  that passes behind the viewer.
- More of vertical writing: boxes, flex or grid inside vertical text,
  several lines of `vertical-lr`, `text-combine-upright`.
- `text-spacing-trim: space-first` and `trim-start`.
- Background or mask pictures ngm can't draw (`image-set()`,
  `cross-fade()`), `clip-path: url(#…)` outside an `<svg>`.
- A blur of different amounts each way on a box turned other than by
  quarter turns, or as a shadow's; a shadow or a glow on a box scaled
  more one way than the other.
- A gradient of more than 168 color stops.
- Elements Chromium draws with the system's look: form controls, a
  `<button>` with no background or border of its own.

**SVG**

- `<textPath>`, each character placed on its own (`x="1 2 3"`, `rotate`),
  `textLength`, `<foreignObject>`, a non-scaling stroke of a gradient,
  a stroke or text filled with a `<pattern>`, `context-fill` or
  `context-stroke` taken from a gradient or pattern, SVG's own animations
  (`<animate>`).
- Filter primitives ngm doesn't draw (displacement by the element's own
  picture, an `feFuncA` that makes the transparent visible after a blur
  or a shadow, lighting or `feBlend`'s modes on the
  element's own picture, as a bevel) or combines differently
  (a shadow cast by another shadow, `arithmetic` other than an inner
  shadow's, `feTurbulence`'s
  noise blurred or put together with the element's own picture).

**Canvas**

- `strokeText` with a line dash; a font sized or weighted from the canvas
  element's (`2em`, `larger`, `bolder`), small-caps, right-to-left text.
- SVG filters (`url()`), an SVG picture or an ImageBitmap drawn on a
  canvas, `isPointInPath`.
- `source-in`, `source-out` and `destination-atop` inside a `clip()`
  (lottie-web's canvas renderer uses them for some mattes: use its SVG
  renderer).
- WebGL.

**Code**

- Measuring an element inside an `<svg>` in the page
  (`getBoundingClientRect()` of a `<rect>`), `getBBox` of a group or
  text, `getComputedTextLength` of a `<tspan>`, an inline element with no text in it;
  an SVG shape's length or box where its sizes are percentages or `em`;
  `element.animate()`; scrolling an element.
- `getComputedStyle()` of what ngm doesn't resolve yet (a transform, a
  shadow, a percentage), of an element inside an `<svg>`; `:has()` in
  `querySelector()`.
- Not planned: `@remotion/*` packages other than
  `@remotion/transitions`, `@remotion/google-fonts` and `@remotion/fonts`;
  of the transitions, a presentation other than fade, slide, wipe, flip,
  clock-wipe, iris and none (write it as a custom one), and `motionBlur`.
- Elements that code adds to `document.head` other than style sheets
  (`<style>`, `<link>`); a `<script>` added to the page (it isn't run).
- Not planned: `Easing.spring({ allowTail: true })`,
  `Interactive.withSchema()` (deprecated in Remotion; use
  `Interactive.create()`).

## Tests

| Area | Test |
|---|---|
| CSS features, one tile each | [`Features.tsx`](../bench/remotion/src/Features.tsx) |
| Tailwind 4 and 3, lucide-react, clsx, tailwind-merge | [`bench/tailwind`](../bench/tailwind), [`bench/tailwind3`](../bench/tailwind3) |
| Transitions, timing props, `Interactive`, `interpolate()` between CSS values | [`Scenes.tsx`](../bench/remotion/src/Scenes.tsx) |
| Web fonts, Google Fonts, `@remotion/fonts` | [`bench/fonts`](../bench/fonts) |
| Font families, fallback, synthesized bold and italic | [`Families.tsx`](../bench/data/src/Families.tsx), [`Fallback.tsx`](../bench/remotion/src/Fallback.tsx) |
| Text: weight, size, spacing | [`Typography.tsx`](../bench/remotion/src/Typography.tsx) |
| Line breaking, line heights, hyphenation | [`Breaks.tsx`](../bench/remotion/src/Breaks.tsx), [`Leading.tsx`](../bench/remotion/src/Leading.tsx), [`Hyphens.tsx`](../bench/remotion/src/Hyphens.tsx) |
| Text decorations | [`Decorations.tsx`](../bench/remotion/src/Decorations.tsx) |
| Vertical text, CJK punctuation | [`Vertical.tsx`](../bench/remotion/src/Vertical.tsx), [`Punctuation.tsx`](../bench/remotion/src/Punctuation.tsx) |
| Blend modes, masks, gradients | [`Compositing.tsx`](../bench/remotion/src/Compositing.tsx), [`Layers.tsx`](../bench/remotion/src/Layers.tsx) |
| Backdrop filters | [`Glass.tsx`](../bench/remotion/src/Glass.tsx) |
| Floats | [`Floats.tsx`](../bench/remotion/src/Floats.tsx) |
| Containing blocks, z-index; boxes positioned in lines of text | [`Positioning.tsx`](../bench/remotion/src/Positioning.tsx), [`Badges.tsx`](../bench/remotion/src/Badges.tsx) |
| `clip-path` | [`Clipping.tsx`](../bench/remotion/src/Clipping.tsx) |
| Transforms, perspective, `preserve-3d` | [`Transforms.tsx`](../bench/remotion/src/Transforms.tsx), [`Perspective.tsx`](../bench/remotion/src/Perspective.tsx) |
| Borders and outlines | [`Borders.tsx`](../bench/remotion/src/Borders.tsx) |
| Grids by name, `order` | [`Grids.tsx`](../bench/remotion/src/Grids.tsx) |
| Tables | [`Tables.tsx`](../bench/remotion/src/Tables.tsx) |
| Multiple columns | [`Columns.tsx`](../bench/remotion/src/Columns.tsx) |
| Widths sized by content, `min()`, `max()`, `clamp()` | [`Limits.tsx`](../bench/remotion/src/Limits.tsx) |
| `::before`, `::after`, `::first-letter`, list markers | [`Generated.tsx`](../bench/remotion/src/Generated.tsx), [`Lists.tsx`](../bench/remotion/src/Lists.tsx), [`Counters.tsx`](../bench/remotion/src/Counters.tsx), [`Numbering.tsx`](../bench/remotion/src/Numbering.tsx), [`FirstLetter.tsx`](../bench/remotion/src/FirstLetter.tsx) |
| The composition's own layout | [`Stage.tsx`](../bench/remotion/src/Stage.tsx) |
| Pictures, SVG files as backgrounds | [`Pictures.tsx`](../bench/remotion/src/Pictures.tsx), [`Patterns.tsx`](../bench/remotion/src/Patterns.tsx) |
| Inline SVG, patterns, noise, SVG filters on boxes | [`Vectors.tsx`](../bench/remotion/src/Vectors.tsx), [`Tiles.tsx`](../bench/remotion/src/Tiles.tsx), [`Grain.tsx`](../bench/remotion/src/Grain.tsx), [`Filtered.tsx`](../bench/remotion/src/Filtered.tsx), [`Transfers.tsx`](../bench/remotion/src/Transfers.tsx), [`Morphology.tsx`](../bench/remotion/src/Morphology.tsx), [`Tspans.tsx`](../bench/remotion/src/Tspans.tsx), [`Chains.tsx`](../bench/remotion/src/Chains.tsx), [`Stacked.tsx`](../bench/remotion/src/Stacked.tsx), [`Inner.tsx`](../bench/remotion/src/Inner.tsx), [`Markers.tsx`](../bench/remotion/src/Markers.tsx), [`Lighting.tsx`](../bench/remotion/src/Lighting.tsx), [`Displaced.tsx`](../bench/remotion/src/Displaced.tsx) |
| Canvas | [`Canvas.tsx`](../bench/remotion/src/Canvas.tsx), [`CanvasText.tsx`](../bench/remotion/src/CanvasText.tsx), [`CanvasImages.tsx`](../bench/remotion/src/CanvasImages.tsx), [`CanvasFilters.tsx`](../bench/remotion/src/CanvasFilters.tsx), [`CanvasShadows.tsx`](../bench/remotion/src/CanvasShadows.tsx), [`CanvasPatterns.tsx`](../bench/remotion/src/CanvasPatterns.tsx), [`CanvasStroke.tsx`](../bench/remotion/src/CanvasStroke.tsx), [`CanvasPixels.tsx`](../bench/remotion/src/CanvasPixels.tsx) |
| Video, sound, video frames on a canvas | [`bench/media`](../bench/media) (`./make-assets.sh` makes its files) |
| Data, `fetch`, `calculateMetadata`, charts | [`bench/data`](../bench/data) |
| Lottie (lottie-web: mattes, masks, pictures, text) | [`Lottie.tsx`](../bench/remotion/src/Lottie.tsx) |
| Scenes for speed | [`Cards.tsx`](../bench/remotion/src/Cards.tsx), [`Dense.tsx`](../bench/remotion/src/Dense.tsx) |

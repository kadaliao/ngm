# ngm

A GPU video renderer: videos written as web pages are (React, CSS, SVG,
canvas), each frame a function of its number, rendered with no browser.
The frame API is Remotion's core API, so videos written for Remotion
render too. The README is for users; how the code works, how to build
and check it, and what was learned the hard way are in
docs/DEVELOPING.md:

@docs/DEVELOPING.md

Working on it:

- After editing `runtime/src/*.js`, run `npm run build` in `runtime/` before
  `cargo build` (it writes `crates/ngm/src/script/runtime.js`).
- Before committing: `cargo test --release -p ngm`, and the `bench/compare.py`
  runs that touch what changed; compare with the table in DEVELOPING.md and
  update it when a number moves for a known reason.
- Never run or copy Remotion's own code; write from its public docs.
- Remotion compatibility isn't a goal (December 10, 2026): what ngm has of
  Remotion's API stays, but no more `@remotion/*` packages, no more of its
  API, no measuring its behaviors to match. New API is ngm's own, from
  `ngm`. Pick what to do next by what someone writing React and CSS would
  use, not by what Remotion projects import.
- Errors over substitutes: anything missing stops the render with a
  message that says what, where, and how to fix it.
- Pixel parity with Chromium is not a goal (December 2026): the bar is
  that a video renders looking as Chromium draws it. Effort goes to
  speed; never trade it for the last level of 255.
- Docs for users come in English and Chinese: README.md and README.zh-CN.md,
  docs/guide, support and benchmark (`.md` and `.zh-CN.md`). Change both
  languages together. docs/DEVELOPING.zh-CN.md has only the stable parts
  (principles, layout, building, checking); the number table and "Things
  learned the hard way" are kept in English only.
- The README doesn't list per-composition numbers; they live in the table
  in DEVELOPING.md. Speed numbers (README, benchmark docs, the chart in
  docs/images) change only after a fresh `bench/run.py` (and
  `bench/resources.py`), then `bench/chart.py` and `bench/docs.py`.
- `skills/ngm/SKILL.md` is what AI agents read (English only). When what
  stops a render changes (docs/support), or a command does, change its
  table too; what it says to write instead has to render.
- docs/benchmark.md and benchmark.zh-CN.md are written by `bench/docs.py`:
  change their words in its templates in bench/docs/, never in docs/.

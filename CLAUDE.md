# ngm

A GPU video renderer that runs Remotion projects unchanged. The README is
for users; how the code works, how to build and check it, and what was
learned the hard way are in docs/DEVELOPING.md:

@docs/DEVELOPING.md

Working on it:

- After editing `runtime/src/*.js`, run `npm run build` in `runtime/` before
  `cargo build` (it writes `crates/ngm/src/script/runtime.js`).
- Before committing: `cargo test --release -p ngm`, and the `bench/compare.py`
  runs that touch what changed; compare with the table in DEVELOPING.md and
  update it when a number moves for a known reason.
- Never run or copy Remotion's own code; write from its public docs.
- Errors over substitutes: anything missing stops the render with a
  message that says what, where, and how to fix it.
- Pixel parity with Remotion's Chromium is not a goal (December 2026):
  the bar is that a Remotion project renders, looking right. Effort goes
  to speed; never trade it for the last level of 255.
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

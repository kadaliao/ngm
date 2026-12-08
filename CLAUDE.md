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

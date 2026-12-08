// What a composition's own children are laid out in: as in Remotion, a
// column of flex items as big as the video, so text straight in it is an
// item of its own, a child with no width is as wide as the video, and one
// with `flex: 1` takes the height left (`bench/compare.py Stage`).

export const Stage = () => (
  <>
    <style>{"body { color: #93c5fd; font: 20px Arial; }"}</style>
    <div style={{ position: "absolute", inset: 0, background: "#0f172a", zIndex: -1 }} />
    Text straight in the composition
    <div style={{ background: "#dc2626", color: "white" }}>no width given</div>
    <span style={{ background: "#2563eb", color: "white" }}>a span</span>
    more text <b>bold</b> after it
    <div style={{ background: "#16a34a", width: 300, margin: "auto" }}>margin auto</div>
    <div style={{ flex: 1, background: "#d97706" }} />
    <div style={{ background: "#7c3aed", height: 40, color: "white" }}>last</div>
  </>
);

import React from "react";
import { AbsoluteFill } from "remotion";

// Tables as a page lays them out: column widths from what the cells hold,
// rows as tall as their cells, content placed by vertical-align, borders
// separate (with spacing) and collapsed, spans, fixed layout, and CSS
// tables made of divs.

const box: React.CSSProperties = { position: "absolute", fontFamily: "Helvetica, Arial, sans-serif", fontSize: 15, color: "#1e293b" };

const rows = [
  ["Tokyo", "Japan", "37,468,000", "+0.2%"],
  ["Delhi", "India", "28,514,000", "+2.9%"],
  ["Shanghai", "China", "25,582,000", "+3.1%"],
  ["São Paulo", "Brazil", "21,650,000", "+0.9%"],
];

const Separate: React.FC = () => (
  <table style={{ ...box, left: 30, top: 30, border: "2px solid #64748b", background: "#f8fafc" }}>
    <thead>
      <tr>
        <th>City</th>
        <th>Country</th>
        <th>Population</th>
        <th>Growth</th>
      </tr>
    </thead>
    <tbody>
      {rows.map((r) => (
        <tr key={r[0]}>
          {r.map((c, i) => (
            <td key={i} style={{ border: "1px solid #94a3b8", padding: "4px 8px", textAlign: i >= 2 ? "right" : "left" }}>
              {c}
            </td>
          ))}
        </tr>
      ))}
    </tbody>
  </table>
);

const Collapsed: React.FC = () => (
  <div style={{ ...box, left: 520, top: 30, width: 680 }}>
    <table style={{ width: "100%", borderCollapse: "collapse", fontVariantNumeric: "tabular-nums" }}>
      <thead>
        <tr style={{ background: "#0f172a", color: "white" }}>
          <th style={{ padding: "8px 12px", textAlign: "left" }}>City</th>
          <th style={{ padding: "8px 12px", textAlign: "left" }}>Country</th>
          <th style={{ padding: "8px 12px", textAlign: "right" }}>Population</th>
          <th style={{ padding: "8px 12px", textAlign: "right", width: 90 }}>Growth</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r, k) => (
          <tr key={r[0]} style={{ background: k % 2 ? "#e2e8f0" : "white", borderBottom: "1px solid #cbd5e1" }}>
            {r.map((c, i) => (
              <td key={i} style={{ padding: "8px 12px", textAlign: i >= 2 ? "right" : "left", color: i === 3 ? "#15803d" : undefined, fontWeight: i === 0 ? 600 : 400 }}>
                {c}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
      <tfoot>
        <tr style={{ borderTop: "3px solid #0f172a" }}>
          <td colSpan={2} style={{ padding: "8px 12px", fontWeight: 700 }}>
            Total
          </td>
          <td style={{ padding: "8px 12px", textAlign: "right", fontWeight: 700 }}>113,214,000</td>
          <td />
        </tr>
      </tfoot>
    </table>
  </div>
);

const cell: React.CSSProperties = { border: "1px solid #a855f7", padding: 6 };

const Spans: React.FC = () => (
  <table style={{ ...box, left: 30, top: 290, borderSpacing: "6px 4px", background: "#faf5ff" }}>
    <tbody>
      <tr style={{ height: 70 }}>
        <td rowSpan={2} style={{ ...cell, background: "#e9d5ff", width: 90 }}>
          two rows, middle
        </td>
        <td style={{ ...cell, verticalAlign: "top" }}>top</td>
        <td style={{ ...cell, verticalAlign: "bottom" }}>bottom</td>
        <td style={{ ...cell, verticalAlign: "baseline", fontSize: 30 }}>Big</td>
        <td style={{ ...cell, verticalAlign: "baseline" }}>small</td>
      </tr>
      <tr>
        <td colSpan={3} style={{ ...cell, textAlign: "center", background: "#f3e8ff" }}>
          three columns, and a line long enough to widen them
        </td>
        <td style={cell}>x</td>
      </tr>
      <tr>
        <td style={cell}>a</td>
        <td colSpan={4} style={{ ...cell, verticalAlign: "top", height: 50 }}>
          four
        </td>
      </tr>
    </tbody>
  </table>
);

const Fixed: React.FC = () => (
  <table style={{ ...box, left: 520, top: 330, width: 680, tableLayout: "fixed", borderCollapse: "collapse", fontSize: 14 }}>
    <colgroup>
      <col style={{ width: 120 }} />
      <col style={{ width: "30%" }} />
      <col />
      <col />
    </colgroup>
    <tbody>
      <tr>
        <td style={{ border: "2px solid #0ea5e9", padding: 6 }}>120px</td>
        <td style={{ border: "2px solid #0ea5e9", padding: 6 }}>30% of the table</td>
        <td style={{ border: "1px solid #0ea5e9", padding: 6 }}>the rest, shared equally between these</td>
        <td style={{ border: "1px solid #0ea5e9", padding: 6, background: "#e0f2fe" }}>two</td>
      </tr>
      <tr>
        <td style={{ border: "1px solid #0ea5e9", padding: 6 }}>a word that is far too long for its column</td>
        <td style={{ border: "4px solid #f97316", padding: 6 }}>thick</td>
        <td style={{ border: "1px solid #0ea5e9", padding: 6 }} />
        <td style={{ border: "1px solid #0ea5e9", padding: 6 }}>end</td>
      </tr>
    </tbody>
  </table>
);

const CssTable: React.FC = () => (
  <div style={{ ...box, left: 30, top: 520, display: "table", width: 440, height: 160, borderSpacing: 10, background: "#ecfeff" }}>
    <div style={{ display: "table-row" }}>
      <div style={{ display: "table-cell", verticalAlign: "middle", textAlign: "center", background: "#06b6d4", color: "white", fontSize: 22, borderRadius: 8 }}>Centered</div>
      <div style={{ display: "table-cell", verticalAlign: "bottom", background: "#a5f3fc", padding: 10 }}>At the bottom of a cell as tall as the row</div>
      <div style={{ display: "table-cell", width: 60, background: "#cffafe" }} />
    </div>
  </div>
);

const Prose: React.FC = () => (
  <div style={{ ...box, left: 520, top: 480, width: 680, fontSize: 18, lineHeight: 1.5 }}>
    A table in a line:{" "}
    <table style={{ display: "inline-table", borderCollapse: "collapse", verticalAlign: "baseline" }}>
      <tbody>
        <tr>
          <td style={{ border: "1px solid #334155", padding: "2px 6px" }}>a</td>
          <td style={{ border: "1px solid #334155", padding: "2px 6px" }}>b</td>
        </tr>
        <tr>
          <td style={{ border: "1px solid #334155", padding: "2px 6px" }}>c</td>
          <td style={{ border: "1px solid #334155", padding: "2px 6px" }}>d</td>
        </tr>
      </tbody>
    </table>{" "}
    sits on its first row&apos;s baseline, and an empty one{" "}
    <table style={{ display: "inline-table", border: "2px solid #e11d48", width: 30, height: 20 }}>
      <tbody />
    </table>{" "}
    on its bottom.
  </div>
);

export const Tables: React.FC = () => (
  <AbsoluteFill style={{ background: "white" }}>
    <Separate />
    <Collapsed />
    <Spans />
    <Fixed />
    <CssTable />
    <Prose />
  </AbsoluteFill>
);

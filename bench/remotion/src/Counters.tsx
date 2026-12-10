// CSS counters: counter-reset, counter-increment and counter-set, read by
// counter() and counters() in `content`, in their scopes (nested, reset
// by siblings), with counter styles, the list-item counter, and what
// display: none leaves out; to compare ngm's render with Chromium's
// (`bench/compare.py Counters`).
import React from "react";
import { AbsoluteFill } from "remotion";

const css = `
.cs { font: 22px/30px Arial; color: #0f172a; }
.cs h4 { margin: 0 0 6px; font: bold 14px Arial; color: #64748b; }
.cs p { margin: 0; }
.steps { counter-reset: step; }
.steps p::before { counter-increment: step; content: "Step " counter(step) ": "; color: #2563eb; font-weight: bold; }
.loose p::before { counter-increment: loose; content: counter(loose) ") "; color: #db2777; }
.toc, .toc ol { counter-reset: item; list-style: none; padding-left: 18px; margin: 0; }
.toc li::before { counter-increment: item; content: counters(item, ".") " "; color: #16a34a; }
.doc { counter-reset: sec; }
.doc h5 { margin: 0; font: bold 22px/30px Arial; counter-increment: sec; counter-reset: sub; }
.doc h5::before { content: counter(sec, upper-roman) ". "; }
.doc h6 { margin: 0 0 0 20px; font: 20px/28px Arial; }
.doc h6::before { counter-increment: sub; content: counter(sec) "." counter(sub, lower-alpha) " "; color: #9333ea; }
.styled { counter-reset: n 7; }
.styled p { counter-increment: n 3; }
.styled p::after { content: " = " counter(n) " / " counter(n, decimal-leading-zero) " / " counter(n, lower-roman) " / " counter(n, upper-alpha) " / " counter(n, lower-greek); color: #ea580c; }
.styled .back { counter-increment: n -10; }
.styled .set { counter-set: n 100; }
.skip { counter-reset: k; }
.skip p::before { counter-increment: k; content: "#" counter(k) " "; color: #0891b2; }
.skip .gone { display: none; }
.nums { list-style: none; padding: 0; margin: 0; }
.nums li::before { content: counter(list-item) " — "; color: #b45309; }
.none::before { content: "[" counter(nothing) "|" counters(nothing, "-") "]"; color: #64748b; }
.pair { counter-reset: a 0 b 10; }
.pair span::after { counter-increment: a b -1; content: counter(a) ":" counter(b) " "; }
.marks { margin: 10px 0 0; padding-left: 50px; }
.marks li::marker { content: counter(list-item, upper-roman) ") "; color: #0d9488; }
`;

export const Counters: React.FC = () => (
  <AbsoluteFill className="cs" style={{ background: "#f8fafc", padding: 40, display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 28, alignContent: "start" }}>
    <style>{css}</style>
    <div className="steps">
      <h4>reset on the list, increment on ::before</h4>
      <p>Open the lid</p>
      <p>Pour the water</p>
      <p>Wait</p>
      <ol className="marks" reversed>
        <li>Marked</li>
        <li>By ::marker</li>
      </ol>
    </div>
    <div>
      <h4>no reset anywhere</h4>
      <div className="loose">
        <p>first</p>
        <p>second</p>
      </div>
      <div className="loose">
        <p>third?</p>
      </div>
    </div>
    <div>
      <h4>counters() in nested lists</h4>
      <ol className="toc">
        <li>Intro</li>
        <li>
          Design
          <ol>
            <li>Layout</li>
            <li>
              Type
              <ol>
                <li>Scale</li>
              </ol>
            </li>
          </ol>
        </li>
        <li>Ship</li>
      </ol>
    </div>
    <div className="doc">
      <h4>reset by siblings</h4>
      <h5>Setup</h5>
      <h6>Install</h6>
      <h6>Configure</h6>
      <h5>Use</h5>
      <h6>Render</h6>
    </div>
    <div className="styled">
      <h4>values and styles</h4>
      <p>a</p>
      <p>b</p>
      <p className="back">c</p>
      <p className="set">d</p>
    </div>
    <div>
      <h4>display: none, list-item, none in scope</h4>
      <div className="skip">
        <p>one</p>
        <p className="gone">hidden</p>
        <p style={{ visibility: "hidden" }}>invisible</p>
        <p>three</p>
      </div>
      <ol className="nums" start={4}>
        <li>four</li>
        <li value={9}>nine</li>
        <li>ten</li>
      </ol>
      <p className="none">empty </p>
      <p className="pair">
        <span>x</span>
        <span>y</span>
        <span>z</span>
      </p>
    </div>
  </AbsoluteFill>
);

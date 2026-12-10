// A compatibility check like Features: a canvas's pixels put and read
// back (`bench/compare.py CanvasPixels`): a picture made a pixel at a
// time, pixels put over a drawing (they replace it, the transform and
// alpha left out, a part of them, off the edges), text read back and
// drawn again as dots, a drawing read back and put back inverted, colors
// sampled, a photo made gray, and a canvas as a data: URL in an <img>.

import React, { useEffect, useRef, useState } from "react";
import { AbsoluteFill, continueRender, delayRender, staticFile } from "remotion";

const S = 360;
const at = (i: number): React.CSSProperties => ({ position: "absolute", left: 40 + (i % 4) * 470, top: 60 + Math.floor(i / 4) * 500, width: S, height: S });
const Cell: React.FC<{ i: number; draw: (c: HTMLCanvasElement) => void }> = ({ i, draw }) => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (ref.current) draw(ref.current);
  }, []);
  return <canvas ref={ref} width={S} height={S} style={{ ...at(i), background: "#eef" }} />;
};

// 0: a picture made a pixel at a time.
const plasma = (c: HTMLCanvasElement) => {
  const ctx = c.getContext("2d")!;
  const img = ctx.createImageData(S, S);
  for (let y = 0; y < S; y++)
    for (let x = 0; x < S; x++) {
      const v = Math.sin(x / 17 + 0.6) + Math.sin(y / 11) + Math.sin((x + y) / 23);
      const k = (y * S + x) * 4;
      img.data[k] = 128 + 127 * Math.sin(v * Math.PI);
      img.data[k + 1] = 128 + 127 * Math.cos(v * Math.PI);
      img.data[k + 2] = (x ^ y) & 255;
      img.data[k + 3] = 255;
    }
  ctx.putImageData(img, 0, 0);
};

// 1: put over drawing (it replaces, transparent too), a dirty part, off the edge.
const replace = (c: HTMLCanvasElement) => {
  const ctx = c.getContext("2d")!;
  ctx.clearRect(0, 0, S, S);
  ctx.fillStyle = "#c33";
  ctx.fillRect(20, 20, 320, 320);
  ctx.translate(50, 50); // put ignores the transform
  ctx.globalAlpha = 0.3; // and the alpha
  const img = new ImageData(120, 120);
  for (let k = 0; k < img.data.length; k += 4) {
    const p = k / 4, x = p % 120, y = Math.floor(p / 120);
    img.data[k] = x * 2;
    img.data[k + 1] = y * 2;
    img.data[k + 2] = 200;
    img.data[k + 3] = x < 40 ? 0 : x < 80 ? 128 : 255;
  }
  ctx.putImageData(img, 40, 40);
  ctx.putImageData(img, 200, 60, 20, 20, 60, 60);
  ctx.putImageData(img, 290, 280);
  ctx.putImageData(img, -60, 250);
};

// 2: text read back, drawn again as dots.
const particles = (c: HTMLCanvasElement) => {
  const off = document.createElement("canvas");
  off.width = S;
  off.height = 200;
  const o = off.getContext("2d")!;
  o.fillStyle = "#000";
  o.font = "bold 120px Helvetica";
  o.textBaseline = "middle";
  o.textAlign = "center";
  o.fillText("ngm", S / 2, 100);
  const { data } = o.getImageData(0, 0, S, 200);
  const ctx = c.getContext("2d")!;
  ctx.clearRect(0, 0, S, S);
  ctx.fillStyle = "#26a";
  for (let y = 0; y < 200; y += 6)
    for (let x = 0; x < S; x += 6)
      if (data[(y * S + x) * 4 + 3] > 128) {
        ctx.beginPath();
        ctx.arc(x, y + 80, 2.5, 0, Math.PI * 2);
        ctx.fill();
      }
};

// 3: drawn, read back, inverted, put back.
const invert = (c: HTMLCanvasElement) => {
  const ctx = c.getContext("2d")!;
  ctx.clearRect(0, 0, S, S);
  const g = ctx.createLinearGradient(0, 0, S, S);
  g.addColorStop(0, "#f80");
  g.addColorStop(1, "#08f");
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, S, S);
  ctx.fillStyle = "rgba(255,255,255,0.6)";
  ctx.beginPath();
  ctx.arc(180, 180, 110, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = "#000";
  ctx.font = "48px Georgia";
  ctx.fillText("Invert", 110, 200);
  const img = ctx.getImageData(60, 60, 240, 240);
  for (let k = 0; k < img.data.length; k += 4) {
    img.data[k] = 255 - img.data[k];
    img.data[k + 1] = 255 - img.data[k + 1];
    img.data[k + 2] = 255 - img.data[k + 2];
  }
  ctx.putImageData(img, 60, 60);
};

// 4: a pixel's color read back, drawn as a swatch; reading off the edge.
const sample = (c: HTMLCanvasElement) => {
  const ctx = c.getContext("2d")!;
  ctx.clearRect(0, 0, S, S);
  ctx.fillStyle = "rgb(30, 150, 90)";
  ctx.fillRect(0, 0, 180, 180);
  ctx.fillStyle = "rgba(200, 40, 120, 0.5)";
  ctx.fillRect(180, 0, 180, 180);
  const a = ctx.getImageData(90, 90, 1, 1).data;
  const b = ctx.getImageData(270, 90, 1, 1).data;
  const edge = ctx.getImageData(-10, -10, 20, 20);
  ctx.fillStyle = `rgb(${a[0]}, ${a[1]}, ${a[2]})`;
  ctx.fillRect(20, 200, 140, 140);
  ctx.fillStyle = `rgba(${b[0]}, ${b[1]}, ${b[2]}, ${b[3] / 255})`;
  ctx.fillRect(200, 200, 140, 140);
  ctx.putImageData(edge, 150, 150);
};

// 5: a photo made gray.
const Gray: React.FC = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  const [handle] = useState(() => delayRender());
  useEffect(() => {
    const img = new Image();
    img.onload = () => {
      const ctx = ref.current!.getContext("2d")!;
      ctx.drawImage(img, 0, 0, S, S);
      const d = ctx.getImageData(0, 0, S, S);
      for (let k = 0; k < d.data.length; k += 4) {
        const y = 0.2126 * d.data[k] + 0.7152 * d.data[k + 1] + 0.0722 * d.data[k + 2];
        d.data[k] = d.data[k + 1] = d.data[k + 2] = y;
      }
      ctx.putImageData(d, 0, 0, 0, 0, S, S / 2);
      continueRender(handle);
    };
    img.src = staticFile("photo.jpg");
  }, []);
  return <canvas ref={ref} width={S} height={S} style={at(5)} />;
};

// 6: a canvas as a data: URL, in an <img>.
const Url: React.FC = () => {
  const [src] = useState(() => {
    const off = document.createElement("canvas");
    off.width = 180;
    off.height = 180;
    const o = off.getContext("2d")!;
    o.fillStyle = "#294";
    o.beginPath();
    o.arc(90, 90, 80, 0, Math.PI * 2);
    o.fill();
    o.fillStyle = "#fff";
    o.fillRect(50, 80, 80, 20);
    return off.toDataURL();
  });
  return <img src={src} style={at(6)} />;
};

// 7: pixels put in a canvas drawn on another, scaled and turned.
const Drawn = (c: HTMLCanvasElement) => {
  const off = document.createElement("canvas");
  off.width = 64;
  off.height = 64;
  const o = off.getContext("2d")!;
  const img = o.createImageData(64, 64);
  for (let k = 0; k < img.data.length; k += 4) {
    const p = k / 4;
    const on = ((p % 64) >> 3) % 2 === ((p >> 6) >> 3) % 2;
    img.data.set(on ? [20, 40, 90, 255] : [250, 200, 60, 255], k);
  }
  o.putImageData(img, 0, 0);
  const ctx = c.getContext("2d")!;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(off, 20, 20, 160, 160);
  ctx.translate(250, 250);
  ctx.rotate(0.3);
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(off, -80, -80, 160, 160);
};

export const CanvasPixels: React.FC = () => (
  <AbsoluteFill style={{ background: "white" }}>
    <Cell i={0} draw={plasma} />
    <Cell i={1} draw={replace} />
    <Cell i={2} draw={particles} />
    <Cell i={3} draw={invert} />
    <Cell i={4} draw={sample} />
    <Gray />
    <Url />
    <Cell i={7} draw={Drawn} />
  </AbsoluteFill>
);

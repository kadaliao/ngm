import { useEffect, useRef } from "react";
import { AbsoluteFill, delayRender, continueRender, staticFile } from "remotion";

// Canvas patterns: pictures and canvases repeated in the user's space,
// through their own transform; fills, strokes and text; text with a
// gradient.
export const CanvasPatterns = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const h = delayRender();
    const img = new Image();
    img.onload = () => {
      const c = ref.current!.getContext("2d")!;
      c.fillStyle = "#f4f1ea";
      c.fillRect(0, 0, 1280, 720);
      // a tile made on another canvas: dots
      const t = document.createElement("canvas");
      t.width = 20;
      t.height = 20;
      const tc = t.getContext("2d")!;
      tc.fillStyle = "#246";
      tc.beginPath();
      tc.arc(10, 10, 4, 0, Math.PI * 2);
      tc.fill();
      // stripes tile
      const s = document.createElement("canvas");
      s.width = 16;
      s.height = 16;
      const sc = s.getContext("2d")!;
      sc.fillStyle = "#e63";
      sc.fillRect(0, 0, 8, 16);
      // a: dots over a rect
      c.fillStyle = c.createPattern(t, "repeat")!;
      c.fillRect(20, 20, 280, 180);
      // b: stripes in a circle, under a rotation
      c.save();
      c.translate(460, 110);
      c.rotate(0.4);
      c.fillStyle = c.createPattern(s, "repeat")!;
      c.beginPath();
      c.arc(0, 0, 90, 0, Math.PI * 2);
      c.fill();
      c.restore();
      // c: photo repeat-x, scaled by the pattern's transform
      const px = c.createPattern(img, "repeat-x")!;
      px.setTransform(new DOMMatrix([0.2, 0, 0, 0.2, 580, 30]));
      c.fillStyle = px;
      c.fillRect(580, 20, 300, 200);
      // d: photo no-repeat in a path
      const pn = c.createPattern(img, "no-repeat")!;
      pn.setTransform(new DOMMatrix([0.3, 0, 0, 0.3, 920, 20]));
      c.fillStyle = pn;
      c.beginPath();
      c.moveTo(920, 20);
      c.lineTo(1260, 60);
      c.lineTo(1200, 220);
      c.lineTo(900, 200);
      c.closePath();
      c.fill();
      // e: a stroke with a pattern
      c.strokeStyle = c.createPattern(s, "repeat")!;
      c.lineWidth = 24;
      c.beginPath();
      c.moveTo(40, 300);
      c.bezierCurveTo(120, 220, 220, 420, 320, 300);
      c.stroke();
      // f: text with a pattern
      c.font = "bold 90px Arial";
      c.fillStyle = c.createPattern(s, "repeat")!;
      c.fillText("Stripes", 360, 340);
      // g: text with a gradient
      const g = c.createLinearGradient(760, 0, 1100, 0);
      g.addColorStop(0, "#08f");
      g.addColorStop(1, "#f08");
      c.fillStyle = g;
      c.fillText("Gradient", 760, 340);
      // h: globalAlpha, smoothing off, scaled-up tile
      c.save();
      c.globalAlpha = 0.6;
      c.imageSmoothingEnabled = false;
      c.scale(4, 4);
      c.fillStyle = c.createPattern(t, "repeat")!;
      c.fillRect(10, 100, 60, 50);
      c.restore();
      // i: repeat-y canvas, smoothing on and scaled
      c.save();
      c.translate(320, 400);
      c.scale(3, 3);
      c.fillStyle = c.createPattern(t, "repeat-y")!;
      c.fillRect(0, 0, 60, 90);
      c.restore();
      // j: photo repeat under a scale
      c.save();
      c.translate(560, 400);
      c.scale(0.25, 0.25);
      c.fillStyle = c.createPattern(img, "repeat")!;
      c.fillRect(0, 0, 1600, 1100);
      c.restore();
      continueRender(h);
    };
    img.src = staticFile("photo.jpg");
  }, []);
  return (
    <AbsoluteFill>
      <canvas ref={ref} width={1280} height={720} style={{ width: 1280, height: 720 }} />
    </AbsoluteFill>
  );
};

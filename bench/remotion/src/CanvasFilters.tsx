import { useEffect, useRef } from "react";
import { AbsoluteFill, staticFile, delayRender, continueRender } from "remotion";

// ctx.filter: each draw filtered in a layer of its own, in the canvas's
// pixels whatever the transform, as Chromium's Blink FilterEffects do
// (brightness, contrast, invert and opacity as tables of bytes).
export const CanvasFilters = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const h = delayRender();
    const img = new Image();
    img.onload = () => {
      const c = ref.current!.getContext("2d")!;
      c.fillStyle = "#fff";
      c.fillRect(0, 0, 1280, 720);
      // a: grayscale photo (Remotion's example for onVideoFrame)
      c.filter = "grayscale(100%)";
      c.drawImage(img, 10, 10, 300, 200);
      // b: sepia + hue-rotate on a gradient
      const g = c.createLinearGradient(330, 0, 630, 0);
      g.addColorStop(0, "#f00");
      g.addColorStop(0.5, "#0f0");
      g.addColorStop(1, "#00f");
      c.fillStyle = g;
      c.filter = "sepia(0.6) hue-rotate(90deg)";
      c.fillRect(330, 10, 300, 200);
      // c: blur under a scale: 4 canvas px
      c.save();
      c.translate(650, 10);
      c.scale(2, 2);
      c.filter = "blur(4px)";
      c.fillStyle = "#c33";
      c.fillRect(20, 20, 110, 60);
      c.restore();
      // d: drop-shadow on text
      c.filter = "drop-shadow(4px 6px 3px rgba(0, 0, 80, 0.6))";
      c.fillStyle = "#e80";
      c.font = "bold 56px Arial";
      c.fillText("Shadow", 980, 120);
      // e: brightness contrast saturate on the photo
      c.filter = "brightness(1.3) contrast(0.8) saturate(2)";
      c.drawImage(img, 10, 230, 300, 200);
      // f: invert + opacity with globalAlpha
      c.globalAlpha = 0.7;
      c.filter = "invert(1) opacity(0.6)";
      c.drawImage(img, 330, 230, 300, 200);
      c.globalAlpha = 1;
      // g: an invalid value leaves the filter as it was (invert/opacity)
      c.filter = "blur(abc)";
      c.fillStyle = "#06c";
      c.fillRect(650, 230, 150, 100);
      // h: none
      c.filter = "none";
      c.fillRect(820, 230, 150, 100);
      // i: blur with a clip
      c.save();
      c.beginPath();
      c.rect(990, 230, 140, 140);
      c.clip();
      c.filter = "blur(10px)";
      c.fillStyle = "#3a3";
      c.beginPath();
      c.arc(1060, 300, 60, 0, Math.PI * 2);
      c.fill();
      c.restore();
      // j: multiply blend with a blur
      c.filter = "blur(6px)";
      c.globalCompositeOperation = "multiply";
      c.fillStyle = "#4af";
      c.fillRect(30, 460, 400, 120);
      c.globalCompositeOperation = "source-over";
      // k: grayscale on a big blurred photo
      c.filter = "blur(2px) grayscale(1)";
      c.drawImage(img, 460, 450, 300, 200);
      // l: stroke with a drop-shadow and blur
      c.filter = "drop-shadow(0 0 8px #f0f) blur(1px)";
      c.strokeStyle = "#222";
      c.lineWidth = 6;
      c.strokeRect(820, 470, 300, 150);
      c.filter = "none";
      continueRender(h);
    };
    img.src = staticFile("photo.jpg");
  }, []);
  return (
    <AbsoluteFill style={{ background: "#fff" }}>
      <canvas ref={ref} width={1280} height={720} />
    </AbsoluteFill>
  );
};

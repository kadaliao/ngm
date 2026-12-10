import { useEffect, useRef } from "react";
import { AbsoluteFill, delayRender, continueRender, staticFile } from "remotion";

// Canvas shadows: the filter first, then its shadow, in the canvas's
// pixels whatever the transform (σ half of shadowBlur), composited with
// the shape or, for other operations, before it.
export const CanvasShadows = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const h = delayRender();
    const img = new Image();
    img.onload = () => {
      const c = ref.current!.getContext("2d")!;
      c.fillStyle = "#f4f1ea";
      c.fillRect(0, 0, 1280, 720);
      // a: rect, soft offset shadow
      c.save();
      c.shadowColor = "rgba(0, 0, 0, 0.5)";
      c.shadowBlur = 20;
      c.shadowOffsetX = 10;
      c.shadowOffsetY = 10;
      c.fillStyle = "#3a7";
      c.fillRect(40, 40, 200, 120);
      c.restore();
      // b: glow on circles (offset 0), overlapping
      c.save();
      c.shadowColor = "#0cf";
      c.shadowBlur = 30;
      c.fillStyle = "#0cf";
      for (let i = 0; i < 3; i++) {
        c.beginPath();
        c.arc(340 + i * 50, 100, 36, 0, Math.PI * 2);
        c.fill();
      }
      c.restore();
      // c: text shadow
      c.save();
      c.shadowColor = "rgba(120, 0, 0, 0.8)";
      c.shadowBlur = 8;
      c.shadowOffsetX = 4;
      c.shadowOffsetY = 6;
      c.fillStyle = "#e33";
      c.font = "bold 64px Arial";
      c.fillText("Glow", 560, 130);
      c.restore();
      // d: under a transform: offset and blur stay in canvas pixels
      c.save();
      c.translate(900, 100);
      c.rotate(0.3);
      c.scale(2, 1);
      c.shadowColor = "#000";
      c.shadowBlur = 10;
      c.shadowOffsetX = 20;
      c.shadowOffsetY = 0;
      c.fillStyle = "#fa0";
      c.fillRect(-40, -30, 80, 60);
      c.restore();
      // e: globalAlpha and a translucent fill
      c.save();
      c.globalAlpha = 0.5;
      c.shadowColor = "#00f";
      c.shadowBlur = 16;
      c.shadowOffsetY = 12;
      c.fillStyle = "rgba(255, 0, 0, 0.5)";
      c.fillRect(1080, 40, 160, 120);
      c.restore();
      // f: hard shadow (no blur)
      c.save();
      c.shadowColor = "#222";
      c.shadowOffsetX = 8;
      c.shadowOffsetY = 8;
      c.fillStyle = "#fd3";
      c.beginPath();
      c.moveTo(60, 260);
      c.lineTo(220, 260);
      c.lineTo(140, 380);
      c.closePath();
      c.fill();
      c.restore();
      // g: stroke with a shadow
      c.save();
      c.shadowColor = "rgba(0, 80, 0, 0.7)";
      c.shadowBlur = 12;
      c.shadowOffsetX = -6;
      c.shadowOffsetY = 6;
      c.strokeStyle = "#090";
      c.lineWidth = 10;
      c.beginPath();
      c.moveTo(280, 380);
      c.bezierCurveTo(330, 230, 420, 430, 480, 270);
      c.stroke();
      c.restore();
      // h: lighter: shadow and shape composited each
      c.save();
      c.fillStyle = "#336";
      c.fillRect(520, 240, 220, 160);
      c.globalCompositeOperation = "lighter";
      c.shadowColor = "#f60";
      c.shadowBlur = 20;
      c.shadowOffsetX = 30;
      c.fillStyle = "#06c";
      c.fillRect(560, 280, 100, 80);
      c.restore();
      // i: with a filter (shadow of the filtered shape)
      c.save();
      c.filter = "blur(3px)";
      c.shadowColor = "#000";
      c.shadowBlur = 6;
      c.shadowOffsetX = 14;
      c.shadowOffsetY = 14;
      c.fillStyle = "#c0c";
      c.fillRect(800, 250, 140, 110);
      c.restore();
      // j: a picture with a shadow
      c.save();
      c.shadowColor = "rgba(0, 0, 0, 0.6)";
      c.shadowBlur = 24;
      c.shadowOffsetX = 12;
      c.shadowOffsetY = 12;
      c.drawImage(img, 1000, 240, 240, 150);
      c.restore();
      // k: a transparent shadow color draws none; no blur no offset draws none
      c.save();
      c.shadowColor = "rgba(0,0,0,0)";
      c.shadowBlur = 20;
      c.fillStyle = "#888";
      c.fillRect(40, 460, 100, 100);
      c.shadowColor = "#000";
      c.shadowBlur = 0;
      c.fillRect(160, 460, 100, 100);
      c.restore();
      // l: big blur, many particles
      c.save();
      c.shadowColor = "#ff0";
      c.shadowBlur = 60;
      c.fillStyle = "#fff";
      c.beginPath();
      c.arc(380, 560, 40, 0, Math.PI * 2);
      c.fill();
      c.restore();
      c.save();
      c.shadowColor = "#f0f";
      c.shadowBlur = 10;
      c.fillStyle = "#f8f";
      for (let i = 0; i < 40; i++) {
        c.beginPath();
        c.arc(520 + (i % 10) * 30, 470 + Math.floor(i / 10) * 40, 6 + (i % 3) * 2, 0, Math.PI * 2);
        c.fill();
      }
      c.restore();
      // m: source-atop with a shadow
      c.save();
      c.fillStyle = "#468";
      c.beginPath();
      c.arc(1000, 560, 80, 0, Math.PI * 2);
      c.fill();
      c.globalCompositeOperation = "source-atop";
      c.shadowColor = "#f00";
      c.shadowBlur = 10;
      c.shadowOffsetY = 20;
      c.fillStyle = "#fc0";
      c.fillRect(940, 460, 120, 60);
      c.restore();
      // n: shadow with clip
      c.save();
      c.beginPath();
      c.rect(1120, 450, 140, 200);
      c.clip();
      c.shadowColor = "#000";
      c.shadowBlur = 20;
      c.shadowOffsetX = 40;
      c.fillStyle = "#e60";
      c.fillRect(1100, 480, 100, 100);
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

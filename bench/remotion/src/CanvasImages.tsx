// A compatibility check like Features: pictures drawn on a <canvas>
// (`drawImage`), as Chromium draws them: whole and in part, bigger and
// smaller (from halved copies), with each `imageSmoothingQuality` and
// without smoothing, turned, faded, between pixels (the picture's own
// edges anti-aliased, a part's cut edges not), from `new Image()`, an
// <img> once loaded, and another canvas (`bench/compare.py CanvasImages`).

import { useEffect, useRef, useState } from "react";
import { AbsoluteFill, continueRender, delayRender, staticFile } from "remotion";

const load = (src: string) =>
  new Promise<HTMLImageElement>((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });

export const CanvasImages = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  const tag = useRef<HTMLImageElement>(null);
  const [handle] = useState(() => delayRender());
  const [tagLoaded, setTagLoaded] = useState(false);
  useEffect(() => {
    if (!tagLoaded) return;
    Promise.all([load(staticFile("photo.jpg")), load(staticFile("stripes.png")), load(staticFile("checker.png"))]).then(([photo, stripes, checker]) => {
      const ctx = ref.current!.getContext("2d")!;
      ctx.fillStyle = "#f8fafc";
      ctx.fillRect(0, 0, 1280, 720);
      ctx.drawImage(photo, 0, 0, 200, 125, 10, 10, 200, 125);
      ctx.drawImage(photo, 220, 10, 400, 250);
      ctx.drawImage(photo, 630, 10, 800 / 3, 500 / 3);
      ctx.drawImage(stripes, 910, 10, 256 * 0.3, 256 * 0.3);
      ctx.drawImage(stripes, 1000, 10, 128, 128);
      ctx.drawImage(checker, 10, 300, 64, 64);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(checker, 84, 300, 64, 64);
      ctx.drawImage(stripes, 1150.4, 10.4, 76.8, 76.8);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(checker, 158, 300, 64, 64);
      ctx.drawImage(stripes, 910, 150, 256 * 0.3, 256 * 0.3);
      ctx.imageSmoothingQuality = "medium";
      ctx.drawImage(checker, 232, 300, 64, 64);
      ctx.drawImage(stripes, 1000, 150, 256 * 0.3, 256 * 0.3);
      ctx.imageSmoothingQuality = "low";
      ctx.save();
      ctx.translate(420, 420);
      ctx.rotate((20 * Math.PI) / 180);
      ctx.drawImage(photo, -100, -62.5, 200, 125);
      ctx.restore();
      ctx.drawImage(photo, 300, 200, 100, 100, 600.5, 300.25, 100, 100);
      ctx.drawImage(stripes, 32, 32, 64, 64, 720, 300, 128, 128);
      ctx.globalAlpha = 0.5;
      ctx.drawImage(photo, 870, 300, 200, 125);
      ctx.globalAlpha = 1;
      ctx.drawImage(photo, 100, 100, 60, 60, 1090.3, 300.6, 90, 90);
      // Between pixels, whole and in part.
      [0.1, 0.3, 0.5, 0.7, 0.9].forEach((f, i) => {
        ctx.drawImage(stripes, 600 + i * 60 + f, 480 + f, 40.37, 40.37);
        ctx.drawImage(stripes, 0, 0, 20, 20, 600 + i * 60 + f, 560 + f, 30.37, 30.37);
      });
      ctx.drawImage(tag.current!, 10, 480, 160, 100);
      const other = document.createElement("canvas");
      other.width = 100;
      other.height = 100;
      const o = other.getContext("2d")!;
      o.fillStyle = "#e11d48";
      o.beginPath();
      o.arc(50, 50, 40, 0, Math.PI * 2);
      o.fill();
      ctx.drawImage(other, 200, 480);
      ctx.drawImage(other, 320, 480, 150, 150);
      continueRender(handle);
    });
  }, [handle, tagLoaded]);
  return (
    <AbsoluteFill style={{ background: "#fff" }}>
      <img ref={tag} src={staticFile("photo.jpg")} onLoad={() => setTagLoaded(true)} style={{ position: "absolute", left: 1100, top: 600, width: 80, height: 50 }} />
      <canvas ref={ref} width={1280} height={720} />
    </AbsoluteFill>
  );
};

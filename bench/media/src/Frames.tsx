import { useCallback, useRef } from "react";
import { AbsoluteFill, Html5Video, OffthreadVideo, staticFile } from "remotion";

// Video frames drawn on canvases (onVideoFrame): an <OffthreadVideo>'s
// made gray by a filter (Remotion's example) and tinted by a composite
// operation, an <Html5Video>'s whole, in part and shrunk, each frame of a
// second played at twice the speed.
export const Frames = () => {
  const left = useRef<HTMLCanvasElement>(null);
  const right = useRef<HTMLCanvasElement>(null);
  const onLeft = useCallback((frame: CanvasImageSource) => {
    const ctx = left.current!.getContext("2d")!;
    ctx.clearRect(0, 0, 640, 360);
    ctx.filter = "grayscale(100%)";
    ctx.drawImage(frame, 0, 0, 640, 360);
    ctx.filter = "none";
    ctx.globalCompositeOperation = "multiply";
    ctx.fillStyle = "#4af";
    ctx.fillRect(0, 180, 640, 180);
    ctx.globalCompositeOperation = "source-over";
  }, []);
  const onRight = useCallback((frame: CanvasImageSource) => {
    const ctx = right.current!.getContext("2d")!;
    ctx.clearRect(0, 0, 640, 720);
    ctx.drawImage(frame, 0, 0);
    ctx.drawImage(frame, 160, 90, 320, 180, 0, 370, 400, 225);
    ctx.drawImage(frame, 410.5, 370.25, 213.3, 120);
    ctx.save();
    ctx.translate(520, 620);
    ctx.rotate(0.3);
    ctx.drawImage(frame, -80, -45, 160, 90);
    ctx.restore();
  }, []);
  return (
    <AbsoluteFill style={{ background: "#111" }}>
      <OffthreadVideo src={staticFile("clip.mp4")} muted onVideoFrame={onLeft} style={{ display: "none" }} />
      <Html5Video src={staticFile("clip.mp4")} muted trimBefore={30} playbackRate={2} onVideoFrame={onRight} style={{ opacity: 0 }} />
      <canvas ref={left} width={640} height={360} style={{ position: "absolute", left: 0, top: 0 }} />
      <canvas ref={right} width={640} height={720} style={{ position: "absolute", left: 640, top: 0 }} />
    </AbsoluteFill>
  );
};

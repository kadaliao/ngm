import { AbsoluteFill, Audio, interpolate, OffthreadVideo, Sequence, staticFile, useVideoConfig, Video } from "remotion";

export const Media = () => {
  const { durationInFrames } = useVideoConfig();
  return (
    <AbsoluteFill style={{ background: "#111" }}>
      <OffthreadVideo
        src={staticFile("clip.mp4")}
        style={{ width: "100%", height: "100%", objectFit: "cover", opacity: 0.85 }}
        volume={(f) => interpolate(f, [0, 30], [0, 0.4], { extrapolateRight: "clamp" })}
      />
      <Sequence from={20}>
        <AbsoluteFill style={{ alignItems: "flex-end", justifyContent: "flex-start", padding: 48 }}>
          <Video src={staticFile("badge.webm")} loop volume={0.5} style={{ width: 240, height: 240 }} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={45} durationInFrames={90}>
        <AbsoluteFill style={{ alignItems: "flex-start", justifyContent: "flex-end", padding: 48 }}>
          <div style={{ width: 400, height: 225, borderRadius: 24, overflow: "hidden", border: "4px solid white" }}>
            <OffthreadVideo src={staticFile("clip.mp4")} trimBefore={60} playbackRate={2} muted style={{ width: "100%", height: "100%" }} />
          </div>
        </AbsoluteFill>
      </Sequence>
      <Audio src={staticFile("music.mp3")} trimBefore={30} volume={(f) => interpolate(f, [0, 20, durationInFrames - 30, durationInFrames], [0, 0.8, 0.8, 0])} />
    </AbsoluteFill>
  );
};

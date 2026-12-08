import { AbsoluteFill, Composition, registerRoot, spring, useCurrentFrame, useVideoConfig } from "remotion";

const Hello = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const s = spring({ frame, fps });
  return (
    <AbsoluteFill style={{ background: "#0b1023", justifyContent: "center", alignItems: "center" }}>
      <div style={{ padding: "48px 96px", borderRadius: 32, background: "#1e293b", boxShadow: "0 20px 40px #000a",
                    transform: `translateY(${(1 - s) * 80}px)`, opacity: s,
                    fontFamily: "system-ui", fontSize: 96, fontWeight: 800, color: "#f8fafc" }}>
        Hello
      </div>
    </AbsoluteFill>
  );
};

registerRoot(() => <Composition id="Hello" component={Hello} width={1920} height={1080} fps={30} durationInFrames={90} />);

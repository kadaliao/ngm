// Pictures scaled as Chromium scales them: up, bilinearly; shrunk to half
// or less, from copies halved as often as fits (none blended); with
// image-rendering: pixelated or crisp-edges, the nearest pixel. SVG files
// as pictures: their own documents, drawn at the size they are shown,
// fitted by object-fit and their own viewBox (one made of their width and
// height, not keeping proportions, when they have none).

import { AbsoluteFill, Img, interpolate, staticFile, useCurrentFrame } from "remotion";

const label: React.CSSProperties = { color: "#cbd5e1", font: "16px Arial", marginBottom: 8 };

const Pad: React.FC<{ title: string; children: React.ReactNode }> = ({ title, children }) => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start" }}>
    <div style={label}>{title}</div>
    {children}
  </div>
);

export const Pictures: React.FC = () => {
  const frame = useCurrentFrame();
  const zoom = interpolate(frame, [0, 59], [0.12, 0.6]);
  const photo = staticFile("photo.jpg");
  const checker = staticFile("checker.png");
  return (
    <AbsoluteFill style={{ background: "#0f172a", padding: 48, flexDirection: "row", flexWrap: "wrap", gap: 40, alignContent: "flex-start" }}>
      <Pad title="SVG file: natural size, 2x">
        <div style={{ display: "flex", gap: 16, alignItems: "flex-start" }}>
          <Img src={staticFile("logo.svg")} />
          <Img src={staticFile("logo.svg")} style={{ width: 320 }} />
        </div>
      </Pad>
      <Pad title="SVG file: object-fit, no viewBox">
        <div style={{ display: "flex", gap: 16, alignItems: "flex-start" }}>
          <Img src={staticFile("logo.svg")} style={{ width: 160, height: 60, background: "#334155" }} />
          <Img src={staticFile("logo.svg")} style={{ width: 120, height: 60, objectFit: "cover", borderRadius: 16 }} />
          <Img src={staticFile("badge.svg")} style={{ width: 120, height: 60 }} />
        </div>
      </Pad>
      <Pad title="photo at 1/2.5">
        <Img src={photo} style={{ width: 320, height: 200 }} />
      </Pad>
      <Pad title="photo at 1/5">
        <Img src={photo} style={{ width: 160, height: 100 }} />
      </Pad>
      <Pad title="background at 1/4">
        <div style={{ width: 400, height: 125, backgroundImage: `url(${photo})`, backgroundSize: "200px 125px", borderRadius: 12 }} />
      </Pad>
      <Pad title="zooming">
        <div style={{ width: 480, height: 300, overflow: "hidden", position: "relative" }}>
          <Img src={photo} style={{ position: "absolute", left: 0, top: 0, width: 800, height: 500, transform: `scale(${zoom})`, transformOrigin: "0 0" }} />
        </div>
      </Pad>
      <Pad title="1px stripes at 1/2.56 and 1/5">
        <div style={{ display: "flex", gap: 12 }}>
          <Img src={staticFile("stripes.png")} style={{ width: 100, height: 100 }} />
          <Img src={staticFile("stripes.png")} style={{ width: 51.2, height: 51.2 }} />
        </div>
      </Pad>
      {(["auto", "pixelated", "crisp-edges"] as const).map((r) => (
        <Pad key={r} title={`4px checker, ${r}`}>
          <Img src={checker} style={{ width: 128, height: 128, imageRendering: r }} />
        </Pad>
      ))}
      <Pad title="pixelated, inherited, as a background">
        <div style={{ imageRendering: "pixelated" }}>
          <div style={{ width: 192, height: 96, backgroundImage: `url(${checker})`, backgroundSize: "48px 48px" }} />
        </div>
      </Pad>
    </AbsoluteFill>
  );
};

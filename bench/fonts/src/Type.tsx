import { AbsoluteFill, interpolate, staticFile, useCurrentFrame } from "remotion";
import { loadFont as loadInter } from "@remotion/google-fonts/Inter";
import { loadFont as loadPlayfair } from "@remotion/google-fonts/PlayfairDisplay";
import { loadFont as loadNotoSC } from "@remotion/google-fonts/NotoSansSC";
import { loadFont } from "@remotion/fonts";
import "./type.css";

const inter = loadInter("normal", { weights: ["400", "800"], subsets: ["latin"] });
const playfair = loadPlayfair("italic", { weights: ["700"], subsets: ["latin"] });
const noto = loadNotoSC("normal", { weights: ["700"], subsets: ["chinese-simplified"] });
loadFont({ family: "Bangers", url: staticFile("bangers.woff2"), weight: "400" });

export const Type = () => {
  const frame = useCurrentFrame();
  const x = interpolate(frame, [0, 30], [-40, 0], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ background: "#0b1020", color: "white", padding: 72, gap: 18, fontFamily: inter.fontFamily }}>
      <div style={{ fontSize: 88, fontWeight: 800, letterSpacing: -2, transform: `translateX(${x}px)` }}>Typography, rendered</div>
      <div style={{ fontSize: 30, fontWeight: 400, color: "#94a3b8" }}>Inter 400 and 800 from Google Fonts, the same files Chromium gets</div>
      <div style={{ fontFamily: playfair.fontFamily, fontStyle: "italic", fontWeight: 700, fontSize: 54, color: "#f9a8d4" }}>
        “Fonts make the frame.”
      </div>
      <div style={{ fontFamily: "Bangers", fontSize: 72, color: "#38bdf8", letterSpacing: 2 }}>POW! LOCAL FILE FONTS</div>
      <div className="script">Imported in a style sheet</div>
      <div style={{ fontFamily: noto.fontFamily, fontWeight: 700, fontSize: 48, color: "#a7f3d0" }}>中文标题：思源黑体，按需分块</div>
    </AbsoluteFill>
  );
};

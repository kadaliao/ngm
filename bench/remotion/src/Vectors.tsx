// Inline SVG as Chromium draws it: style sheet rules on the elements in
// it (with var()), CSS transforms about transform-origin and the
// individual transform properties, paint-order, elliptical corners,
// gradients that inherit from others and have a focal point, dashes in
// percentages, lengths in em, a radial gradient stretched over an
// ellipse; text, anchored and on its baselines, with tspans; clip paths,
// masks, <use>, <symbol> and <image>; filters: blurs, glows, shadows
// (feDropShadow, of primitives, Figma's), color matrices, CSS's filter
// functions on SVG elements.

import { AbsoluteFill, interpolate, staticFile, useCurrentFrame } from "remotion";

const sheet = `
.vec { --accent: #f97316; }
.vec .accent { fill: var(--accent); }
.vec .outline { stroke: #38bdf8; stroke-width: 6; fill: none; }
.vec g.dim { opacity: 0.5; }
.vec .spun { transform: rotate(30deg); transform-origin: center; transform-box: fill-box; }
.vec .tilted { rotate: 20deg; transform-origin: 100px 60px; }
.vec .grown { scale: 1.4 0.8; transform-origin: 50% 50%; transform-box: fill-box; }
`;

const label: React.CSSProperties = { color: "#cbd5e1", font: "16px Arial", marginBottom: 8 };

const Pad: React.FC<{ title: string; children: React.ReactNode }> = ({ title, children }) => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start" }}>
    <div style={label}>{title}</div>
    {children}
  </div>
);

export const Vectors: React.FC = () => {
  const frame = useCurrentFrame();
  const turn = interpolate(frame, [0, 59], [0, 90]);
  return (
    <AbsoluteFill className="vec" style={{ background: "#0f172a", padding: 48, flexDirection: "row", flexWrap: "wrap", gap: 40, alignContent: "flex-start" }}>
      <style>{sheet}</style>
      <Pad title="classes, var()">
        <svg width={200} height={120} viewBox="0 0 200 120">
          <rect className="accent" x={10} y={10} width={80} height={100} />
          <circle className="outline" cx={145} cy={60} r={40} />
        </svg>
      </Pad>
      <Pad title="group opacity">
        <svg width={200} height={120}>
          <g className="dim">
            <rect x={10} y={10} width={120} height={80} fill="#22c55e" />
            <rect x={70} y={40} width={120} height={70} fill="#22c55e" />
          </g>
        </svg>
      </Pad>
      <Pad title="transform-box: fill-box">
        <svg width={200} height={120}>
          <rect className="spun" x={60} y={30} width={80} height={60} fill="#a855f7" />
          <rect x={60} y={30} width={80} height={60} fill="none" stroke="#475569" />
        </svg>
      </Pad>
      <Pad title="rotate, scale">
        <svg width={200} height={120}>
          <rect className="tilted" x={40} y={40} width={120} height={40} fill="#eab308" />
          <circle className="grown" cx={100} cy={60} r={20} fill="#ef4444" fillOpacity={0.8} />
        </svg>
      </Pad>
      <Pad title="transform attribute, turning">
        <svg width={200} height={120}>
          <g transform={`translate(100 60) rotate(${turn}) scale(1.2, 0.8)`}>
            <rect x={-40} y={-25} width={80} height={50} rx={10} fill="#14b8a6" />
          </g>
        </svg>
      </Pad>
      <Pad title="paint-order, miter">
        <svg width={200} height={120}>
          <path d="M20 100 L60 20 L100 100 Z" fill="#f43f5e" stroke="#fde68a" strokeWidth={12} paintOrder="stroke" strokeLinejoin="miter" />
          <path d="M110 100 L150 20 L190 100 Z" fill="#f43f5e" stroke="#fde68a" strokeWidth={12} strokeMiterlimit={1.5} />
        </svg>
      </Pad>
      <Pad title="elliptical corners">
        <svg width={200} height={120}>
          <rect x={10} y={10} width={180} height={100} rx={40} ry={20} fill="#3b82f6" />
          <rect x={50} y={35} width={100} height={50} ry={25} fill="#1e3a8a" />
        </svg>
      </Pad>
      <Pad title="gradients: href, focal point">
        <svg width={200} height={120}>
          <defs>
            <linearGradient id="vec-base">
              <stop offset="0" stopColor="#f59e0b" />
              <stop offset="1" stopColor="#7c3aed" />
            </linearGradient>
            <linearGradient id="vec-down" href="#vec-base" x2="0" y2="1" />
            <radialGradient id="vec-focal" fx="0.3" fy="0.3">
              <stop offset="0" stopColor="#ffffff" />
              <stop offset="1" stopColor="#0ea5e9" />
            </radialGradient>
          </defs>
          <rect x={10} y={10} width={80} height={100} fill="url(#vec-down)" />
          <ellipse cx={150} cy={60} rx={45} ry={55} fill="url(#vec-focal)" />
        </svg>
      </Pad>
      <Pad title="dashes in %, em">
        <svg width={200} height={120} style={{ fontSize: 10 }}>
          <line x1={10} y1={30} x2={190} y2={30} stroke="#e2e8f0" strokeWidth={4} strokeDasharray="5% 2%" />
          <line x1={10} y1={60} x2={190} y2={60} stroke="#e2e8f0" strokeWidth="0.6em" strokeDasharray="2em 1em" strokeLinecap="round" />
          <circle cx="10em" cy="9.5em" r="1.5em" fill="#84cc16" />
        </svg>
      </Pad>
      <Pad title="visibility, switch">
        <svg width={200} height={120}>
          <g visibility="hidden">
            <rect x={10} y={10} width={80} height={100} fill="#ef4444" />
            <rect x={30} y={30} width={40} height={60} fill="#22c55e" visibility="visible" />
          </g>
          <switch>
            <circle cx={150} cy={60} r={40} fill="#06b6d4" />
            <circle cx={150} cy={60} r={20} fill="#ef4444" />
          </switch>
        </svg>
      </Pad>
      <Pad title="text: anchors, baselines">
        <svg width={200} height={120} fontFamily="Arial" fontSize={14} fill="#e2e8f0">
          <line x1={100} y1={0} x2={100} y2={120} stroke="#475569" />
          <line x1={0} y1={60} x2={200} y2={60} stroke="#475569" />
          <text x={100} y={20} textAnchor="start">start</text>
          <text x={100} y={40} textAnchor="middle">middle</text>
          <text x={100} y={60} textAnchor="end" dominantBaseline="middle">end, middle</text>
          <text x={104} y={60} dominantBaseline="hanging" fontSize="12px">hanging</text>
          <text x={10} y={90} dy="0.35em">dy .35em</text>
          <text x={190} y={100} textAnchor="end" dominantBaseline="central" fontWeight="bold">central</text>
        </svg>
      </Pad>
      <Pad title="text: tspans, outlines">
        <svg width={200} height={120}>
          <text x={8} y={40} fontFamily="Georgia" fontSize={22} fill="#f8fafc">
            Hello <tspan fill="#f97316" fontWeight="bold">bold</tspan> <tspan fontStyle="italic" fontSize={14}>world</tspan>
          </text>
          <text x={8} y={90} fontFamily="Arial" fontSize={34} fill="#facc15" stroke="#0ea5e9" strokeWidth={2} letterSpacing={2}>
            Outline
          </text>
        </svg>
      </Pad>
      <Pad title="clip paths, masks">
        <svg width={200} height={120}>
          <defs>
            <clipPath id="vec-clip"><circle cx={45} cy={60} r={40} /></clipPath>
            <clipPath id="vec-tri" clipPathUnits="objectBoundingBox"><polygon points="0.5,0 1,1 0,1" /><rect x={0} y={0.8} width={1} height={0.2} /></clipPath>
            <linearGradient id="vec-fade"><stop offset={0} stopColor="white" /><stop offset={1} stopColor="black" /></linearGradient>
            <mask id="vec-mask"><rect x={100} y={10} width={95} height={100} fill="url(#vec-fade)" /></mask>
          </defs>
          <rect x={0} y={0} width={90} height={120} fill="#f97316" clipPath="url(#vec-clip)" />
          <g mask="url(#vec-mask)">
            <rect x={100} y={10} width={95} height={45} fill="#38bdf8" clipPath="url(#vec-tri)" />
            <rect x={100} y={65} width={95} height={45} fill="#e879f9" />
          </g>
        </svg>
      </Pad>
      <Pad title="use, symbol, image">
        <svg width={200} height={120}>
          <defs>
            <symbol id="vec-dot" viewBox="0 0 10 10"><circle cx={5} cy={5} r={4} /></symbol>
          </defs>
          <use href="#vec-dot" x={0} y={10} width={50} height={50} fill="#22d3ee" />
          <use href="#vec-dot" x={0} y={65} width={30} height={30} fill="#fbbf24" />
          <image href={staticFile("photo.jpg")} x={60} y={10} width={135} height={100} preserveAspectRatio="xMidYMid slice" />
        </svg>
      </Pad>
      <Pad title="filters: blur, glow">
        <svg width={200} height={120}>
          <defs>
            <filter id="vec-blur"><feGaussianBlur stdDeviation={5} /></filter>
            <filter id="vec-glow" x="-50%" y="-50%" width="200%" height="200%">
              <feGaussianBlur stdDeviation={4} result="b" />
              <feMerge><feMergeNode in="b" /><feMergeNode in="SourceGraphic" /></feMerge>
            </filter>
          </defs>
          <g filter="url(#vec-blur)">
            <rect x={15} y={20} width={35} height={80} fill="#ef4444" />
            <rect x={50} y={20} width={35} height={80} fill="#22c55e" />
          </g>
          <circle cx={150} cy={60} r={30} fill="#22d3ee" filter="url(#vec-glow)" />
        </svg>
      </Pad>
      <Pad title="filters: shadows">
        <svg width={200} height={120}>
          <defs>
            <filter id="vec-drop"><feDropShadow dx={4} dy={6} stdDeviation={3} floodColor="#000" floodOpacity={0.6} /></filter>
            <filter id="vec-classic" x="-30%" y="-30%" width="160%" height="160%">
              <feGaussianBlur in="SourceAlpha" stdDeviation={4} />
              <feOffset dx={6} dy={6} result="o" />
              <feFlood floodColor="#3b82f6" floodOpacity={0.9} />
              <feComposite in2="o" operator="in" />
              <feMerge><feMergeNode /><feMergeNode in="SourceGraphic" /></feMerge>
            </filter>
          </defs>
          <rect x={15} y={20} width={65} height={65} rx={12} fill="#f97316" filter="url(#vec-drop)" />
          <g transform={`rotate(${turn / 3} 150 55)`}>
            <rect x={115} y={20} width={65} height={65} rx={12} fill="#f8fafc" filter="url(#vec-classic)" />
          </g>
        </svg>
      </Pad>
      <Pad title="Figma shadow, color matrix">
        <svg width={200} height={120}>
          <defs>
            <filter id="vec-figma" x={0} y={0} width={110} height={120} filterUnits="userSpaceOnUse" colorInterpolationFilters="sRGB">
              <feFlood floodOpacity={0} result="BackgroundImageFix" />
              <feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0" result="hardAlpha" />
              <feOffset dy={8} />
              <feGaussianBlur stdDeviation={6} />
              <feComposite in2="hardAlpha" operator="out" />
              <feColorMatrix type="matrix" values="0 0 0 0 0.55 0 0 0 0 0.36 0 0 0 0 0.96 0 0 0 0.6 0" />
              <feBlend mode="normal" in2="BackgroundImageFix" result="effect1_dropShadow" />
              <feBlend mode="normal" in="SourceGraphic" in2="effect1_dropShadow" result="shape" />
            </filter>
            <filter id="vec-sat"><feColorMatrix type="saturate" values="0.25" /></filter>
          </defs>
          <rect x={20} y={15} width={70} height={70} rx={14} fill="#f8fafc" filter="url(#vec-figma)" />
          <g filter="url(#vec-sat)">
            <rect x={110} y={10} width={40} height={50} fill="#ef4444" />
            <rect x={150} y={10} width={40} height={50} fill="#3b82f6" />
          </g>
          <circle cx={150} cy={90} r={18} fill="#a855f7" style={{ filter: "drop-shadow(3px 3px 2px rgba(0, 0, 0, 0.7)) blur(1px)" }} />
        </svg>
      </Pad>
      <Pad title="nested svg, viewBox">
        <svg width={200} height={120} viewBox="0 0 100 60">
          <svg x={10} y={10} width={40} height={40} viewBox="0 0 10 10">
            <circle cx={5} cy={5} r={5} fill="#f472b6" />
          </svg>
          <svg x={55} y={5} width={40} height={50} viewBox="0 0 10 10" preserveAspectRatio="xMidYMax meet">
            <rect width={10} height={10} fill="#818cf8" />
          </svg>
        </svg>
      </Pad>
    </AbsoluteFill>
  );
};

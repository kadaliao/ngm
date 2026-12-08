import { AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";
import { BarChart3, Check, Rocket, Sparkles, Star } from "lucide-react";
import { cn } from "./cn";

const features = [
  { icon: Rocket, title: "Fast", text: "Frames straight from the GPU", tone: "from-sky-400 to-blue-600" },
  { icon: Sparkles, title: "Familiar", text: "React, CSS and Tailwind as you write them", tone: "from-fuchsia-400 to-purple-600" },
  { icon: BarChart3, title: "Measured", text: "Same pixels, a fraction of the time", tone: "from-amber-300 to-orange-500" },
];

const Feature = ({ index, icon: Icon, title, text, tone }: (typeof features)[number] & { index: number }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({ frame: frame - 10 - index * 8, fps, config: { damping: 14 } });
  return (
    <div
      className={cn(
        "flex flex-col gap-4 rounded-2xl border border-white/10 bg-white/5 p-6 shadow-xl shadow-black/40",
        index === 1 && "ring-2 ring-fuchsia-400/60",
      )}
      style={{ opacity: enter, transform: `translateY(${(1 - enter) * 40}px)` }}
    >
      <div className={cn("flex size-12 items-center justify-center rounded-xl bg-gradient-to-br", tone)}>
        <Icon className="size-7 text-white" strokeWidth={2.25} />
      </div>
      <h3 className="card-title">{title}</h3>
      <p className="text-base leading-relaxed text-slate-300">{text}</p>
      <ul className="mt-auto space-y-2 text-sm text-slate-400">
        {["One binary", "No browser"].map((item) => (
          <li key={item} className="flex items-center gap-2">
            <Check className="size-4 text-emerald-400" />
            {item}
          </li>
        ))}
      </ul>
    </div>
  );
};

export const Showcase = () => {
  const frame = useCurrentFrame();
  const glow = interpolate(frame, [0, 120], [0, 360]);
  return (
    <AbsoluteFill className="bg-slate-950 font-sans">
      <div
        className="absolute -top-40 left-1/2 size-[640px] -translate-x-1/2 rounded-full bg-brand/30 blur-3xl"
        style={{ transform: `translateX(-50%) rotate(${glow}deg)` }}
      />
      <div className="relative flex h-full flex-col px-20 py-16">
        <div className="flex items-center gap-3">
          <span className="inline-flex items-center gap-1 rounded-full bg-brand/20 px-3 py-1 text-xs font-medium uppercase tracking-widest text-indigo-200">
            <Star className="size-3 fill-current" /> New
          </span>
          <span className="text-sm text-slate-400">ngm 0.2</span>
        </div>
        <h1 className="mt-6 max-w-3xl font-display text-6xl leading-tight font-bold tracking-tight text-white">
          Render <span className="bg-gradient-to-r from-cyan-300 via-indigo-300 to-pink-300 bg-clip-text text-transparent">Remotion</span> projects without a browser
        </h1>
        <p className="mt-4 max-w-2xl text-xl text-slate-400">Tailwind classes, npm packages and your components, unchanged.</p>
        <div className="mt-auto grid grid-cols-3 gap-6">
          {features.map((f, i) => (
            <Feature key={f.title} index={i} {...f} />
          ))}
        </div>
      </div>
    </AbsoluteFill>
  );
};

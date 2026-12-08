const H = 1080;

// ngm's vignette: color × (1 − 0.35·smoothstep(0.25, 1, r)), r the distance
// from the center in frame heights. Black at that alpha over the frame is
// the same multiplication; CSS joins the stops linearly.
export const vignette = (strength: number) => {
  const stops = Array.from({ length: 13 }, (_, i) => {
    const r = 0.25 + (0.75 * i) / 12;
    const u = (r - 0.25) / 0.75;
    return `rgba(0, 0, 0, ${(strength * u * u * (3 - 2 * u)).toFixed(4)}) ${(r * H).toFixed(1)}px`;
  });
  return `radial-gradient(circle ${2 * H}px at center, ${stops.join(", ")})`;
};

// Swaps flat colours in a drawing: recolor(svg, { "#ff5678": "#b8acee" }).
//
// Only fill="…" and stroke="…" values are touched (the safety check allows no other way to paint), and
// only attributes with exactly those names: data-fill="…" is left as it is. Colours are compared in
// one spelling, so "#F56", "#ff5566" and "#FF5566" are the same colour, which matters because SVGO
// shortens colours where it can. A colour the map names but the drawing does not use is reported in
// `missing`, so a drawing that changed upstream is refused instead of shown in the wrong colours.

const PAINT = /(?<=\s)(fill|stroke)="(#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6})"/g;

/** "#F56" -> "#ff5566"; anything that is not a 3- or 6-digit hex colour comes back as null. */
export function normalHex(value) {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value);
  if (!m) return null;
  const hex = m[1].toLowerCase();
  return hex.length === 3 ? `#${[...hex].map((c) => c + c).join("")}` : `#${hex}`;
}

export function recolor(svg, map) {
  const wanted = new Map();
  for (const [from, to] of Object.entries(map)) {
    const a = normalHex(from);
    const b = normalHex(to);
    if (!a || !b) throw new Error(`recolor: ${from} -> ${to} is not a pair of hex colours`);
    wanted.set(a, b);
  }
  const found = new Set();
  const out = svg.replace(PAINT, (whole, attr, value) => {
    const key = normalHex(value);
    const to = key && wanted.get(key);
    if (!to) return whole;
    found.add(key);
    return `${attr}="${to}"`;
  });
  return { svg: out, missing: [...wanted.keys()].filter((k) => !found.has(k)) };
}

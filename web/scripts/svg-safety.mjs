// What a vendored illustration may contain. The site shows these files as images, where a script
// could not run anyway, but the rule is kept strict so that a file is safe however it is used later
// (inlined, or opened directly from /_next/static): drawing elements and drawing attributes only,
// nothing that loads, links, styles or runs anything.

const ELEMENTS = new Set(["svg", "g", "path", "circle", "ellipse", "rect", "line", "polyline", "polygon"]);

const ATTRIBUTES = new Set([
  "xmlns", "viewBox", "d", "fill", "fill-rule", "fill-opacity", "clip-rule", "opacity",
  "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-opacity",
  "transform", "cx", "cy", "r", "rx", "ry", "x", "y", "width", "height", "points", "x1", "y1", "x2", "y2",
]);

// A paint is a plain colour or nothing: no url(#…) references, no currentColor tricks, no var().
const PAINT = /^(none|#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6})$/;

/**
 * The reasons a file is not acceptable; an empty list means it is.
 * @param {string} svg
 * @returns {string[]}
 */
export function problems(svg) {
  const found = [];
  const text = svg.trim();
  if (!text.startsWith("<svg")) found.push("does not start with <svg");
  if (!/^<svg[^>]*\sviewBox="0 0 [\d.]+ [\d.]+"/.test(text)) found.push("has no 0-based viewBox on the root");
  if (/<!|<\?/.test(text)) found.push("has a comment, doctype, CDATA or processing instruction");
  for (const tag of text.matchAll(/<\/?([a-zA-Z][\w:-]*)([^>]*)>/g)) {
    const [, name, rest] = tag;
    if (!ELEMENTS.has(name)) found.push(`element <${name}> is not allowed`);
    for (const attr of rest.matchAll(/([a-zA-Z_:][\w:.-]*)\s*=\s*"([^"]*)"/g)) {
      const [, key, value] = attr;
      if (!ATTRIBUTES.has(key)) found.push(`attribute ${key} on <${name}> is not allowed`);
      if ((key === "fill" || key === "stroke") && !PAINT.test(value)) found.push(`paint ${key}="${value}" is not a plain colour`);
    }
    // Anything left after removing the allowed attributes is something the scan did not understand.
    const leftover = rest.replace(/([a-zA-Z_:][\w:.-]*)\s*=\s*"[^"]*"/g, "").replace(/[\s/]/g, "");
    if (leftover) found.push(`unparsed text in <${name}>: ${leftover.slice(0, 40)}`);
  }
  return [...new Set(found)];
}

/** The root viewBox as numbers. */
export function viewBox(svg) {
  const m = svg.match(/viewBox="0 0 ([\d.]+) ([\d.]+)"/);
  if (!m) throw new Error("no viewBox");
  return { width: Number(m[1]), height: Number(m[2]) };
}

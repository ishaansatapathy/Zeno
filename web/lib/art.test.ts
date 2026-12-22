import fs from "node:fs";
import path from "node:path";

import { describe, expect, it } from "vitest";

import { normalHex, recolor } from "../scripts/recolor.mjs";
import { problems } from "../scripts/svg-safety.mjs";

const root = path.join(__dirname, "..", "art");
const sources = JSON.parse(fs.readFileSync(path.join(root, "sources.json"), "utf8")) as {
  licenses: Record<string, string>;
  sets: Record<string, { title: string; author: string; home: string; license: string }>;
  art: { set: string; name: string; url: string; recolor?: Record<string, string> }[];
};
const credits = fs.readFileSync(path.join(root, "CREDITS.md"), "utf8");

const onDisk = Object.keys(sources.sets).flatMap((set) => {
  const dir = path.join(root, set);
  return fs.existsSync(dir) ? fs.readdirSync(dir).map((file) => `${set}/${file}`) : [];
});

describe("illustrations", () => {
  it("are exactly the ones listed in art/sources.json", () => {
    const listed = sources.art.map((a) => `${a.set}/${a.name}.svg`);
    expect(onDisk.sort()).toEqual([...listed].sort());
  });

  it("are all public domain, from a known set", () => {
    for (const a of sources.art) {
      const set = sources.sets[a.set];
      expect(set, a.name).toBeDefined();
      expect(set!.license).toBe("CC0-1.0");
      expect(sources.licenses[set!.license]).toMatch(/^https:\/\//);
      expect(a.url).toMatch(/^https:\/\//);
    }
  });

  it("are each credited with their source", () => {
    for (const a of sources.art) {
      expect(credits).toContain(`${a.set}/${a.name}.svg`);
      expect(credits).toContain(a.url);
    }
  });

  it.each(onDisk)("%s holds drawing and nothing else", (file) => {
    const svg = fs.readFileSync(path.join(root, file), "utf8");
    expect(problems(svg)).toEqual([]);
  });
});

describe("the safety check itself", () => {
  const ok = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path fill="#000" d="M0 0h10v10z"/></svg>';

  it("accepts a plain drawing", () => {
    expect(problems(ok)).toEqual([]);
  });

  it.each([
    ["a script", ok.replace("<path", '<script>alert(1)</script><path')],
    ["an event handler", ok.replace("<path", '<path onload="alert(1)"')],
    ["a linked image", ok.replace("<path", '<image href="https://example.com/x.png"/><path')],
    ["a foreign object", ok.replace("<path", "<foreignObject></foreignObject><path")],
    ["a style sheet", ok.replace("<path", "<style>*{}</style><path")],
    ["a paint that references something", ok.replace('fill="#000"', 'fill="url(#g)"')],
    ["an unquoted attribute", ok.replace('fill="#000"', "fill=#000")],
    ["a missing viewBox", ok.replace(' viewBox="0 0 10 10"', "")],
    ["a comment", ok.replace("<path", "<!-- x --><path")],
  ])("refuses %s", (_, svg) => {
    expect(problems(svg)).not.toEqual([]);
  });
});

describe("recolouring", () => {
  it.each([
    ["#F56", "#ff5566"],
    ["#ff5566", "#ff5566"],
    ["#FF5566", "#ff5566"],
  ])("spells %s as %s", (value, spelled) => {
    expect(normalHex(value)).toBe(spelled);
  });

  it.each(["red", "ff5566", "#ff55", "#ff556677", "#ggg", ""])("does not take %j for a colour", (value) => {
    expect(normalHex(value)).toBeNull();
  });

  const drawing =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path fill="#F56" stroke="#ff5566" d="M0 0h10v10z"/><path fill="#000" d="M0 0h5v5z"/></svg>';

  it("swaps a colour however it is spelled, in fills and in strokes", () => {
    const { svg, missing } = recolor(drawing, { "#FF5566": "#b8acee" });
    expect(missing).toEqual([]);
    expect(svg).toBe(drawing.replace('fill="#F56"', 'fill="#b8acee"').replace('stroke="#ff5566"', 'stroke="#b8acee"'));
  });

  it("leaves other colours alone, and attributes that only end in fill", () => {
    const lookalike = drawing.replace('<path fill="#000"', '<path data-fill="#ff5566" fill="#000"');
    const { svg } = recolor(lookalike, { "#ff5566": "#b8acee" });
    expect(svg).toContain('data-fill="#ff5566"');
    expect(svg).toContain('fill="#000"');
  });

  it("reports a colour it was asked to swap but did not find", () => {
    expect(recolor(drawing, { "#ff5566": "#b8acee", "#abc": "#123456" }).missing).toEqual(["#aabbcc"]);
  });

  it("refuses a map that is not made of hex colours", () => {
    expect(() => recolor(drawing, { red: "#000000" })).toThrow(/not a pair of hex colours/);
    expect(() => recolor(drawing, { "#000": "black" })).toThrow(/not a pair of hex colours/);
  });

  it("was applied to every drawing that lists colours to change", () => {
    const changed = sources.art.filter((a) => a.recolor);
    expect(changed.length).toBeGreaterThan(0);
    for (const a of changed) {
      const svg = fs.readFileSync(path.join(root, a.set, `${a.name}.svg`), "utf8");
      const used = new Set([...svg.matchAll(/\s(?:fill|stroke)="(#[0-9a-fA-F]{3,6})"/g)].map((m) => normalHex(m[1]!)));
      for (const [from, to] of Object.entries(a.recolor!)) {
        expect(used.has(normalHex(from)), `${a.name} still has ${from}`).toBe(false);
        expect(used.has(normalHex(to)), `${a.name} has no ${to}`).toBe(true);
      }
    }
  });
});

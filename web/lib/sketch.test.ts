import { describe, expect, it } from "vitest";

import { arrowhead, box, circle, line, pill, polygon, rect, shape, slice, stroke, tick, tidy } from "./sketch";

describe("tidy", () => {
  it("rounds every number to a tenth and keeps the commands", () => {
    expect(tidy("M0.7295 -0.8569 C10.8187 0.8117, 20.05 3, 1e-7 -0.04")).toBe("M0.7 -0.9 C10.8 0.8, 20.1 3, 0 0");
  });

  it("never writes -0", () => {
    expect(tidy("M-0.01 -0.04")).toBe("M0 0");
  });
});

describe("box", () => {
  it("draws the same box for the same seed, so the server never sends a different wobble", () => {
    expect(box(400, 343, 11, 3)).toEqual(box(400, 343, 11, 3));
  });

  it("draws a different box for a different seed", () => {
    expect(box(400, 343, 11).outlines[0]).not.toBe(box(400, 343, 12).outlines[0]);
  });

  it("gives one outline per variant, each different, and one fill", () => {
    const { fill, outlines } = box(176, 176, 31, 3);
    expect(outlines).toHaveLength(3);
    expect(new Set(outlines).size).toBe(3);
    expect(fill).toMatch(/^M/);
  });

  it("stays close to its bounds, so a frame's line is not cut off", () => {
    const numbers = (d: string) => (d.match(/-?\d+(\.\d+)?/g) ?? []).map(Number);
    const w = 318;
    const h = 62;
    const { fill, outlines } = box(w, h, 23, 3);
    for (const d of [fill, ...outlines]) {
      const values = numbers(d);
      const xs = values.filter((_, i) => i % 2 === 0);
      const ys = values.filter((_, i) => i % 2 === 1);
      expect(Math.min(...xs)).toBeGreaterThan(-4);
      expect(Math.max(...xs)).toBeLessThan(w + 4);
      expect(Math.min(...ys)).toBeGreaterThan(-4);
      expect(Math.max(...ys)).toBeLessThan(h + 4);
    }
  });
});

describe("stroke and arrowhead", () => {
  it("draw one path each, the same every time", () => {
    const points = [[442, 387], [470, 374], [490, 308], [512, 300]] as const;
    expect(stroke(points, 41)).toBe(stroke(points, 41));
    expect(stroke(points, 41).match(/M/g)).toHaveLength(1);
    expect(arrowhead([490, 308], [512, 300], 61)).toMatch(/^M/);
  });

  it("puts the arrow's tip where the line ends", () => {
    const d = arrowhead([0, 0], [100, 0], 5);
    // The tip is the middle point of the three; rough.js moves it by less than a unit at this roughness.
    const values = (d.match(/-?\d+(\.\d+)?/g) ?? []).map(Number);
    const nearTip = values.some((v, i) => i % 2 === 0 && Math.abs(v - 100) < 1.5);
    expect(nearTip).toBe(true);
  });
});

describe("shapes in parts", () => {
  const numbers = (d: string) => (d.match(/-?\d+(\.\d+)?/g) ?? []).map(Number);

  it("sorts a solid shape into a fill and an outline, with no hatching", () => {
    const p = circle(50, 50, 80, 1, { fill: "solid" });
    expect(p.fill).toMatch(/^M/);
    expect(p.outline).toMatch(/^M/);
    expect(p.hatch).toBe("");
  });

  it("sorts a pencil-shaded shape into hatching and an outline, with no solid fill", () => {
    const p = slice(50, 50, 80, -Math.PI / 2, Math.PI, 2, { fill: "hatch" });
    expect(p.hatch).toMatch(/^M/);
    expect(p.outline).toMatch(/^M/);
    expect(p.fill).toBe("");
  });

  it("gives an unfilled shape only its outline", () => {
    for (const p of [rect(0, 0, 10, 10, 4), line(0, 0, 10, 10, 7)]) {
      expect(p.outline).toMatch(/^M/);
      expect(p.fill).toBe("");
      expect(p.hatch).toBe("");
    }
  });

  it("draws the same shape for the same seed", () => {
    expect(shape(pill(0, 0, 200, 50), 3, { fill: "solid" })).toEqual(shape(pill(0, 0, 200, 50), 3, { fill: "solid" }));
    expect(polygon([[0, 0], [30, 10], [0, 20]], 6)).toEqual(polygon([[0, 0], [30, 10], [0, 20]], 6));
  });

  it("keeps a pill inside its box, give or take the wobble", () => {
    const p = shape(pill(10, 20, 200, 50), 3, { fill: "solid" });
    const values = numbers(p.outline);
    const xs = values.filter((_, i) => i % 2 === 0);
    const ys = values.filter((_, i) => i % 2 === 1);
    // These include the curves' control points, which sit a little outside the line they bend; the
    // allowance is under half the height of the pill, far less than a shape gone astray.
    const slack = 10;
    expect(Math.min(...xs)).toBeGreaterThan(10 - slack);
    expect(Math.max(...xs)).toBeLessThan(210 + slack);
    expect(Math.min(...ys)).toBeGreaterThan(20 - slack);
    expect(Math.max(...ys)).toBeLessThan(70 + slack);
  });

  it("draws a tick as one stroke that ends up and to the right of its corner", () => {
    const d = tick(100, 100, 40, 5);
    expect(d.match(/M/g)).toHaveLength(1);
    const values = numbers(d);
    const [x, y] = values.slice(-2) as [number, number];
    expect(x).toBeGreaterThan(115);
    expect(y).toBeLessThan(70);
  });
});

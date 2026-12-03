import { describe, expect, it } from "vitest";

import { autoGrade, draftFromPlan, emptyProject, neutralGrade, normalizeCue, restoreProject, reviseCue, timecode } from "./project";

describe("Studio projects", () => {
  it("bounds provider output to the trim, separates graphics and motion, and ignores injected assets", () => {
    const base = { ...emptyProject("source.mp4", 30), start: 2, end: 20 };
    const draft = draftFromPlan({ palette: "jade", cues: [
      { kind: "title", start: 0, end: 1, title: "Outside trim" },
      { kind: "diagram", start: 3, end: 8, title: "Flow", labels: ["Producer", "Broker", "Consumer"], beats: [0, 2, 500] },
      { kind: "title", start: 4, end: 6, title: "Competing title" },
      { kind: "zoom", start: 4, end: 6, amount: 10 },
      { kind: "still", start: 10, end: 12, image: "data:image/jpeg;base64,ZGF0YQ==" },
    ] }, base, 30);
    expect(draft.palette).toBe("jade");
    expect(draft.cues.map(({ kind }) => kind)).toEqual(["diagram", "zoom"]);
    expect(draft.cues[0].beats).toEqual([0, 2, 4.88]);
    expect(draft.cues[1].amount).toBe(1.25);
    expect(base.cues).toEqual([]);
  });

  it("round-trips manual resources without accepting external media pointers", () => {
    const base = emptyProject("source.mp4", 12);
    expect(normalizeCue({ kind: "still", start: 0, end: 2, image: "https://example.test/still.jpg" }, 12, "bad")).toBeNull();
    const still = normalizeCue({ kind: "still", start: 2, end: 5, image: "data:image/jpeg;base64,ZGF0YQ==" }, 12, "manual");
    expect(still).not.toBeNull();
    const saved = JSON.parse(JSON.stringify({ ...base, cues: [still] }));
    expect(restoreProject(saved, 12).cues[0].image).toBe(still?.image);
    expect(draftFromPlan({ cues: [] }, restoreProject(saved, 12), 12).cues[0].image).toBe(still?.image);
  });

  it("makes a bounded correction from dark footage and preserves a neutral fallback", () => {
    expect(autoGrade([])).toEqual(neutralGrade);
    const grade = autoGrade([{ luma: 0.14, spread: 0.09, chroma: 0.07, tint: -0.18 }]);
    expect(grade.exposure).toBeGreaterThan(0);
    expect(grade.contrast).toBeGreaterThan(1);
    expect(grade.saturation).toBeGreaterThan(1);
    expect(grade.warmth).toBeLessThanOrEqual(0.028);
    expect(timecode(59.999)).toBe("00:59.99");
    expect(timecode(60)).toBe("01:00.00");
  });

  it("revises only the selected cue and keeps its timing, type, and source bounded", () => {
    const project = draftFromPlan({ cues: [
      { kind: "diagram", start: 1, end: 8, title: "Flow", labels: ["First", "Second"], beats: [0, 2] },
      { kind: "zoom", start: 3, end: 5, amount: 1.05 },
    ] }, emptyProject("source.mp4", 10), 10);
    const next = reviseCue({ cues: [{ kind: "still", beats: [0, 2.25] }] }, project, project.cues[0], 10);
    expect(next.cues[0]).toMatchObject({ kind: "diagram", start: 1, end: 8, beats: [0, 2.25] });
    expect(next.cues[1]).toBe(project.cues[1]);
    expect(() => reviseCue({ cues: [{}] }, project, project.cues[0], 10)).toThrow();
  });
});

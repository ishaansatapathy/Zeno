import { describe, expect, it } from "vitest";

import { clock, playerClock } from "./clock";

describe("clock", () => {
  it.each([
    [0, "00:00"],
    [42, "00:42"],
    [59, "00:59"],
    [60, "01:00"],
    [3599, "59:59"],
    [6000, "100:00"],
    [42.9, "00:42"],
    [-5, "00:00"],
  ])("%s seconds reads %s", (seconds, text) => {
    expect(clock(seconds)).toBe(text);
  });
});

describe("playerClock", () => {
  it.each([
    [0, "0:00"],
    [42, "0:42"],
    [97, "1:37"],
    [252, "4:12"],
    [3665, "61:05"],
    [251.99, "4:11"],
    [-1, "0:00"],
  ])("%s seconds reads %s", (seconds, text) => {
    expect(playerClock(seconds)).toBe(text);
  });
});

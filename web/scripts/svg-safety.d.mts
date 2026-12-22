/** The reasons a file is not acceptable as a vendored illustration; an empty list means it is. */
export function problems(svg: string): string[];

/** The root viewBox as numbers. */
export function viewBox(svg: string): { width: number; height: number };

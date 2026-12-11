// Shared by the scenarios. BASE is the API as the load generator sees it.
export const BASE = __ENV.BASE || "http://host.docker.internal:8080";
export const USERS = Number(__ENV.USERS || 20000);

// Every virtual user gets its own client address, the way real visitors do. The API must be started with
// TRUSTED_PROXY_HOPS=1 for this header to be believed; without it every request counts against one address and the
// per-address budgets (which are the point of a limiter) refuse nearly everything.
export function address(vu, iter) {
  const n = vu * 100003 + iter;
  return `10.${(n >> 16) & 255}.${(n >> 8) & 255}.${n & 255}`;
}

export const WORDS = [
  "python", "rust", "cooking", "guitar", "photography", "finance", "yoga", "design", "marketing", "chess",
  "baking", "statistics", "piano", "writing", "drawing", "excel", "spanish", "history", "physics", "robotics",
  "gardening", "fitness", "editing", "sql", "javascript", "negotiation", "painting", "biology", "economics", "swift",
];

// A load shape: hold at each arrival rate (requests or logins per second) for `hold`, so the first rate at which
// latency or errors turn is visible, and the generator never decides the rate (arrival-rate executors keep going
// when the server slows down; closed-loop ones back off and hide the problem).
export function ramp(rates, hold, preAllocatedVUs, maxVUs) {
  return {
    executor: "ramping-arrival-rate",
    startRate: rates[0],
    timeUnit: "1s",
    preAllocatedVUs,
    maxVUs,
    stages: rates.map((target) => ({ target, duration: hold })),
  };
}

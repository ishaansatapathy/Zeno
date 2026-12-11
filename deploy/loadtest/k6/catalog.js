// Anonymous browsing: a search (70% by default) or a course page, as a visitor arriving from a link would do.
// The responses are marked cacheable (`public, max-age=60`), but nothing between here and the API caches them, so this
// is the cost of a cold edge. With a CDN or Caddy cache in front, most of these would never arrive.
import http from "k6/http";
import { check } from "k6";
import { BASE, WORDS, address, ramp } from "./common.js";

// SEARCH_SHARE is the fraction of requests that are searches (the rest are course pages); 0.7 unless told otherwise.
const searchShare = Number(__ENV.SEARCH_SHARE ?? 0.7);
const rates = (__ENV.RATES || "50,100,200,400,800").split(",").map(Number);

export const options = {
  scenarios: { catalog: ramp(rates, __ENV.HOLD || "30s", 100, 1000) },
  thresholds: { http_req_failed: ["rate<0.01"] },
  summaryTrendStats: ["avg", "med", "p(90)", "p(95)", "p(99)", "max"],
};

export default function () {
  const headers = { "X-Forwarded-For": address(__VU, __ITER) };
  let res;
  if (Math.random() < searchShare) {
    const q = WORDS[Math.floor(Math.random() * WORDS.length)];
    res = http.get(`${BASE}/v1/public/courses?q=${q}`, { headers, tags: { name: "search" } });
  } else {
    const n = 1 + Math.floor(Math.random() * 20000);
    res = http.get(`${BASE}/v1/public/courses/load-course-${n}`, { headers, tags: { name: "course page" } });
  }
  check(res, { "200": (r) => r.status === 200 });
}

// A sign-in storm: each arrival is a different student with the right password. Password hashing is deliberately slow
// (it is the cost an attacker pays too), so this is the scenario that shows how many cores sign-ins need.
import http from "k6/http";
import { check } from "k6";
import { BASE, USERS, address, ramp } from "./common.js";

const rates = (__ENV.RATES || "5,10,20,40").split(",").map(Number);
const PASSWORD = __ENV.PASSWORD || "load-test-password-1";

export const options = {
  scenarios: { login: ramp(rates, __ENV.HOLD || "30s", 50, 400) },
  thresholds: { http_req_failed: ["rate<0.01"] },
  summaryTrendStats: ["avg", "med", "p(90)", "p(95)", "p(99)", "max"],
};

export default function () {
  const n = 1 + Math.floor(Math.random() * USERS);
  const res = http.post(
    `${BASE}/v1/auth/login`,
    JSON.stringify({ email: `student${n}@load.test`, password: PASSWORD }),
    { headers: { "Content-Type": "application/json", "X-Forwarded-For": address(__VU, __ITER), Origin: __ENV.ORIGIN || "http://localhost:3000" } },
  );
  check(res, { "200": (r) => r.status === 200 });
}

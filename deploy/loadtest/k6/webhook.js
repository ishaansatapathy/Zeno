// A burst of signed payment-provider events. The events are ones the API records and does not act on
// (`settlement.processed`), so this measures taking in and storing a callback (signature check, one insert), not
// enrolling anyone. Needs PAYMENT_PROVIDER=razorpay with RAZORPAY_WEBHOOK_SECRET matching WEBHOOK_SECRET here.
import http from "k6/http";
import crypto from "k6/crypto";
import { check } from "k6";
import { BASE, address, ramp } from "./common.js";

const rates = (__ENV.RATES || "50,100,200,400").split(",").map(Number);
const SECRET = __ENV.WEBHOOK_SECRET || "load-test-webhook-secret";

export const options = {
  scenarios: { webhook: ramp(rates, __ENV.HOLD || "30s", 50, 500) },
  thresholds: { http_req_failed: ["rate<0.01"] },
  summaryTrendStats: ["avg", "med", "p(90)", "p(95)", "p(99)", "max"],
};

export default function () {
  const body = JSON.stringify({ event: "settlement.processed", payload: {}, created_at: Math.floor(Date.now() / 1000) });
  const signature = crypto.hmac("sha256", SECRET, body, "hex");
  const res = http.post(`${BASE}/v1/webhooks/razorpay`, body, {
    headers: {
      "Content-Type": "application/json",
      "X-Razorpay-Signature": signature,
      "X-Razorpay-Event-Id": `evt_${__VU}_${__ITER}_${Date.now()}`,
      "X-Forwarded-For": address(__VU, __ITER),
    },
  });
  check(res, { "200": (r) => r.status === 200 });
}

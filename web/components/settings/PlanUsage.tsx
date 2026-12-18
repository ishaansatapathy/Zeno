"use client";

import { useCallback, useEffect, useState, type ReactNode } from "react";

import { Notice } from "@/components/auth/controls";
import { describeFailure } from "@/components/auth/messages";
import { api, type Schemas } from "@/lib/api/client";
import { formatBytes } from "@/lib/bytes";
import { alertText, formatDay, formatDuration, monthName, planNotice, recentMonths } from "@/lib/usage";

type State<T> = { phase: "loading" } | { phase: "failed"; message: string } | { phase: "ready"; value: T };

const button = "caps fillup fillup-ink h-12 bg-silver px-8 text-ink disabled:cursor-wait disabled:opacity-70";

function Loading({ what }: { what: string }) {
  return (
    <div role="status">
      <span className="sr-only">Loading {what}</span>
      <div aria-hidden="true" className="h-3 w-full max-w-md bg-raise" />
    </div>
  );
}

function Failed({ message, retry }: { message: string; retry: () => void }) {
  return (
    <div className="space-y-4">
      <Notice tone="error">{message}</Notice>
      <button type="button" onClick={retry} className={button}>
        Try again
      </button>
    </div>
  );
}

/** A list of "what: figure" lines, as a description list so a screen reader reads each pair together. */
function Facts({ children }: { children: ReactNode }) {
  return <dl className="grid max-w-xl grid-cols-[max-content_1fr] gap-x-8 gap-y-3 text-[0.95rem]">{children}</dl>;
}

function Fact({ term, children, note }: { term: string; children: ReactNode; note?: string }) {
  return (
    <>
      <dt className="text-mute">{term}</dt>
      <dd className="text-paper">
        {children}
        {note ? <span className="mt-1 block text-[0.8rem] text-mute">{note}</span> : null}
      </dd>
    </>
  );
}

const optional = (value: number | null | undefined, say: (n: number) => string, none: string) => (typeof value === "number" ? say(value) : none);

/** Which plan, what it allows, and where its period stands. */
export function Plan() {
  const [state, setState] = useState<State<Schemas["PlanResponse"]>>({ phase: "loading" });

  const load = useCallback(async () => {
    setState({ phase: "loading" });
    const result = await api.account.plan();
    setState(result.ok ? { phase: "ready", value: result.data.plan } : { phase: "failed", message: describeFailure(result.error) });
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  if (state.phase === "loading") return <Loading what="your plan" />;
  if (state.phase === "failed") return <Failed message={state.message} retry={() => void load()} />;

  const plan = state.value;
  const notice = planNotice(plan);
  const paidUntil = plan.stage === "current" && plan.ends_at ? formatDay(plan.ends_at) : null;
  return (
    <div>
      {notice ? <Notice tone={notice.tone}>{notice.text}</Notice> : null}
      <p className="text-[1.05rem] text-paper">
        {plan.name}
        {paidUntil ? <span className="text-mute"> · paid until {paidUntil}</span> : null}
      </p>
      <div className="mt-6">
        <Facts>
          <Fact term="Storage">{formatBytes(plan.limits.storage_bytes)}</Fact>
          <Fact term="Videos">{optional(plan.limits.videos, String, "No cap")}</Fact>
          <Fact term="People in a workspace">{plan.limits.workspace_people}</Fact>
          <Fact term="Watch time a month" note="Reported below. Viewers are never stopped from watching.">
            {optional(plan.limits.watch_seconds_monthly, formatDuration, "No amount set")}
          </Fact>
        </Facts>
      </div>
    </div>
  );
}

/** One month of use. */
export function Usage() {
  const months = useState(() => recentMonths(new Date(), 6))[0];
  const [month, setMonth] = useState(months[0]);
  const [state, setState] = useState<State<Schemas["UsageResponse"]>>({ phase: "loading" });

  const load = useCallback(async () => {
    setState({ phase: "loading" });
    const result = await api.account.usage(month);
    setState(result.ok ? { phase: "ready", value: result.data.usage } : { phase: "failed", message: describeFailure(result.error) });
  }, [month]);
  useEffect(() => {
    void load();
  }, [load]);

  const picker = (
    <div className="mb-6">
      <label htmlFor="usage-month" className="label">
        Month
      </label>
      <select
        id="usage-month"
        value={month}
        onChange={(event) => setMonth(event.target.value)}
        className="mt-2 block h-12 w-full max-w-xs border border-line-hi bg-ink px-4 text-[0.95rem] text-paper"
      >
        {months.map((value) => (
          <option key={value} value={value}>
            {monthName(value)}
          </option>
        ))}
      </select>
    </div>
  );

  if (state.phase === "loading") return <div>{picker}<Loading what="your usage" /></div>;
  if (state.phase === "failed") return <div>{picker}<Failed message={state.message} retry={() => void load()} /></div>;

  const usage = state.value;
  const { watch } = usage;
  const days = usage.daily.filter((day) => day.watch_seconds > 0 || day.transcode_media_seconds > 0).reverse();
  return (
    <div>
      {picker}
      {usage.alerts.length > 0 ? (
        <ul aria-label="Limits you are close to" className="mb-6 space-y-3">
          {usage.alerts.map((alert) => (
            <li key={alert.metric} className={`border px-4 py-3 text-[0.875rem] leading-relaxed ${alert.level === "limit" ? "border-fault/50 text-fault" : "border-line-hi text-paper"}`}>
              {alertText(alert)}
            </li>
          ))}
        </ul>
      ) : null}
      <Facts>
        <Fact term="Watched">{formatDuration(watch.total_seconds)}</Fact>
        {typeof watch.projected_seconds === "number" ? (
          <Fact term="At this pace" note="The month so far, stretched over all its days.">
            {formatDuration(watch.projected_seconds)}
          </Fact>
        ) : null}
        <Fact term="Data sent, about" note="An estimate from the lowest and highest quality Zeno encodes, not a measurement: Zeno does not record which quality each viewer got.">
          {watch.total_seconds === 0
            ? "0 bytes"
            : `${formatBytes(watch.delivery_estimate.at_lowest_quality_bytes)} to ${formatBytes(watch.delivery_estimate.at_highest_quality_bytes)}`}
        </Fact>
        <Fact term="Kept now" note="At the end of the latest day counted.">
          {formatBytes(usage.storage_bytes_latest)} in {usage.videos_latest === 1 ? "1 video" : `${usage.videos_latest} videos`}
        </Fact>
        <Fact term="Most kept">{formatBytes(usage.storage_bytes_peak)}</Fact>
        <Fact term="Video processed" note="Minutes of video put through encoding.">
          {formatDuration(usage.transcode_media_seconds)}
        </Fact>
      </Facts>
      <p className="mt-5 text-[0.8rem] text-mute">
        Days are counted in UTC and rebuilt every hour
        {usage.as_of ? `; last rebuilt ${new Date(usage.as_of).toLocaleString()}` : ""}.
      </p>
      {days.length > 0 ? (
        <div className="mt-8 max-w-xl overflow-x-auto">
          <table className="w-full text-left text-[0.9rem]">
            <caption className="label pb-3 text-left">Days with watching or processing, newest first</caption>
            <thead>
              <tr className="text-mute">
                <th scope="col" className="py-2 pr-6 font-normal">Day</th>
                <th scope="col" className="py-2 pr-6 font-normal">Watched</th>
                <th scope="col" className="py-2 font-normal">Processed</th>
              </tr>
            </thead>
            <tbody>
              {days.map((day) => (
                <tr key={day.day} className="border-t border-line">
                  <th scope="row" className="py-2 pr-6 font-normal text-paper">{formatDay(`${day.day}T00:00:00Z`)}</th>
                  <td className="py-2 pr-6 text-paper">{formatDuration(day.watch_seconds)}</td>
                  <td className="py-2 text-paper">{formatDuration(day.transcode_media_seconds)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
    </div>
  );
}

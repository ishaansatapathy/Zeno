"use client";

import { useEffect, useState, type FormEvent } from "react";

import { api, type Result, type Schemas } from "@/lib/api/client";
import { button, Empty, ErrorNotice, input, surface } from "@/components/courses/controls";
import { istTime, money } from "@/components/courses/format";

import type { Announce } from "./AccountDirectory";
import type { Confirmation } from "./ReasonDialog";

const names: Record<Schemas["ConsoleSection"], string> = {
  orders: "Orders", webhooks: "Webhook review", jobs: "Jobs", live: "Live sessions",
  videos: "Videos", flags: "Feature flags", audit: "Audit log",
};

type Controls = { admin: boolean; confirm: (options: Confirmation) => void; announce: Announce };

export function Operations({ section, admin, confirm, announce }: Controls & { section: Schemas["ConsoleSection"] }) {
  const [offset, setOffset] = useState(0);
  const [refresh, setRefresh] = useState(0);
  const [list, setList] = useState<Result<Schemas["ConsolePage"]>>();
  const [openOrder, setOpenOrder] = useState<string>();
  const [key, setKey] = useState("");
  const [enabled, setEnabled] = useState(true);

  useEffect(() => {
    let current = true;
    void api.admin.operations(section, offset).then((result) => { if (current) setList(result); });
    return () => { current = false; };
  }, [section, offset, refresh]);

  function go(next: number) {
    setList(undefined);
    setOffset(next);
  }

  function update(title: string, description: string, run: Confirmation["run"]) {
    confirm({ title, description, run: async (note) => {
      const result = await run(note);
      if (result.ok) setRefresh((n) => n + 1);
      return announce(result, `${title} completed.`);
    } });
  }

  function setFlag(key: string, enabled: boolean) {
    update(enabled ? "Enable flag" : "Disable flag", `Set ${key} to ${enabled ? "enabled" : "disabled"}.`,
      (reason) => api.admin.flag(key, enabled, reason));
  }

  function createFlag(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFlag(key.trim(), enabled);
  }

  return <section aria-labelledby="operations-title" className="space-y-4">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h2 id="operations-title" className="text-2xl font-medium">{names[section]}</h2>
      <button type="button" className={button} onClick={() => setRefresh((n) => n + 1)}>Refresh</button>
    </div>
    {section === "flags" && admin && <form className={`${surface} flex flex-wrap items-end gap-3 p-4`} onSubmit={createFlag}>
      <label className="w-full max-w-sm text-sm">Flag key
        <input className={`${input} mt-1`} value={key} required minLength={2} maxLength={64} pattern="[a-z][a-z0-9_]+" onChange={(event) => setKey(event.target.value)} />
      </label>
      <label className="min-w-32 text-sm">Value
        <select className={`${input} mt-1`} value={enabled ? "enabled" : "disabled"} onChange={(event) => setEnabled(event.target.value === "enabled")}>
          <option value="enabled">Enabled</option><option value="disabled">Disabled</option>
        </select>
      </label>
      <button className={button} type="submit">Save flag</button>
    </form>}
    {openOrder && <OrderDetail key={openOrder} id={openOrder} admin={admin} confirm={confirm} close={() => setOpenOrder(undefined)} />}
    {!list && <p className="text-sm text-mute" role="status">Loading {names[section].toLowerCase()}…</p>}
    {list?.ok === false && <ErrorNotice message={list.error.message} retry={() => setRefresh((n) => n + 1)} />}
    {list?.ok && (list.data.rows.length === 0 ? <Empty>No records to display.</Empty>
      : <ul aria-label={`${names[section]} results`} className={`${surface} divide-y divide-line`}>
        {list.data.rows.map((row) => <li key={row.id} className="grid min-w-0 gap-2 p-4 md:grid-cols-[minmax(0,1fr)_minmax(9rem,13rem)_auto]">
          <div className="min-w-0">
            <p className="break-words font-medium">{row.label}</p>
            <p className="mt-1 break-words text-sm text-mute">{row.detail}</p>
            {section !== "flags" && section !== "audit" && <p className="mt-1 break-all font-mono text-xs text-mute">{row.id}</p>}
          </div>
          <div>
            <p className="break-words text-sm capitalize">{row.status}</p>
            <time dateTime={row.recorded_at} className="text-xs text-mute">{istTime(row.recorded_at)} IST</time>
          </div>
          <div>
            {section === "orders" && <button type="button" className={button} onClick={() => setOpenOrder(row.id)} aria-label={`View order ${row.id}`}>View order</button>}
            {section === "flags" && admin && <button type="button" className={button} onClick={() => setFlag(row.id, row.status === "Disabled")} aria-label={`${row.status === "Enabled" ? "Disable" : "Enable"} flag ${row.id}`}>{row.status === "Enabled" ? "Disable" : "Enable"}</button>}
            {section === "videos" && admin && <button type="button" className={`${button} !text-fault`}
              aria-label={`Take down ${row.label}`} onClick={() => update("Take down video", `Remove ${row.label} from playback and draft courses that use it.`, (reason) => api.admin.takeDown(row.id, reason))}>Take down</button>}
            {section === "jobs" && admin && row.status === "Failed" && row.label === "transcode" && <button type="button" className={button}
              onClick={() => update("Retry transcode", `Queue a new attempt for job ${row.id}.`, (reason) => api.admin.retry(row.id, reason))}>Retry transcode</button>}
          </div>
        </li>)}
      </ul>)}
    {(offset > 0 || (list?.ok && list.data.next != null)) && <nav className="flex justify-end gap-2" aria-label="Operations pages">
      <button type="button" className={button} disabled={offset === 0} onClick={() => go(Math.max(0, offset - 25))}>Previous</button>
      <button type="button" className={button} disabled={!list?.ok || list.data.next == null}
        onClick={() => { if (list?.ok && list.data.next != null) go(list.data.next); }}>Next</button>
    </nav>}
  </section>;
}

function OrderDetail({ id, admin, confirm, close }: {
  id: string; admin: boolean; confirm: Controls["confirm"]; close: () => void;
}) {
  const [order, setOrder] = useState<Result<Schemas["ConsoleOrderDetail"]>>();
  const [raw, setRaw] = useState<{ label: string; text: string }>();

  useEffect(() => {
    let current = true;
    void api.admin.order(id).then((result) => { if (current) setOrder(result); });
    return () => { current = false; };
  }, [id]);

  function reveal(source: Schemas["PayloadSource"], event: Schemas["ConsoleOrderEvent"]) {
    confirm({
      title: "View raw payload", description: "This may contain provider-supplied personal data. Your access will be recorded.",
      run: async (reason) => {
        const response = await api.admin.payload(id, { source, event_id: event.id, reason });
        if (response.ok) setRaw({ label: event.label, text: JSON.stringify(response.data.payload, null, 2) ?? "" });
        return response;
      },
    });
  }

  return <section className={`${surface} min-w-0 space-y-4 p-4`} aria-label="Order detail">
    <div className="flex items-start justify-between gap-3">
      <div className="min-w-0"><h3 className="text-xl font-medium">Order detail</h3><p className="break-all text-xs text-mute">{id}</p></div>
      <button type="button" className={button} onClick={close}>Close</button>
    </div>
    {!order && <p role="status" className="text-sm text-mute">Loading order…</p>}
    {order?.ok === false && <ErrorNotice message={order.error.message} />}
    {order?.ok && <>
      <p className="text-sm">{money(order.data.order.amount_paise)} · <span className="capitalize">{order.data.order.status}</span></p>
      <div className="grid gap-4 md:grid-cols-2">
        {([{ title: "Payments", source: "payment", rows: order.data.payments }, { title: "Webhook events", source: "webhook", rows: order.data.webhooks }] as const).map(({ title, source, rows }) =>
          <div key={source} className="min-w-0">
            <h4 className="font-medium">{title}</h4>
            {rows.length === 0 ? <p className="mt-2 text-sm text-mute">No records.</p> : <ul className="mt-2 divide-y divide-line-hi">
              {rows.map((row) => <li key={row.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                <div className="min-w-0"><p className="break-words text-sm">{row.label} · {row.status}</p><time className="text-xs text-mute" dateTime={row.recorded_at}>{istTime(row.recorded_at)} IST</time></div>
                {admin && <button type="button" className={button} onClick={() => reveal(source, row)} aria-label={`View raw payload for ${row.label}`}>Raw payload</button>}
              </li>)}
            </ul>}
          </div>,
        )}
      </div>
    </>}
    {raw && <div className="rounded-lg border border-line-hi bg-ink p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="break-words font-medium">Raw payload · {raw.label}</h4>
        <button type="button" className={button} onClick={() => setRaw(undefined)}>Hide payload</button>
      </div>
      <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-all font-mono text-xs text-paper" tabIndex={0} aria-label="Raw provider payload">{raw.text}</pre>
    </div>}
  </section>;
}

"use client";

import { useEffect, useState, type FormEvent } from "react";

import { button, Empty, ErrorNotice, input, surface } from "@/components/courses/controls";
import { count, istTime } from "@/components/courses/format";
import { api, type Result, type Schemas } from "@/lib/api/client";

import type { Confirmation } from "./ReasonDialog";

export type Announce = (result: Result<unknown>, message: string) => Result<unknown>;

const accountActions: Record<Schemas["AccountAction"], { title: string; note: string }> = {
  suspend: { title: "Suspend account", note: "End active sessions and hide the account’s published courses until restored." },
  ban: { title: "Ban account", note: "End active sessions and block sign-in until an administrator explicitly restores access." },
  restore: { title: "Restore account", note: "Reopen sign-in and restore previously published courses. The account will need to sign in again." },
  force_sign_out: { title: "Force sign-out", note: "End the account’s current sign-in and playback sessions." },
  resend_verification: { title: "Resend verification", note: "Queue a new verification email for this account." },
  open_view: { title: "Open read-only view", note: "Open a ten-minute account preview under your own staff session." },
};

export function AccountDirectory({ admin, confirm, opened, announce }: {
  admin: boolean; confirm: (options: Confirmation) => void;
  opened: (view: Schemas["AccountViewGrant"]) => void; announce: Announce;
}) {
  const [inputValue, setInputValue] = useState("");
  const [filter, setFilter] = useState<{ q: string; cursor?: string }>({ q: "" });
  const [directory, setDirectory] = useState<Result<Schemas["AdminDirectory"]>>();
  const [selected, setSelected] = useState<string>();
  const [account, setAccount] = useState<Result<Schemas["AdminAccount"]>>();
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    let current = true;
    void api.admin.directory({ q: filter.q || undefined, cursor: filter.cursor }).then((result) => {
      if (current) setDirectory(result);
    });
    return () => { current = false; };
  }, [filter, refresh]);

  useEffect(() => {
    if (!selected) return;
    let current = true;
    void api.admin.user(selected).then((result) => { if (current) setAccount(result); });
    return () => { current = false; };
  }, [selected, refresh]);

  function search(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setDirectory(undefined);
    setAccount(undefined);
    setSelected(undefined);
    setFilter({ q: inputValue.trim() });
  }

  function apply(user: Schemas["AdminUser"], action: Schemas["AccountAction"]) {
    const { title, note } = accountActions[action];
    confirm({
      title, description: `${user.name}. ${note}`,
      run: async (reason) => {
        const result = await api.admin.action(user.id, { action, reason });
        if (result.ok && result.data.view) opened(result.data.view);
        else if (result.ok) setRefresh((n) => n + 1);
        return announce(result, `${title} completed for ${user.name}.`);
      },
    });
  }

  return <section aria-labelledby="admin-accounts-title">
    <h2 id="admin-accounts-title" className="text-2xl font-medium">Accounts</h2>
    <form className="my-4 flex max-w-lg gap-2" role="search" aria-label="Account directory" onSubmit={search}>
      <input aria-label="Search accounts" className={input} type="search" placeholder="Name, email or account ID"
        maxLength={120} value={inputValue} onChange={(event) => setInputValue(event.target.value)} />
      <button type="submit" className={button}>Search</button>
    </form>
    <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)]">
      <div className="order-2 space-y-3 lg:order-1">
        {!directory && <p role="status" className="text-sm text-mute">Loading accounts…</p>}
        {directory?.ok === false && <ErrorNotice message={directory.error.message} retry={() => setRefresh((n) => n + 1)} />}
        {directory?.ok && (directory.data.users.length === 0 ? <Empty>No matching accounts.</Empty>
          : <ul className={`${surface} divide-y divide-line`} aria-label="Account results">
            {directory.data.users.map((user) => <li key={user.id}>
              <button type="button" aria-pressed={user.id === selected}
                className={`flex w-full items-start justify-between gap-3 rounded-md px-4 py-3 text-left hover:bg-raise ${user.id === selected ? "bg-raise" : ""}`}
                onClick={() => { if (selected !== user.id) { setAccount(undefined); setSelected(user.id); } }}>
                <span className="min-w-0">
                  <strong className="block break-words font-medium">{user.name}</strong>
                  <span className="block break-all text-xs text-mute">{user.masked_email ?? "No email address"}</span>
                </span>
                <span className="shrink-0 text-xs capitalize text-mute">{user.suspension ?? user.role}</span>
              </button>
            </li>)}
          </ul>)}
        {directory?.ok && (filter.cursor || directory.data.next_cursor) && <div className="flex flex-wrap justify-end gap-2">
          {filter.cursor && <button className={button} type="button" onClick={() => { setDirectory(undefined); setFilter({ q: filter.q }); }}>First page</button>}
          {directory.data.next_cursor && <button className={button} type="button" onClick={() => {
            setDirectory(undefined);
            setFilter({ ...filter, cursor: directory.data.next_cursor ?? undefined });
          }}>Next page</button>}
        </div>}
      </div>
      <div className="order-1 space-y-3 lg:order-2">
        {selected && !account && <p role="status" className="text-sm text-mute">Loading account details…</p>}
        {account?.ok === false && <ErrorNotice message={account.error.message} retry={() => setRefresh((n) => n + 1)} />}
        {account?.ok && <section className={`${surface} p-4 sm:p-5`} aria-label="Account details">
          <AccountDetails account={account.data} />
          {(account.data.user.role === "student" || account.data.user.role === "creator") && <div className="mt-5 flex flex-wrap gap-2 border-t border-line-hi pt-4">
            <button className={button} type="button" onClick={() => apply(account.data.user, "open_view")}>Open read-only view</button>
            {admin && <>
              {account.data.user.suspension ? <button className={button} type="button" onClick={() => apply(account.data.user, "restore")}>Restore account</button>
                : <button className={button} type="button" onClick={() => apply(account.data.user, "suspend")}>Suspend account</button>}
              {account.data.user.suspension !== "banned" && <button className={`${button} !text-fault`} type="button" onClick={() => apply(account.data.user, "ban")}>Ban account</button>}
              <button className={button} type="button" onClick={() => apply(account.data.user, "force_sign_out")}>Force sign-out</button>
              {!account.data.user.verified && !account.data.user.suspension && account.data.user.masked_email &&
                <button className={button} type="button" onClick={() => apply(account.data.user, "resend_verification")}>Resend verification</button>}
            </>}
          </div>}
        </section>}
      </div>
    </div>
  </section>;
}

function AccountDetails({ account }: { account: Schemas["AdminAccount"] }) {
  return <>
    <h2 className="break-words text-xl font-medium">{account.user.name}</h2>
    <p className="mt-1 break-all text-sm text-mute">{account.user.masked_email ?? "No email address"}</p>
    <dl className="mt-4 grid grid-cols-2 gap-3 text-sm sm:grid-cols-3">
      <div><dt className="text-mute">Role</dt><dd className="capitalize">{account.user.role}</dd></div>
      <div><dt className="text-mute">Account status</dt><dd className="capitalize">{account.user.suspension ?? "Active"}</dd></div>
      <div><dt className="text-mute">Email</dt><dd>{account.user.verified ? "Verified" : "Unverified"}</dd></div>
      <div><dt className="text-mute">Courses owned</dt><dd>{count(account.courses)}</dd></div>
      <div><dt className="text-mute">Active enrollments</dt><dd>{count(account.enrollments)}</dd></div>
      <div><dt className="text-mute">Signed-in devices</dt><dd>{count(account.signed_in_devices)}</dd></div>
      {account.risk_score != null && <div><dt className="text-mute">Playback review score</dt><dd>{count(account.risk_score)} / 100</dd></div>}
    </dl>
    <p className="mt-4 break-all text-xs text-mute">Account ID <span className="text-paper">{account.user.id}</span></p>
  </>;
}

export function AccountPreview({ grant, close }: { grant: Schemas["AccountViewGrant"]; close: () => void }) {
  const [result, setResult] = useState<Result<Schemas["AccountView"]>>();
  const [closing, setClosing] = useState(false);
  const [error, setError] = useState("");
  const [expired, setExpired] = useState(Date.parse(grant.expires_at) <= Date.now());

  useEffect(() => {
    let current = true;
    void api.admin.view(grant.id).then((value) => { if (current) setResult(value); });
    const timeout = window.setTimeout(() => setExpired(true), Math.max(0, Date.parse(grant.expires_at) - Date.now()));
    return () => { current = false; window.clearTimeout(timeout); };
  }, [grant]);

  async function exit() {
    setClosing(true);
    const response = await api.admin.closeView(grant.id);
    if (response.ok || expired) close();
    else { setError(response.error.message); setClosing(false); }
  }

  return <section aria-labelledby="preview-title" className="mt-5 space-y-4">
    <div className="flex flex-wrap items-start justify-between gap-4 rounded-xl border border-[#9cdcc9]/40 bg-[#9cdcc9]/10 p-4">
      <div>
        <h2 id="preview-title" className="font-medium text-[#9cdcc9]">Read-only account view</h2>
        <p className="mt-1 text-sm text-paper">{expired ? "This view has expired." : `You are signed in as staff. This view expires at ${istTime(grant.expires_at)} IST.`}</p>
      </div>
      <button className={button} type="button" disabled={closing} onClick={() => void exit()}>Exit account view</button>
    </div>
    {error && <ErrorNotice message={error} />}
    {!expired && !result && <p role="status" className="text-sm text-mute">Loading read-only details…</p>}
    {!expired && result?.ok === false && <ErrorNotice message={result.error.message} />}
    {!expired && result?.ok && <>
      <div className={`${surface} p-5`}><AccountDetails account={result.data.account} /></div>
      <section className={`${surface} p-5`} aria-label="Account courses">
        <h3 className="text-lg font-medium">Courses and enrollments</h3>
        {result.data.courses.length === 0 ? <p className="mt-2 text-sm text-mute">No courses to show.</p> :
          <ul className="mt-2 divide-y divide-line-hi">
            {result.data.courses.map((course) => <li key={`${course.id}:${course.relationship}`} className="flex flex-wrap justify-between gap-2 py-2">
              <span className="break-words">{course.title}</span><span className="text-sm capitalize text-mute">{course.relationship} · {course.status}</span>
            </li>)}
          </ul>}
      </section>
    </>}
  </section>;
}

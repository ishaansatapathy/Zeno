"use client";

import { useCallback, useEffect, useState } from "react";

import { Notice, PasswordField } from "@/components/auth/controls";
import { describeFailure } from "@/components/auth/messages";
import { api, type Schemas } from "@/lib/api/client";

const button = "caps min-h-11 border border-line-hi px-5 py-2 text-paper hover:bg-raise disabled:opacity-60";
const blockers: Record<string, string> = {
  workspace_ownership: "Transfer workspace ownership or close the workspace.",
  active_students: "Resolve active course enrollments.",
  scheduled_classes: "End or cancel scheduled live classes.",
  shared_course_media: "Remove your videos from other active courses.",
  open_orders: "Wait for open orders to settle.",
  open_refunds: "Resolve pending refunds.",
  unsettled_balance: "Settle the creator balance and pending payouts.",
  media_processing: "Finish or cancel uploads and wait for media processing.",
  erasure_on_hold: "Account deletion requires a privacy review.",
  staff_account: "Staff accounts require an operator review.",
};

export function AccountDeletion() {
  const [status, setStatus] = useState<Schemas["DeletionStatus"]>();
  const [password, setPassword] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [notice, setNotice] = useState("");
  const load = useCallback(async () => {
    const result = await api.privacy.deletionStatus();
    if (result.ok) setStatus(result.data);
    else setProblem(describeFailure(result.error));
  }, []);

  useEffect(() => {
    function readConfirmation() {
      const hash = new URLSearchParams(window.location.hash.slice(1));
      const code = hash.get("confirm-deletion");
      if (code === null) return;
      setToken(/^[A-Za-z0-9_-]{43}$/.test(code) ? code : "");
      window.history.replaceState(window.history.state, "", "#privacy");
      requestAnimationFrame(() => document.getElementById("delete-account")?.scrollIntoView({ block: "center" }));
    }
    readConfirmation();
    window.addEventListener("hashchange", readConfirmation);
    void load();
    return () => window.removeEventListener("hashchange", readConfirmation);
  }, [load]);

  async function act(action: "request" | "confirm" | "cancel") {
    if (busy) return;
    setBusy(true);
    setProblem("");
    setNotice("");
    if (action === "request") {
      const result = await api.privacy.requestDeletion(password);
      setPassword("");
      if (result.ok) {
        setNotice("Confirmation email requested.");
        await load();
      } else setProblem(describeFailure(result.error));
    } else if (action === "confirm") {
      const result = await api.privacy.confirmDeletion(token);
      if (result.ok) {
        setToken("");
        setStatus(result.data);
      } else setProblem(describeFailure(result.error));
    } else {
      const result = await api.privacy.cancelDeletion();
      if (result.ok) {
        setToken("");
        setNotice("Account deletion cancelled.");
        await load();
      } else setProblem(describeFailure(result.error));
    }
    setBusy(false);
  }

  return (
    <section aria-labelledby="delete-account" className="space-y-3 border-t border-line pt-5">
      <h3 id="delete-account" className="font-semibold">Delete account</h3>
      <p className="text-mute">Deletion requires your password and email confirmation. After confirmation, you have 14 days to cancel. Required financial records are retained.</p>
      {problem && <Notice tone="error">{problem}</Notice>}
      {notice && <p role="status">{notice}</p>}
      {status?.blocker && <Notice tone="error">{blockers[status.blocker] ?? "An outstanding obligation is delaying deletion."}</Notice>}
      {status?.due_at ? (
        <div className="space-y-3">
          <p role="status">Deletion scheduled for {new Date(status.due_at).toLocaleString()}.</p>
          <button type="button" className={button} disabled={busy} onClick={() => void act("cancel")}>Cancel deletion</button>
        </div>
      ) : token ? (
        <button type="button" className={button} disabled={busy} onClick={() => void act("confirm")}>Confirm account deletion</button>
      ) : status ? (
        <form className="max-w-sm space-y-3" onSubmit={(event) => { event.preventDefault(); void act("request"); }}>
          {status.pending_confirmation && <p role="status">Check your email for the confirmation link.</p>}
          <PasswordField id="deletion-password" label="Password to confirm deletion" value={password} onChange={setPassword} autoComplete="current-password" />
          <div className="flex flex-wrap gap-2">
            <button type="submit" className={button} disabled={busy || !password}>{status.pending_confirmation ? "Resend confirmation" : "Request account deletion"}</button>
            {status.pending_confirmation && <button type="button" className={button} disabled={busy} onClick={() => void act("cancel")}>Cancel request</button>}
          </div>
        </form>
      ) : <button type="button" className={button} onClick={() => void load()}>Check deletion status</button>}
    </section>
  );
}

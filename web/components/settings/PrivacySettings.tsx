"use client";

import { useCallback, useEffect, useState } from "react";

import { Notice } from "@/components/auth/controls";
import { describeFailure } from "@/components/auth/messages";
import { api, type Schemas } from "@/lib/api/client";
import { AccountDeletion } from "./AccountDeletion";

const action = "caps fillup fillup-ink min-h-11 bg-silver px-5 py-2 text-ink disabled:opacity-60";

export function PrivacySettings() {
  const [consent, setConsent] = useState<Schemas["ConsentStatus"]>();
  const [analytics, setAnalytics] = useState(false);
  const [marketing, setMarketing] = useState(false);
  const [reviewed, setReviewed] = useState(false);
  const [exportState, setExportState] = useState<Schemas["ExportStatus"] | null>();
  const [consentBusy, setConsentBusy] = useState(false);
  const [exportBusy, setExportBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [status, setStatus] = useState("");

  const loadConsent = useCallback(async () => {
    const result = await api.privacy.consents();
    if (result.ok) {
      setConsent(result.data);
      setAnalytics(result.data.current?.analytics ?? false);
      setMarketing(result.data.current?.marketing_email ?? false);
      setReviewed(false);
    } else setProblem(describeFailure(result.error));
  }, []);

  const loadExport = useCallback(async () => {
    const result = await api.privacy.exportStatus();
    if (result.ok) setExportState(result.data.export ?? null);
    else setProblem(describeFailure(result.error));
  }, []);

  useEffect(() => { void loadConsent(); void loadExport(); }, [loadConsent, loadExport]);
  useEffect(() => {
    if (exportState?.status !== "pending") return;
    const timer = setInterval(() => void loadExport(), 10_000);
    return () => clearInterval(timer);
  }, [exportState?.status, loadExport]);

  async function save() {
    if (!consent || consentBusy) return;
    setConsentBusy(true);
    setProblem("");
    setStatus("");
    const result = await api.privacy.saveConsents({
      privacy_version: consent.privacy_version, terms_version: consent.terms_version,
      analytics, marketing_email: marketing,
    });
    setConsentBusy(false);
    if (result.ok) {
      setConsent(result.data);
      setReviewed(false);
      setStatus("Privacy choices saved.");
    } else {
      setProblem(describeFailure(result.error));
      if (result.error.code === "notice_changed") await loadConsent();
    }
  }

  async function request() {
    setExportBusy(true);
    setProblem("");
    setStatus("");
    const result = await api.privacy.requestExport();
    setExportBusy(false);
    if (result.ok) setExportState(result.data);
    else setProblem(describeFailure(result.error));
  }

  async function download() {
    setExportBusy(true);
    setProblem("");
    const result = await api.privacy.downloadExport();
    setExportBusy(false);
    if (!result.ok) {
      setProblem(describeFailure(result.error));
      await loadExport();
      return;
    }
    const link = document.createElement("a");
    link.href = result.data.download_url;
    link.referrerPolicy = "no-referrer";
    link.click();
  }

  const current = consent?.current;
  const needsReview = consent && (current?.privacy_version !== consent.privacy_version || current?.terms_version !== consent.terms_version);

  return (
    <div className="space-y-6 text-sm">
      {problem && <Notice tone="error">{problem}</Notice>}
      {status && <p role="status">{status}</p>}
      {consent ? (
        <form className="space-y-4" onSubmit={(event) => { event.preventDefault(); void save(); }}>
          <details className="border border-line p-3">
            <summary className="cursor-pointer">Privacy notice · version {consent.privacy_version}</summary>
            <p className="mt-3 leading-relaxed text-mute">{consent.privacy_notice}</p>
          </details>
          <details className="border border-line p-3">
            <summary className="cursor-pointer">Terms · version {consent.terms_version}</summary>
            <p className="mt-3 leading-relaxed text-mute">{consent.terms_notice}</p>
          </details>
          {needsReview && <label className="flex gap-2">
            <input type="checkbox" required checked={reviewed} disabled={consentBusy} onChange={(event) => setReviewed(event.target.checked)} />
            <span>I reviewed the privacy notice and accept the terms.</span>
          </label>}
          <fieldset className="space-y-3" disabled={consentBusy}>
            <legend className="mb-2 text-mute">Optional choices</legend>
            <label className="flex gap-2"><input type="checkbox" checked={analytics} onChange={(event) => setAnalytics(event.target.checked)} />
              <span>Allow signed-in playback quality analytics</span></label>
            <label className="flex gap-2"><input type="checkbox" checked={marketing} onChange={(event) => setMarketing(event.target.checked)} />
              <span>Send me marketing email</span></label>
          </fieldset>
          <button type="submit" className={action} disabled={consentBusy || Boolean(needsReview && !reviewed)}>Save privacy choices</button>
        </form>
      ) : problem ? <button type="button" className={action} onClick={() => void loadConsent()}>Reload choices</button>
        : <p role="status" className="text-mute">Loading privacy choices…</p>}
      <div className="space-y-3 border-t border-line pt-5">
        <h3 className="font-semibold">Personal data export</h3>
        <p className="text-mute">Request a JSON copy of your account data. We’ll email you when it’s ready. Exports expire after seven days.</p>
        {exportState === undefined ? <button type="button" className={action} onClick={() => void loadExport()}>Check export status</button>
          : exportState?.status === "pending" ? <p role="status">Preparing your export…</p>
          : exportState?.status === "ready" ? <button type="button" disabled={exportBusy} className={action} onClick={() => void download()}>Download data export</button>
          : <button type="button" disabled={exportBusy} className={action} onClick={() => void request()}>{exportState?.status === "failed" ? "Retry data export" : "Request data export"}</button>}
      </div>
      <AccountDeletion />
    </div>
  );
}

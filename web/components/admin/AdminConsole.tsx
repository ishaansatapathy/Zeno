"use client";

import { useState } from "react";

import type { Result, Schemas } from "@/lib/api/client";
import { useSession } from "@/lib/session";
import { button, main } from "@/components/courses/controls";

import { AccountDirectory, AccountPreview } from "./AccountDirectory";
import { Operations } from "./Operations";
import { ReasonDialog, type Confirmation } from "./ReasonDialog";

type Section = "users" | Schemas["ConsoleSection"];
const sections: { id: Section; name: string }[] = [
  { id: "users", name: "Accounts" },
  { id: "orders", name: "Orders" },
  { id: "webhooks", name: "Webhook review" },
  { id: "jobs", name: "Jobs" },
  { id: "live", name: "Live sessions" },
  { id: "videos", name: "Videos" },
  { id: "flags", name: "Feature flags" },
  { id: "audit", name: "Audit log" },
];

export function AdminConsole() {
  const { session } = useSession();
  const role = session.status === "signed-in" ? session.user.role : undefined;
  const admin = role === "admin";
  const [section, setSection] = useState<Section>("users");
  const [confirmation, setConfirmation] = useState<Confirmation>();
  const [view, setView] = useState<Schemas["AccountViewGrant"]>();
  const [notice, setNotice] = useState("");

  function openConfirmation(options: Confirmation) {
    setNotice("");
    setConfirmation(options);
  }

  function setResult(result: Result<unknown>, message: string) {
    if (result.ok) setNotice(message);
    return result;
  }

  return <main id="main" className={main}>
    {role !== "admin" && role !== "support" ? <>
      <h1 className="text-4xl font-medium tracking-tight">Admin console</h1>
      <p className="mt-4 text-mute">This console is available to authorized staff.</p>
    </> : <>
      <div className="flex flex-wrap items-center justify-between gap-4 border-b border-line-hi pb-5">
        <h1 className="text-4xl font-medium tracking-tight">Admin console</h1>
        <span className="rounded-full border border-line-hi px-3 py-1 text-xs font-medium text-mute">
          {admin ? "Administrator" : "Support · read only"}
        </span>
      </div>
      {view ? <AccountPreview grant={view} close={() => setView(undefined)} /> : <>
        <nav aria-label="Admin sections" className="my-5 flex flex-wrap gap-2">
          {sections.filter(({ id }) => id !== "audit" || admin).map(({ id, name }) =>
            <button key={id} type="button" aria-pressed={id === section}
              className={`${button} ${id === section ? "!border-silver-lo !bg-paper/10" : ""}`}
              onClick={() => { setNotice(""); setSection(id); }}>{name}</button>,
          )}
        </nav>
        <p role="status" className={notice ? "mb-4 text-sm text-[#9cdcc9]" : "sr-only"}>{notice}</p>
        {section === "users"
          ? <AccountDirectory admin={admin} confirm={openConfirmation} opened={setView} announce={setResult} />
          : <Operations key={section} section={section} admin={admin} confirm={openConfirmation} announce={setResult} />}
      </>}
      {confirmation && <ReasonDialog action={confirmation} close={() => setConfirmation(undefined)} />}
    </>}
  </main>;
}

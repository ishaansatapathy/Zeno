"use client";

import { useState, type FormEvent } from "react";

import { Notice, Submit, TextField, focusField } from "@/components/forms/controls";
import { api } from "@/lib/api/client";

import s from "./forms.module.css";
import { describeFailure } from "./messages";
import { checkEmail } from "./validate";

/**
 * One email box that asks for a link: to reset a password, or to confirm an address again. The
 * answer is the same whether or not an account exists, and the screen says only that.
 */
export function EmailForm({ kind, cta }: { kind: "reset" | "verify"; cta: string }) {
  const [email, setEmail] = useState("");
  const [problem, setProblem] = useState<string>();
  const [alert, setAlert] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [sentTo, setSentTo] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending) return;
    const found = checkEmail(email) ?? undefined;
    setProblem(found);
    setAlert(null);
    if (found) return focusField("email");

    setPending(true);
    const address = email.trim();
    const result = kind === "reset" ? await api.auth.forgotPassword(address) : await api.auth.resendVerification(address);
    setPending(false);
    if (result.ok) return setSentTo(address);
    if (result.error.fields.email) {
      setProblem(result.error.fields.email);
      return focusField("email");
    }
    setAlert(describeFailure(result.error));
  }

  if (sentTo) {
    return (
      <Notice tone="ok">
        {kind === "reset" ? "If an account uses " : "If "}
        <span className={s.address}>{sentTo}</span>
        {kind === "reset"
          ? ", a link to choose a new password is on its way. It works once, for an hour."
          : " still needs confirming, a new link is on its way."}
      </Notice>
    );
  }

  return (
    <form onSubmit={submit} noValidate className={s.form}>
      {alert ? <Notice tone="error">{alert}</Notice> : null}
      <TextField id="email" label="Email" type="email" inputMode="email" value={email} onChange={setEmail} error={problem} autoComplete="email" autoFocus />
      <Submit pending={pending} pendingText="Sending…">
        {cta}
      </Submit>
    </form>
  );
}

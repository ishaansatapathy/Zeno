"use client";

import { useRouter } from "next/navigation";
import { useState, type FormEvent } from "react";

import { Notice, PasswordField, Submit, TextField, focusField } from "@/components/forms/controls";
import { api } from "@/lib/api/client";

import { ARRIVALS, type Arrival } from "./arrivals";
import s from "./forms.module.css";
import { describeFailure } from "./messages";
import { ResendLink } from "./ResendLink";
import { checkLogin, firstProblem, type Problems } from "./validate";

const ORDER = ["email", "password"];

export function LoginForm({ next, arrival, refusal }: { next: string; arrival: Arrival | null; refusal: string | null }) {
  const router = useRouter();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [problems, setProblems] = useState<Problems>({});
  const [alert, setAlert] = useState<string | null>(refusal);
  const [unverified, setUnverified] = useState(false);
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending) return;
    const found = checkLogin({ email, password });
    setProblems(found);
    setAlert(null);
    setUnverified(false);
    if (Object.keys(found).length > 0) return focusField(firstProblem(found, ORDER));

    setPending(true);
    const result = await api.auth.login({ email: email.trim(), password });
    if (result.ok) {
      // Keep the button busy through the navigation, so a second click cannot start a second sign-in.
      router.replace(next);
      router.refresh();
      return;
    }
    setPending(false);
    if (result.error.code === "email_not_verified") {
      setUnverified(true);
      setAlert("Confirm your email address first. A link was sent when you signed up.");
    } else {
      setAlert(describeFailure(result.error));
    }
  }

  return (
    <form onSubmit={submit} noValidate className={s.form} aria-label="Sign in with email">
      {arrival && !alert ? <Notice>{ARRIVALS[arrival]}</Notice> : null}
      {alert ? <Notice tone="error">{alert}</Notice> : null}
      <TextField id="email" label="Email" type="email" inputMode="email" value={email} onChange={setEmail} error={problems.email} autoComplete="email" />
      <PasswordField id="password" label="Password" value={password} onChange={setPassword} error={problems.password} current />
      <Submit pending={pending} pendingText="Signing in…">
        Sign in
      </Submit>
      {unverified ? <ResendLink email={email.trim()} intro="Lost the link?" /> : null}
    </form>
  );
}

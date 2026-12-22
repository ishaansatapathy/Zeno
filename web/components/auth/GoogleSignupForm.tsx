"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useState, type FormEvent } from "react";

import { Checkbox, Choice, Notice, Submit, TextField, focusField } from "@/components/forms/controls";
import { api, type ApiFailure } from "@/lib/api/client";
import { limits } from "@/lib/api/limits";
import { AFTER_SIGN_IN, safeNext } from "@/lib/next-path";

import s from "./forms.module.css";
import { GoogleButton } from "./GoogleButton";
import { describeFailure } from "./messages";
import { AGE_PROBLEM, MINIMUM_AGE, ROLES, type SignupRole } from "./roles";
import { checkName, firstProblem, type Problems } from "./validate";

const ORDER = ["name", "role", "age_confirmed"];

type Waiting =
  | { kind: "loading" }
  | { kind: "ready"; email: string }
  /** Nothing is waiting: it took longer than fifteen minutes, was finished, or never started here. */
  | { kind: "missing" }
  | { kind: "failed"; failure: ApiFailure };

/**
 * The last step of a sign-up that started with Google. Google said who the person is (an address
 * it vouches for, and perhaps a name); what it cannot say is asked here: the name to show, what the
 * account is for, and that they are old enough. The sign-up waits in this browser for fifteen
 * minutes (an HttpOnly cookie the page cannot read), so the page asks the API what is waiting.
 */
export function GoogleSignupForm() {
  const router = useRouter();
  const [waiting, setWaiting] = useState<Waiting>({ kind: "loading" });
  const [name, setName] = useState("");
  const [role, setRole] = useState<SignupRole>("creator");
  const [ageConfirmed, setAgeConfirmed] = useState(false);
  const [problems, setProblems] = useState<Problems>({});
  const [alert, setAlert] = useState<{ text: string; signIn?: boolean } | null>(null);
  const [pending, setPending] = useState(false);

  async function load() {
    setWaiting({ kind: "loading" });
    const result = await api.google.pending();
    if (result.ok) {
      setName(result.data.name ?? "");
      setWaiting({ kind: "ready", email: result.data.email });
    } else if (result.error.status === 404) {
      setWaiting({ kind: "missing" });
    } else {
      setWaiting({ kind: "failed", failure: result.error });
    }
  }

  useEffect(() => {
    void load();
  }, []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending) return;
    const found: Problems = {};
    const nameProblem = checkName(name);
    if (nameProblem) found.name = nameProblem;
    if (!ageConfirmed) found.age_confirmed = AGE_PROBLEM;
    setProblems(found);
    setAlert(null);
    if (Object.keys(found).length > 0) return focusField(firstProblem(found, ORDER));

    setPending(true);
    const result = await api.google.complete({ name: name.trim(), role, age_confirmed: true });
    if (result.ok) {
      // The API chose where to go; it is checked again here all the same.
      router.replace(safeNext(result.data.next));
      router.refresh();
      return;
    }
    setPending(false);
    const { error } = result;
    if (error.code === "no_pending_signup") return setWaiting({ kind: "missing" });
    if (error.code === "email_taken") {
      return setAlert({ text: "An account with this address was made in the meantime. Sign in to it instead.", signIn: true });
    }
    if (Object.keys(error.fields).length > 0) {
      setProblems(error.fields);
      return focusField(firstProblem(error.fields, ORDER));
    }
    setAlert({ text: describeFailure(error) });
  }

  if (waiting.kind === "loading") {
    return (
      <p className={s.aside} role="status">
        Checking what Google sent…
      </p>
    );
  }

  if (waiting.kind === "failed") {
    return (
      <div className={s.form}>
        <Notice tone="error">{describeFailure(waiting.failure)}</Notice>
        <button type="button" className="button" onClick={() => void load()}>
          Try again
        </button>
      </div>
    );
  }

  if (waiting.kind === "missing") {
    return (
      <div className={s.form}>
        <Notice tone="error">This sign-up isn't waiting any more. It lasts fifteen minutes, and only in the browser that started it. Start it again.</Notice>
        <GoogleButton next={AFTER_SIGN_IN} label="Start again with Google" />
        <p className={s.aside}>
          <span>
            Or{" "}
            <Link href="/register" className={s.address}>
              create an account with an email and a password
            </Link>
            .
          </span>
        </p>
      </div>
    );
  }

  return (
    <form onSubmit={submit} noValidate className={s.form} aria-label="Finish creating your account">
      {alert ? (
        <Notice tone="error">
          {alert.text}{" "}
          {alert.signIn ? (
            <Link href="/login" className={s.address}>
              Sign in
            </Link>
          ) : null}
        </Notice>
      ) : null}
      <div className={s.given}>
        <span className={s.givenLabel}>Email, from Google</span>
        <span className={s.givenValue}>{waiting.email}</span>
      </div>
      <TextField
        id="name"
        label="Your name"
        value={name}
        onChange={setName}
        error={problems.name}
        autoComplete="name"
        maxLength={limits.nameMax}
        spellCheck
        hint="Shown to people you share with. Change it here if Google's isn't the one you use."
      />
      <Choice name="role" legend="I'll mostly" options={ROLES} value={role} onChange={setRole} error={problems.role} />
      <Checkbox id="age_confirmed" checked={ageConfirmed} onChange={setAgeConfirmed} error={problems.age_confirmed}>
        I am at least {MINIMUM_AGE} years old.
      </Checkbox>
      <Submit pending={pending} pendingText="Creating your account…">
        Create account
      </Submit>
    </form>
  );
}

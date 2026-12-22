"use client";

import { useState, type FormEvent } from "react";

import { Checkbox, Choice, Notice, PasswordField, Submit, TextButton, TextField, focusField } from "@/components/forms/controls";
import { api } from "@/lib/api/client";
import { limits } from "@/lib/api/limits";

import s from "./forms.module.css";
import { describeFailure } from "./messages";
import { ResendLink } from "./ResendLink";
import { AGE_PROBLEM, MINIMUM_AGE, ROLES, type SignupRole } from "./roles";
import { checkRegister, firstProblem, type Problems } from "./validate";

const ORDER = ["name", "email", "password", "role", "age_confirmed"];

export function RegisterForm() {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState<SignupRole>("creator");
  const [ageConfirmed, setAgeConfirmed] = useState(false);
  const [problems, setProblems] = useState<Problems>({});
  const [alert, setAlert] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [sentTo, setSentTo] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending) return;
    const found: Problems = { ...checkRegister({ name, email, password }) };
    if (!ageConfirmed) found.age_confirmed = AGE_PROBLEM;
    setProblems(found);
    setAlert(null);
    if (Object.keys(found).length > 0) return focusField(firstProblem(found, ORDER));

    setPending(true);
    const result = await api.auth.register({ name: name.trim(), email: email.trim(), password, role, age_confirmed: true });
    setPending(false);
    if (result.ok) return setSentTo(email.trim());

    const fields = result.error.fields;
    if (Object.keys(fields).length > 0) {
      setProblems(fields);
      focusField(firstProblem(fields, ORDER));
    } else {
      setAlert(describeFailure(result.error));
    }
  }

  // The same answer comes back whether or not the address already has an account, so this screen
  // cannot say which. It says what to do.
  if (sentTo) {
    return (
      <div className={s.form}>
        <Notice tone="ok">
          If <span className={s.address}>{sentTo}</span> can be used, a link is on its way. Open it to confirm the address, and you're in.
        </Notice>
        <ResendLink email={sentTo} />
        <p className={s.aside}>
          <span>
            Wrong address? <TextButton onClick={() => setSentTo(null)}>Go back</TextButton>
          </span>
        </p>
      </div>
    );
  }

  return (
    <form onSubmit={submit} noValidate className={s.form} aria-label="Create an account with email">
      {alert ? <Notice tone="error">{alert}</Notice> : null}
      <TextField id="name" label="Your name" value={name} onChange={setName} error={problems.name} autoComplete="name" maxLength={limits.nameMax} spellCheck />
      <TextField id="email" label="Email" type="email" inputMode="email" value={email} onChange={setEmail} error={problems.email} autoComplete="email" />
      <PasswordField
        id="password"
        label="Password"
        value={password}
        onChange={setPassword}
        error={problems.password}
        maxLength={limits.passwordMax}
        hint={`At least ${limits.passwordMin} characters. A phrase is easier to remember than a word.`}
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

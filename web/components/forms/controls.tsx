"use client";

import { useId, useState, type CSSProperties, type ReactNode } from "react";

import s from "./forms.module.css";

/** Puts the cursor in a field by id, once the page has had a chance to show its error. */
export function focusField(id: string | undefined) {
  if (id) requestAnimationFrame(() => document.getElementById(id)?.focus());
}

interface FieldProps {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  error?: string;
  hint?: ReactNode;
  type?: "text" | "email" | "password" | "url" | "search" | "datetime-local" | "number";
  autoComplete?: string;
  autoFocus?: boolean;
  maxLength?: number;
  minLength?: number;
  disabled?: boolean;
  readOnly?: boolean;
  placeholder?: string;
  inputMode?: "text" | "email" | "numeric" | "url" | "search";
  /** Something set inside the field's right edge (the show/hide switch). */
  adornment?: ReactNode;
  /** Check spelling (names, titles); off for addresses and passwords. */
  spellCheck?: boolean;
}

/**
 * A labelled input with its error and hint tied to it, so a screen reader reads them with the
 * field. The error is in the page only when there is one.
 */
export function TextField({
  id,
  label,
  value,
  onChange,
  error,
  hint,
  type = "text",
  autoComplete,
  autoFocus,
  maxLength,
  minLength,
  disabled,
  readOnly,
  placeholder,
  inputMode,
  adornment,
  spellCheck = false,
}: FieldProps) {
  const describedBy = [error ? `${id}-error` : null, hint ? `${id}-hint` : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className={s.field}>
      <label htmlFor={id} className={s.label}>
        {label}
      </label>
      <div className={s.control}>
        <input
          id={id}
          name={id}
          type={type}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          autoComplete={autoComplete}
          autoFocus={autoFocus}
          maxLength={maxLength}
          minLength={minLength}
          disabled={disabled}
          readOnly={readOnly}
          placeholder={placeholder}
          inputMode={inputMode}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy}
          spellCheck={spellCheck}
          autoCapitalize={spellCheck ? undefined : "off"}
          className={s.input}
          data-adorned={adornment ? "" : undefined}
        />
        {adornment ? <div className={s.adornment}>{adornment}</div> : null}
      </div>
      {error ? (
        <p id={`${id}-error`} className={s.error}>
          {error}
        </p>
      ) : null}
      {hint ? (
        <p id={`${id}-hint`} className={s.hint}>
          {hint}
        </p>
      ) : null}
    </div>
  );
}

/** A password field with a switch to see what was typed. */
export function PasswordField(props: Omit<FieldProps, "type" | "adornment" | "spellCheck"> & { current?: boolean }) {
  const [shown, setShown] = useState(false);
  const { current, autoComplete, ...rest } = props;
  return (
    <TextField
      {...rest}
      type={shown ? "text" : "password"}
      autoComplete={autoComplete ?? (current ? "current-password" : "new-password")}
      adornment={
        <button type="button" onClick={() => setShown((value) => !value)} aria-pressed={shown} aria-controls={props.id} className={s.reveal}>
          {shown ? "Hide" : "Show"}
          <span className="visually-hidden"> password</span>
        </button>
      }
    />
  );
}

/** A box to tick, with its error tied to it. */
export function Checkbox({
  id,
  checked,
  onChange,
  children,
  error,
}: {
  id: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  children: ReactNode;
  error?: string;
}) {
  return (
    <div className={s.field}>
      <label className={s.check}>
        <input
          id={id}
          name={id}
          type="checkbox"
          checked={checked}
          onChange={(event) => onChange(event.target.checked)}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-error` : undefined}
        />
        <span>{children}</span>
      </label>
      {error ? (
        <p id={`${id}-error`} className={s.error}>
          {error}
        </p>
      ) : null}
    </div>
  );
}

export interface ChoiceOption<T extends string> {
  value: T;
  title: string;
  line?: string;
}

/** A small set of radio buttons drawn as cards side by side. */
export function Choice<T extends string>({
  name,
  legend,
  options,
  value,
  onChange,
  error,
  hideLegend = false,
}: {
  name: string;
  legend: string;
  options: readonly ChoiceOption<T>[];
  value: T;
  onChange: (value: T) => void;
  error?: string;
  /** For a group under a heading that already says what it is: the legend is still read out. */
  hideLegend?: boolean;
}) {
  const errorId = useId();
  return (
    <fieldset className={s.choice} aria-describedby={error ? errorId : undefined}>
      <legend className={hideLegend ? "visually-hidden" : s.label}>{legend}</legend>
      <div className={s.cards} style={{ "--count": options.length } as CSSProperties}>
        {options.map((option) => (
          <label key={option.value} className={s.card} data-checked={value === option.value ? "" : undefined}>
            <input type="radio" name={name} value={option.value} checked={value === option.value} onChange={() => onChange(option.value)} />
            <span className={s.cardTitle}>{option.title}</span>
            {option.line ? <span className={s.cardLine}>{option.line}</span> : null}
          </label>
        ))}
      </div>
      {error ? (
        <p id={errorId} className={s.error}>
          {error}
        </p>
      ) : null}
    </fieldset>
  );
}

/** The one button that sends a form: ink, full width, honest while it waits. */
export function Submit({ pending, children, pendingText = "One moment…" }: { pending: boolean; children: ReactNode; pendingText?: string }) {
  return (
    <button type="submit" disabled={pending} aria-busy={pending} className={`button ${s.submit}`}>
      {pending ? pendingText : children}
    </button>
  );
}

/**
 * A message above a form. An error is an alert, announced at once; anything else is a status,
 * announced politely.
 */
export function Notice({ tone = "info", children }: { tone?: "info" | "error" | "ok"; children: ReactNode }) {
  return (
    <div role={tone === "error" ? "alert" : "status"} className={s.notice} data-tone={tone}>
      {children}
    </div>
  );
}

/** A quiet button that reads as a link. */
export function TextButton({ onClick, disabled, children }: { onClick: () => void; disabled?: boolean; children: ReactNode }) {
  return (
    <button type="button" onClick={onClick} disabled={disabled} className={s.textButton}>
      {children}
    </button>
  );
}

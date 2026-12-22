"use client";

import type { StaticImageData } from "next/image";
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";

import { Drawing } from "@/components/art/Peep";

import s from "./ui.module.css";

/** A page's heading, the line under it, and what can be done from it. */
export function PageHead({ title, intro, actions }: { title: ReactNode; intro?: ReactNode; actions?: ReactNode }) {
  return (
    <div className={s.head}>
      <div className={s.headText}>
        <h1>{title}</h1>
        {intro ? <p>{intro}</p> : null}
      </div>
      {actions ? <div className={s.actions}>{actions}</div> : null}
    </div>
  );
}

/** The main column of an app page. */
export function Page({ children, narrow = false }: { children: ReactNode; narrow?: boolean }) {
  return (
    <main id="main" className={`wrap ${s.page}`} data-narrow={narrow ? "" : undefined}>
      {children}
    </main>
  );
}

/**
 * What a page shows when there is nothing in it yet: a drawing, what would be here, and the one
 * thing to do about it.
 */
export function Empty({ art, title, children, action }: { art: StaticImageData; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className={s.empty}>
      <Drawing art={art} className={s.emptyArt} />
      <div className={s.emptyText}>
        <h2>{title}</h2>
        {children ? <div className={s.emptyBody}>{children}</div> : null}
        {action ? <div className={s.emptyAction}>{action}</div> : null}
      </div>
    </div>
  );
}

/** A section of a page with its own heading, on a card. */
export function Card({ title, intro, children, actions, id, tone }: { title?: string; intro?: ReactNode; children: ReactNode; actions?: ReactNode; id?: string; tone?: "sheet" | "butter" | "sky" | "lilac" | "sage" | "blush" }) {
  const headingId = id ? `${id}-title` : undefined;
  return (
    <section className={s.card} id={id} aria-labelledby={title ? headingId : undefined} data-tone={tone ?? "sheet"}>
      {title || actions ? (
        <div className={s.cardHead}>
          <div>
            {title ? <h2 id={headingId}>{title}</h2> : null}
            {intro ? <p className={s.cardIntro}>{intro}</p> : null}
          </div>
          {actions ? <div className={s.actions}>{actions}</div> : null}
        </div>
      ) : null}
      {children}
    </section>
  );
}

/**
 * A modal dialog on the browser's own <dialog>: it traps focus, closes on Escape, and gives focus
 * back to whatever opened it.
 */
export function Dialog({ open, onClose, title, children, wide = false }: { open: boolean; onClose: () => void; title: string; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      className={s.dialog}
      data-wide={wide ? "" : undefined}
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(event) => {
        // A click on the backdrop (the dialog element itself, outside its content) closes it.
        if (event.target === ref.current) onClose();
      }}
    >
      <div className={s.dialogBody}>
        <div className={s.dialogHead}>
          <h2 id={titleId}>{title}</h2>
          <button type="button" className={s.close} onClick={onClose} aria-label="Close">
            <svg viewBox="0 0 20 20" aria-hidden="true" focusable="false">
              <path d="M4 4l12 12M16 4L4 16" />
            </svg>
          </button>
        </div>
        {open ? children : null}
      </div>
    </dialog>
  );
}

/** A small label for a state: ready, processing, failed. */
export function Tag({ tone = "sheet", children }: { tone?: "sheet" | "butter" | "sky" | "lilac" | "sage" | "blush"; children: ReactNode }) {
  return (
    <span className={s.tag} data-tone={tone}>
      {children}
    </span>
  );
}

/** "Loading…" in the voice of the page, announced politely. */
export function Loading({ children = "Loading…" }: { children?: ReactNode }) {
  return (
    <p className={s.loading} role="status">
      <span className={s.light} aria-hidden="true" />
      {children}
    </p>
  );
}

/** A failure that stops a part of a page, with a way to try again. */
export function Failed({ message, retry }: { message: string; retry?: () => void }) {
  return (
    <div className={s.failed} role="alert">
      <p>{message}</p>
      {retry ? (
        <button type="button" className={s.quiet} onClick={retry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

/**
 * A one-line message after an action ("Link copied"), shown for a few seconds and announced
 * politely. Returns the element to put on the page and the function that says something.
 */
export function useAnnounce(): [ReactNode, (text: string) => void] {
  const [text, setText] = useState<{ value: string; key: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const say = useCallback((value: string) => {
    if (timer.current) clearTimeout(timer.current);
    setText({ value, key: Date.now() });
    timer.current = setTimeout(() => setText(null), 4000);
  }, []);
  const element = (
    <div role="status" aria-live="polite">
      {text ? (
        <p key={text.key} className={s.toast}>
          {text.value}
        </p>
      ) : null}
    </div>
  );
  return [element, say];
}

export { s as ui };

"use client";

import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { signInFor } from "@/lib/next-path";
import { useSession, type User } from "@/lib/session";

import s from "./AppFrame.module.css";
import { initials, isCurrent, navFor } from "./nav";

/**
 * The bar and the gate for the signed-in app. Nobody sees a screen before the API has said who
 * they are; someone who is not signed in is sent to sign in and brought back here afterwards.
 * `rule` is the pencil line under the bar, drawn on the server.
 */
export function AppFrame({ rule, children }: { rule: string; children: ReactNode }) {
  const { session, reload } = useSession();
  const router = useRouter();
  const pathname = usePathname();

  useEffect(() => {
    if (session.status !== "anonymous") return;
    // Back to this very page afterwards, query and all (read here, so no page waits on it).
    router.replace(signInFor(`${pathname}${window.location.search}`));
  }, [session.status, router, pathname]);

  if (session.status === "unavailable") {
    return (
      <main id="main" className={s.gate}>
        <p role="alert">{session.failure.message}</p>
        <button type="button" className="button" onClick={() => void reload()}>
          Try again
        </button>
      </main>
    );
  }

  if (session.status !== "signed-in") {
    return (
      <main id="main" className={s.gate}>
        <p role="status" className={s.waiting}>
          <span className={s.light} aria-hidden="true" />
          {session.status === "signed-out" ? "Signing out…" : "Opening Zeno…"}
        </p>
      </main>
    );
  }

  return (
    <>
      <Bar user={session.user} rule={rule} pathname={pathname} />
      {children}
    </>
  );
}

function Bar({ user, rule, pathname }: { user: User; rule: string; pathname: string }) {
  const items = navFor(user.role);
  return (
    <header className={s.header} data-app-bar="">
      <div className={`wrap ${s.row}`}>
        <Link href="/library" className={s.mark} aria-label="Zeno, your library">
          zeno
          <span className={s.dot} aria-hidden="true" />
        </Link>
        <nav aria-label="Sections" className={s.nav}>
          <ul>
            {items.map((item) => (
              <li key={item.href}>
                <Link href={item.href} aria-current={isCurrent(item.href, pathname) ? "page" : undefined}>
                  {item.label}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
        <AccountMenu user={user} pathname={pathname} />
      </div>
      <svg className={s.rule} viewBox="0 0 1200 9" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={rule} />
      </svg>
    </header>
  );
}

/** The person's badge, opening a small menu: who is signed in, their settings, and signing out. */
function AccountMenu({ user, pathname }: { user: User; pathname: string }) {
  const { signOut } = useSession();
  const [open, setOpen] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  // Closes on a click elsewhere, on Escape (giving focus back to the badge), and on moving page.
  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
        button.current?.focus();
      }
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  useEffect(() => setOpen(false), [pathname]);

  return (
    <div className={s.account} ref={root}>
      <button
        ref={button}
        type="button"
        className={s.badge}
        aria-expanded={open}
        aria-controls="account-menu"
        onClick={() => setOpen((value) => !value)}
      >
        <span className={s.initials} aria-hidden="true">
          {initials(user.name)}
        </span>
        <span className={s.name}>{user.name}</span>
        <span className="visually-hidden">, account menu</span>
      </button>
      <div id="account-menu" className={s.menu} hidden={!open}>
        <p className={s.who}>
          <span className={s.whoName}>{user.name}</span>
          {user.email ? <span className={s.whoEmail}>{user.email}</span> : null}
        </p>
        <ul>
          <li>
            <Link href="/settings" aria-current={isCurrent("/settings", pathname) ? "page" : undefined}>
              Settings
            </Link>
          </li>
          <li>
            <button
              type="button"
              disabled={leaving}
              onClick={() => {
                setLeaving(true);
                void signOut();
              }}
            >
              {leaving ? "Signing out…" : "Sign out"}
            </button>
          </li>
        </ul>
      </div>
    </div>
  );
}

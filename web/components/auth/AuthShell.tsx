import Link from "next/link";
import type { ReactNode } from "react";

import { Drawing } from "@/components/art/Peep";
import { doodles, peeps, type DoodleName, type PeepName } from "@/components/art/peeps";
import { Sheet } from "@/components/sketch/Sheet";

import s from "./AuthShell.module.css";
import { GoogleButton } from "./GoogleButton";
import { OrDivider } from "./OrDivider";

type Art = { doodle: DoodleName } | { peep: PeepName };

/**
 * The page every account screen sits on: the wordmark, a heading in the marker, one line of
 * explanation, the form on a sheet of paper, and a drawing beside it with a note in the margin.
 * Nothing here moves.
 */
export function AuthShell({
  title,
  intro,
  art,
  note,
  google,
  children,
  footer,
}: {
  title: string;
  intro?: ReactNode;
  art: Art;
  /** A line handwritten under the drawing. Decoration: never anything the form needs. */
  note?: string;
  /** Offer "Continue with Google" above the form, coming back to this path. */
  google?: { next: string; label?: string };
  children: ReactNode;
  /** Links to the neighbouring screens, set under the sheet. */
  footer?: ReactNode;
}) {
  const image = "doodle" in art ? doodles[art.doodle] : peeps[art.peep];
  return (
    <div className={s.page}>
      <header className={`wrap ${s.bar}`}>
        <Link href="/" className={s.mark} aria-label="Zeno home">
          zeno
          <span className={s.dot} aria-hidden="true" />
        </Link>
        <Link href="/" className={s.back}>
          Back to the site
        </Link>
      </header>
      <main id="main" className={`wrap ${s.main}`}>
        <div className={s.column}>
          <h1 className={s.title}>{title}</h1>
          {intro ? <p className={s.intro}>{intro}</p> : null}
          <Sheet seed={title.length * 7 + 3} w={540} h={620} className={s.sheet}>
            {google ? (
              <>
                <GoogleButton next={google.next} label={google.label} />
                <OrDivider />
              </>
            ) : null}
            {children}
          </Sheet>
          {footer ? <p className={s.footer}>{footer}</p> : null}
        </div>
        <figure className={s.art} aria-hidden="true">
          <Drawing art={image} blend={"peep" in art} priority className={"doodle" in art ? s.doodle : s.peep} />
          {note ? <figcaption className={`note ${s.note}`}>{note}</figcaption> : null}
        </figure>
      </main>
    </div>
  );
}

/** A link in the line under the sheet. */
export function FooterLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link href={href} className={s.footerLink}>
      {children}
    </Link>
  );
}

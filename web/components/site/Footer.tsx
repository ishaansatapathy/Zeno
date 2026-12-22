import { footer, header, links, nav } from "@/content/landing";

import s from "./Footer.module.css";

export function Footer() {
  return (
    <footer className={s.footer}>
      <div className={`wrap ${s.grid}`}>
        <a href="/" className={s.mark} aria-label={header.home}>
          zeno
          <span className={s.dot} aria-hidden="true" />
        </a>
        <nav aria-label="Footer" className={s.nav}>
          <ul>
            {nav.map((item) => (
              <li key={item.href}>
                <a href={item.href}>{item.label}</a>
              </li>
            ))}
            <li>
              <a href={links.signIn}>{header.signIn}</a>
            </li>
            <li>
              <a href={links.start}>{header.start}</a>
            </li>
          </ul>
        </nav>
        <p className={s.credits}>{footer.credits}</p>
        <p className={s.copy}>{footer.copyright}</p>
      </div>
    </footer>
  );
}

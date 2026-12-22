import { header, links, nav } from "@/content/landing";
import { stroke } from "@/lib/sketch";

import s from "./Header.module.css";

/**
 * The bar along the top. It stays in reach while reading: the page's motion slides it away while
 * scrolling down and brings it back on the way up (or as soon as anything in it has focus).
 */
export function Header() {
  const rule = stroke(
    [
      [0, 4],
      [400, 5.5],
      [800, 3.5],
      [1200, 5],
    ],
    17,
    2,
  );
  return (
    <header className={s.header} data-header="">
      <div className={`wrap ${s.bar}`}>
        <a href="/" className={s.mark} aria-label={header.home}>
          zeno
          <span className={s.dot} aria-hidden="true" />
        </a>
        <nav aria-label="Main" className={s.nav}>
          <ul>
            {nav.map((item) => (
              <li key={item.href}>
                <a href={item.href}>{item.label}</a>
              </li>
            ))}
          </ul>
        </nav>
        <div className={s.actions}>
          <a href={links.signIn} className={s.signIn}>
            {header.signIn}
          </a>
          <a href={links.start} className={`button ${s.start}`}>
            {header.start}
          </a>
        </div>
      </div>
      <svg className={s.rule} viewBox="0 0 1200 9" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={rule} />
      </svg>
    </header>
  );
}

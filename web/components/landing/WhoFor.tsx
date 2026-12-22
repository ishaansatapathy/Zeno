import { Drawing } from "@/components/art/Peep";
import { peeps } from "@/components/art/peeps";
import { Frame } from "@/components/sketch/Frame";
import { who } from "@/content/landing";

import s from "./WhoFor.module.css";

/** A wall of faces, each in its own colour, each with the thing they would record. */
export function WhoFor() {
  return (
    <section id={who.id} className={s.who} aria-labelledby="who-title" data-scene="who">
      <div className="wrap">
        <div className={`head ${s.head}`}>
          <h2 id="who-title" data-reveal="lines">
            {who.title}
          </h2>
          <p>{who.lead}</p>
        </div>
        <ul className={s.grid}>
          {who.people.map((person, i) => (
            <li key={person.role} className={s.person} data-who="person">
              <Frame w={240} h={240} seed={600 + i} tone={person.tone} className={s.frame}>
                <div className={s.face} data-who="face">
                  <Drawing art={peeps[person.peep]} className={s.peep} />
                </div>
              </Frame>
              <h3>{person.role}</h3>
              <p>{person.line}</p>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

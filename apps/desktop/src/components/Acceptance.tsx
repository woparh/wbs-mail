import { useEffect, useRef, useState } from "react";
import { Icon } from "../icons";
import { LEGAL_DOCS, type LegalDoc } from "../legal";

/** localStorage key holding the legal revision the user accepted. */
export const LEGAL_ACCEPTED_KEY = "wbs-mail-legal-accepted";

/** What the user agrees to on first launch; the full bundled texts are shown below the points. */
const POINTS = [
  "WBS Mail бесплатен, а его исходный код открыт на GitHub под лицензией MIT.",
  "Письма, вложения, ящики и настройки хранятся только на вашем устройстве.",
  "Пароли и токены лежат в системном хранилище устройства (Windows Credential Manager или Android Keystore); рекламы, аналитики и телеметрии нет.",
  "Обновления на Windows приходят с GitHub Releases и проверяются по цифровой подписи.",
];

const DOCS: LegalDoc[] = [LEGAL_DOCS.terms, LEGAL_DOCS.privacy, LEGAL_DOCS.license];

interface AcceptanceProps {
  onAccept: () => void;
}

/**
 * First-launch acceptance panel (like the WBS Kit onboarding step): four plain-language points,
 * the bundled terms, privacy policy and MIT license, and a checkbox enabled once the text has
 * been read to the end. Shown until the current legal revision is accepted.
 */
export function Acceptance({ onAccept }: AcceptanceProps) {
  const [agree, setAgree] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const docsRef = useRef<HTMLDivElement>(null);

  // Short documents (or large windows) need no scrolling — allow accepting right away.
  useEffect(() => {
    const el = docsRef.current;
    if (!el) return;
    const check = () => {
      if (el.scrollHeight <= el.clientHeight + 24) setScrolled(true);
    };
    check();
    const timer = window.setTimeout(check, 120);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(check);
    observer?.observe(el);
    return () => {
      window.clearTimeout(timer);
      observer?.disconnect();
    };
  }, []);

  const onDocsScroll = () => {
    const el = docsRef.current;
    if (el && el.scrollTop + el.clientHeight >= el.scrollHeight - 16) setScrolled(true);
  };

  return (
    <div className="accept-gate">
      <section
        className="accept-card panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="accept-title"
        aria-describedby="accept-sub"
      >
        <header className="accept-head">
          <div className="accept-head-text">
            <h1 id="accept-title">Лицензия и конфиденциальность</h1>
            <p id="accept-sub">
              Прочитайте условия и примите их, чтобы начать пользоваться WBS Mail.
            </p>
          </div>
        </header>

        <ul className="accept-points">
          {POINTS.map((point) => (
            <li key={point}>
              <span className="accept-check" aria-hidden="true">
                <Icon name="check" size={13} />
              </span>
              <span>{point}</span>
            </li>
          ))}
        </ul>

        <div
          ref={docsRef}
          className="accept-docs"
          tabIndex={0}
          onScroll={onDocsScroll}
          aria-label="Пользовательское соглашение, политика конфиденциальности и лицензия MIT"
        >
          {DOCS.map((doc) => (
            <article key={doc.id} className="accept-doc">
              <h2>{doc.title}</h2>
              <p className="accept-doc-meta">
                {doc.subtitle} · редакция от {doc.updated}
              </p>
              <p className="accept-doc-intro">{doc.intro}</p>
              {doc.sections.map((section) => (
                <section key={section.heading} className="accept-doc-sec">
                  <h3>{section.heading}</h3>
                  {section.paragraphs?.map((paragraph, index) => (
                    <p key={index}>{paragraph}</p>
                  ))}
                  {section.bullets && (
                    <ul>
                      {section.bullets.map((item, index) => (
                        <li key={index}>
                          <Icon name="check" size={13} />
                          <span>{item}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                </section>
              ))}
            </article>
          ))}
          <p className="accept-doc-foot">© 2026 WopBlockStudio (WBS) · https://wopblockstudio.ru</p>
        </div>

        <footer className="accept-foot">
          <label className={"accept-agree" + (!scrolled && !agree ? " dim" : "")}>
            <input
              type="checkbox"
              checked={agree}
              disabled={!scrolled && !agree}
              onChange={(event) => setAgree(event.target.checked)}
            />
            <span>
              Я принимаю пользовательское соглашение, политику конфиденциальности и лицензию MIT
            </span>
          </label>
          <div className="accept-actions">
            {!scrolled && !agree && (
              <span className="accept-hint" aria-live="polite">
                Прокрутите текст до конца
              </span>
            )}
            <button
              type="button"
              className="btn primary accept-btn"
              disabled={!agree}
              onClick={onAccept}
            >
              <Icon name="check" size={16} />
              <span>Принять и продолжить</span>
            </button>
          </div>
        </footer>
      </section>
      <p className="accept-note">
        Условия принимаются один раз. Документы всегда доступны в «Настройки → О программе».
      </p>
    </div>
  );
}

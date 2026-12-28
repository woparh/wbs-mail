import { useEffect, useRef } from "react";
import { LEGAL_DOCS, type LegalDocId } from "../legal";
import { Icon } from "../icons";

interface LegalDialogProps {
  docId: LegalDocId;
  onClose: () => void;
}

/** Offline reader for the bundled legal documents (privacy, terms, MIT license, third-party notices). */
export function LegalDialog({ docId, onClose }: LegalDialogProps) {
  const doc = LEGAL_DOCS[docId];
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    closeRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [onClose]);

  return (
    <div
      className="modal-backdrop legal-back"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <section className="legal-dialog panel" role="dialog" aria-modal="true" aria-label={doc.title}>
        <header className="legal-head">
          <span className="legal-head-icon" aria-hidden="true">
            <Icon name="shield" size={19} />
          </span>
          <div className="legal-head-text">
            <h2>{doc.title}</h2>
            <p>
              {doc.subtitle} · редакция от {doc.updated}
            </p>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="icon-btn"
            onClick={onClose}
            aria-label="Закрыть документ"
            title="Закрыть"
          >
            <Icon name="x" size={18} />
          </button>
        </header>
        <div className="legal-body">
          <p className="legal-intro">{doc.intro}</p>
          {doc.sections.map((section) => (
            <section key={section.heading} className="legal-section">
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
          <p className="legal-foot">© 2026 WopBlockStudio (WBS) · https://wopblockstudio.ru</p>
        </div>
      </section>
    </div>
  );
}

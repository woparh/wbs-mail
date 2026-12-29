import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  LEGAL_DOCS,
  LEGAL_ORDER,
  legalDocPlainText,
  type LegalDocId,
} from "../legal";
import { Icon, LogoMark, type IconName } from "../icons";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";

interface LegalDialogProps {
  docId: LegalDocId;
  logo?: LogoVariant;
  onClose: () => void;
}

const LEGAL_ICONS: Record<LegalDocId, IconName> = {
  privacy: "shield",
  terms: "file",
  license: "check",
  "third-party": "layers",
};

/**
 * Full-window legal reader using the same WBS Kit onboarding shell as the first-launch
 * agreement window. Documents switch in the left rail and stay readable offline.
 */
export function LegalDialog({ docId, logo = DEFAULT_LOGO, onClose }: LegalDialogProps) {
  const [activeId, setActiveId] = useState<LegalDocId>(docId);
  const doc = LEGAL_DOCS[activeId];
  const closeRef = useRef<HTMLButtonElement>(null);
  const activeTabRef = useRef<HTMLButtonElement>(null);
  const activeIndex = Math.max(0, LEGAL_ORDER.indexOf(activeId));

  // On a phone the document rail is a horizontal scroller: keep the active tab visible.
  useEffect(() => {
    activeTabRef.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [activeId]);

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

  // Portaled to <body>: the page behind is animated with a filled transform, which would
  // otherwise become the containing block for position:fixed and shrink the overlay to the
  // page card (12,70…985) instead of covering the whole viewport above the dock.
  return createPortal(
    <div className="ob-shell legal-overlay">
      <div className="ob-glow g1" aria-hidden="true" />
      <div className="ob-glow g2" aria-hidden="true" />
      <header className="ob-bar" data-tauri-drag-region>
        <div className="ob-brand" data-tauri-drag-region>
          <LogoMark size={26} variant={logo} />
          <b>
            WBS <i>Mail</i>
          </b>
          <small>Документы</small>
        </div>
        <div className="ob-bar-btns">
          <button
            ref={closeRef}
            type="button"
            className="close"
            onClick={onClose}
            aria-label="Закрыть документ"
            title="Закрыть"
          >
            <Icon name="close" size={15} />
          </button>
        </div>
      </header>

      <div className="ob-body">
        <aside className="ob-rail" aria-label="Документы WBS Mail">
          {LEGAL_ORDER.map((id) => {
            const item = LEGAL_DOCS[id];
            const active = id === activeId;
            return (
              <button
                key={id}
                ref={active ? activeTabRef : undefined}
                type="button"
                className={`ob-rail-item ${active ? "active" : ""}`}
                onClick={() => setActiveId(id)}
                aria-current={active ? "page" : undefined}
              >
                <span className="ic">
                  <Icon name={LEGAL_ICONS[id]} size={15} />
                </span>
                <span className="tx">{item.title}</span>
              </button>
            );
          })}
          <div className="ob-rail-foot">
            <span>Редакция</span>
            <span>{doc.updated}</span>
          </div>
        </aside>

        <main className="ob-main">
          <section className="ob-step ob-eula-step legal-step" key={doc.id}>
            <h1>{doc.title}</h1>
            <p className="ob-sub">
              {doc.subtitle} · редакция от {doc.updated}
            </p>
            <div className="ob-eula legal-doc-scroll" tabIndex={0} aria-label={doc.title}>
              <pre>{legalDocPlainText(doc)}</pre>
            </div>
          </section>
          <footer className="ob-actions">
            <button type="button" className="ob-btn ghost" onClick={onClose}>
              Закрыть
            </button>
            <div className="ob-dots" aria-hidden="true">
              {LEGAL_ORDER.map((id, index) => (
                <span
                  key={id}
                  className={index === activeIndex ? "on" : index < activeIndex ? "past" : ""}
                  onClick={() => setActiveId(id)}
                />
              ))}
            </div>
            <button type="button" className="ob-btn primary" onClick={onClose}>
              Понятно
            </button>
          </footer>
        </main>
      </div>
    </div>,
    document.body,
  );
}

import { useEffect, useRef } from "react";
import { WHATS_NEW } from "../whatsNew";
import { Icon } from "../icons";

interface WhatsNewAction {
  label: string;
  onClick: () => void;
  busy?: boolean;
}

interface WhatsNewProps {
  version: string;
  hasUnseen: boolean;
  onClose: () => void;
  onOpenGithub: () => void;
  updateAction?: WhatsNewAction | null;
}

/** «Что нового» в духе WBS Kit: отдельное окно с карточками релизов, версией, тегом,
 *  датой и списком изменений; невиданная версия отмечается баннером и точкой в меню. */
export function WhatsNew({
  version,
  hasUnseen,
  onClose,
  onOpenGithub,
  updateAction,
}: WhatsNewProps) {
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
      className="modal-backdrop wn-back"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <section className="wn-dialog panel" role="dialog" aria-modal="true" aria-label="Что нового">
        <header className="wn-head">
          <span className="wn-head-icon" aria-hidden="true">
            <Icon name="sparkles" size={19} />
          </span>
          <div className="wn-head-text">
            <h2>Что нового</h2>
            <p>Что изменилось в WBS Mail и что стало удобнее</p>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="icon-btn"
            onClick={onClose}
            aria-label="Закрыть что нового"
            title="Закрыть"
          >
            <Icon name="x" size={18} />
          </button>
        </header>

        <div className="wn-body">
          {hasUnseen && (
            <div className="new-banner">
              <Icon name="sparkles" size={18} />
              <div>
                <b>WBS Mail обновился до версии {version}</b>
                <small>Посмотрите, что нового появилось в этой версии.</small>
              </div>
            </div>
          )}

          <div className="new-list">
            {WHATS_NEW.map((release, index) => (
              <article key={release.version} className={`new-card ${index === 0 ? "fresh" : ""}`}>
                <div className="new-head">
                  <span className="new-ver">v{release.version}</span>
                  {release.tag && <span className="new-tag">{release.tag}</span>}
                  <span className="new-date">{release.date}</span>
                  {index === 0 && <span className="new-now">Сейчас</span>}
                </div>
                <h3>{release.title}</h3>
                <ul>
                  {release.items.map((item, itemIndex) => (
                    <li key={itemIndex}>
                      <Icon name="check" size={14} />
                      <span>{item}</span>
                    </li>
                  ))}
                </ul>
              </article>
            ))}
          </div>

          <div className="new-foot">
            <div className="txt">
              <b>Помощь и идеи</b>
              <small>
                Нашли ошибку или есть предложение? Откройте репозиторий на GitHub — исходный код
                открыт, там же выходят обновления и APK для Android.
              </small>
            </div>
            <div className="new-foot-actions">
              <button type="button" className="btn ghost" onClick={onOpenGithub}>
                <Icon name="github" size={15} />
                <span>GitHub</span>
              </button>
              {updateAction && (
                <button
                  type="button"
                  className="btn primary"
                  onClick={updateAction.onClick}
                  disabled={updateAction.busy}
                >
                  <Icon name="download" size={15} />
                  <span>{updateAction.label}</span>
                </button>
              )}
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}

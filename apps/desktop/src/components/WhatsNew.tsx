import { WHATS_NEW } from "../whatsNew";
import { Icon } from "../icons";
import { PageHead } from "./HubChrome";

interface WhatsNewProps {
  version: string;
  hasUnseen: boolean;
}

/** Full-page «Что нового» in the WBS Kit hub format: gradient heading, release cards and footer. */
export function WhatsNew({ version, hasUnseen }: WhatsNewProps) {
  return (
    <div className="page">
      <PageHead
        title="Что нового"
        sub="Обновления простыми словами — без технического жаргона."
      />

      {hasUnseen && (
        <div className="glass new-banner">
          <Icon name="sparkles" size={18} style={{ color: "#c4b5fd", flex: "none" }} />
          <div>
            <b>WBS Mail обновился до версии {version}</b>
            <small>Ниже — что изменилось и чем это удобно. Старые версии тоже на месте.</small>
          </div>
        </div>
      )}

      <div className="new-list">
        {WHATS_NEW.map((release, index) => (
          <article
            key={release.version}
            className={`glass new-card${index === 0 ? " fresh" : ""}`}
          >
            <div className="new-head">
              <span className="new-ver">v{release.version}</span>
              {release.tag && <span className="new-tag">{release.tag}</span>}
              <span className="new-date">{release.date}</span>
              {index === 0 && <span className="new-now">последнее</span>}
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

      <div className="glass new-foot">
        <div className="txt">
          <b>Помощь и идеи</b>
          <small>
            Нашли ошибку или есть предложение? Исходный код WBS Mail открыт на GitHub, там же
            выходят обновления и APK для Android. Звёздочка на GitHub помогает проекту развиваться.
          </small>
        </div>
        <span className="diag-pill on">Открытый исходный код</span>
      </div>
    </div>
  );
}

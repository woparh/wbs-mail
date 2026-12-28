import type { CSSProperties } from "react";
import type { MessageDetail } from "../types";
import { Icon } from "../icons";
import {
  addressListText,
  displaySenderName,
  formatBytes,
  formatFullDate,
  providerLabel,
} from "../format";
import { EmailFrame } from "./EmailFrame";
import { ProviderLogo } from "./ProviderLogo";

interface ReaderProps {
  detail: MessageDetail | null;
  loading: boolean;
  /** Provider and account address are shown only when real mailboxes are connected. */
  showAccounts: boolean;
  onBack: () => void;
  onReply: () => void;
  onToggleStar: () => void;
  onToggleSeen: () => void;
  onArchive: () => void;
  onTrash: () => void;
  onExternalLink: (href: string) => void;
}

export function Reader({
  detail,
  loading,
  showAccounts,
  onBack,
  onReply,
  onToggleStar,
  onToggleSeen,
  onArchive,
  onTrash,
  onExternalLink,
}: ReaderProps) {
  if (loading && !detail) {
    return (
      <section className="panel reader" aria-label="Просмотр письма" aria-busy="true">
        <div className="reader-loading" aria-hidden="true">
          <span className="sk sk-line" style={{ width: "28%" }} />
          <span className="sk sk-line sk-title" style={{ width: "72%" }} />
          <div className="reader-loading-sender">
            <span className="sk sk-avatar" />
            <div className="sk-lines">
              <span className="sk sk-line" style={{ width: "36%" }} />
              <span className="sk sk-line" style={{ width: "24%" }} />
            </div>
          </div>
          <span className="sk sk-body" />
        </div>
      </section>
    );
  }

  if (!detail) {
    return (
      <section className="panel reader" aria-label="Просмотр письма">
        <div className="reader-empty">
          <span className="empty-orb big">
            <Icon name="mail-open" size={34} />
          </span>
          <h2>Выберите письмо</h2>
          <p>
            Откройте письмо из списка — здесь появятся его текст, вложения и действия.
            Непрочитанное письмо отметится прочитанным автоматически.
          </p>
        </div>
      </section>
    );
  }

  const s = detail.summary;
  const seen = s.flags.seen;
  const flagged = s.flags.flagged;
  const inTrash = s.mailbox_role === "trash";
  const canArchive = s.mailbox_role !== "archive" && !inTrash;
  const providerStyle = { "--pcolor": s.account_color } as CSSProperties;
  const senderName = displaySenderName(s.from);
  return (
    <section className="panel reader" aria-label="Просмотр письма">
      <div className="reader-bar">
        <div className="reader-bar-left">
          <button
            type="button"
            className="icon-btn reader-back"
            onClick={onBack}
            aria-label="Назад к списку"
            title="Назад к списку"
          >
            <Icon name="chevron-left" size={20} />
          </button>
          <span className="folder-chip" title={s.mailbox_name}>
            <span
              className="acct-dot"
              style={{ background: s.account_color }}
              aria-hidden="true"
            />
            <span className="folder-chip-name">{s.mailbox_name}</span>
          </span>
          {showAccounts && (
            <span className="reader-account" title={s.account_email}>
              {providerLabel(s.provider)} · {s.account_email}
            </span>
          )}
        </div>
        <div className="reader-actions" role="group" aria-label="Действия с письмом">
          <button
            type="button"
            className="icon-btn accent"
            onClick={onReply}
            aria-label="Ответить"
            title="Ответить"
          >
            <Icon name="reply" size={18} />
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={onToggleSeen}
            aria-label={seen ? "Пометить непрочитанным" : "Пометить прочитанным"}
            title={seen ? "Пометить непрочитанным" : "Пометить прочитанным"}
          >
            <Icon name={seen ? "mail" : "mail-open"} size={18} />
          </button>
          <button
            type="button"
            className={`icon-btn star ${flagged ? "on" : ""}`}
            onClick={onToggleStar}
            aria-label={flagged ? "Снять флаг" : "Поставить флаг"}
            aria-pressed={flagged}
            title={flagged ? "Снять флаг" : "Поставить флаг"}
          >
            <Icon name="star" size={18} filled={flagged} />
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={onArchive}
            disabled={!canArchive}
            aria-label="В архив"
            title="В архив"
          >
            <Icon name="archive" size={18} />
          </button>
          <button
            type="button"
            className="icon-btn danger"
            onClick={onTrash}
            aria-label={inTrash ? "Удалить навсегда" : "В корзину"}
            title={inTrash ? "Удалить навсегда" : "В корзину"}
          >
            <Icon name="trash" size={18} />
          </button>
        </div>
      </div>

      <div className="reader-scroll">
        <h1 className="reader-subject">{s.subject || "(без темы)"}</h1>

        <div className="sender-block">
          <span className="sender-avatar" style={providerStyle} aria-hidden="true">
            <ProviderLogo provider={s.provider} size={24} />
          </span>
          <div className="sender-main">
            <div className="sender-line">
              <span className="sender-name">{senderName}</span>
              <span className="sender-email">&lt;{s.from.email}&gt;</span>
            </div>
            <div className="recipient-line">
              <span className="recipient-key">Кому:</span> {addressListText(s.to) || "—"}
            </div>
            {detail.cc.length > 0 && (
              <div className="recipient-line">
                <span className="recipient-key">Копия:</span> {addressListText(detail.cc)}
              </div>
            )}
          </div>
          <time className="sender-date" dateTime={s.date} title={formatFullDate(s.date)}>
            {formatFullDate(s.date)}
          </time>
        </div>

        <div className="mail-body">
          {detail.has_body ? (
            detail.body_html && detail.body_html.trim() ? (
              <EmailFrame
                key={detail.summary.id}
                html={detail.body_html}
                messageId={detail.summary.id}
                onExternalLink={onExternalLink}
              />
            ) : (
              <div className="mail-text">{detail.body_text}</div>
            )
          ) : (
            <div className="mail-missing">
              <Icon name="clock" size={16} />
              <span>Тело письма ещё не загружено. Оно появится здесь после синхронизации.</span>
            </div>
          )}
        </div>

        {detail.attachments.length > 0 && (
          <div className="attachments">
            <h3 className="attachments-title">
              Вложения
              <span className="attachments-count">{detail.attachments.length}</span>
            </h3>
            <div className="attachment-grid">
              {detail.attachments.map((file) => (
                <div className="attachment-chip" key={file.id} title={`${file.filename} · ${file.mime}`}>
                  <span className="attachment-icon">
                    <Icon name="paperclip" size={16} />
                  </span>
                  <span className="attachment-text">
                    <span className="attachment-name">{file.filename}</span>
                    <span className="attachment-meta">
                      {formatBytes(file.size_bytes)} · {file.mime || "файл"}
                    </span>
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

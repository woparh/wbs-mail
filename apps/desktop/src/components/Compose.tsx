import { useEffect, useRef, useState } from "react";
import type { AccountOverview, PendingAttachment, SendDraft } from "../types";
import { Icon } from "../icons";
import { parseAddressField } from "../format";
import { isAndroid, pickAndroidFiles } from "../platform";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} Б`;
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} КБ`;
  return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} МБ`;
}

export interface ComposeSeed {
  accountId: string;
  to: string;
  cc: string;
  subject: string;
  body: string;
  inReplyTo: string | null;
  references: string[];
  mode: "new" | "reply";
}

interface ComposeProps {
  accounts: AccountOverview[];
  seed: ComposeSeed;
  sending: boolean;
  error: string | null;
  attachments: PendingAttachment[];
  attaching: boolean;
  onAttachFiles: (files: File[]) => void;
  onRemoveAttachment: (id: string) => void;
  onClose: () => void;
  onSend: (accountId: string, draft: SendDraft) => void;
}

export function Compose({
  accounts,
  seed,
  sending,
  error,
  attachments,
  attaching,
  onAttachFiles,
  onRemoveAttachment,
  onClose,
  onSend,
}: ComposeProps) {
  const [accountId, setAccountId] = useState(seed.accountId);
  const [to, setTo] = useState(seed.to);
  const [cc, setCc] = useState(seed.cc);
  const [subject, setSubject] = useState(seed.subject);
  const [body, setBody] = useState(seed.body);
  const [localError, setLocalError] = useState<string | null>(null);
  const toRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      if (seed.mode === "new") toRef.current?.focus();
    }, 40);
    return () => window.clearTimeout(timer);
  }, [seed.mode]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !sending) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, sending]);

  const submit = () => {
    if (sending) return;
    if (attaching) {
      setLocalError("Дождитесь окончания прикрепления файлов.");
      return;
    }
    if (!accountId) {
      setLocalError("Выберите ящик, с которого отправить письмо.");
      return;
    }
    const parsedTo = parseAddressField(to);
    const parsedCc = parseAddressField(cc);
    if (parsedTo.addresses.length === 0) {
      setLocalError("Укажите хотя бы одного получателя в поле «Кому».");
      toRef.current?.focus();
      return;
    }
    if (parsedTo.invalid.length > 0 || parsedCc.invalid.length > 0) {
      const bad = [...parsedTo.invalid, ...parsedCc.invalid].join(", ");
      setLocalError(`Проверьте адреса: ${bad}`);
      return;
    }
    if (!subject.trim() && !body.trim()) {
      setLocalError("Добавьте тему или текст письма.");
      return;
    }
    setLocalError(null);
    onSend(accountId, {
      to: parsedTo.addresses,
      cc: parsedCc.addresses,
      bcc: [],
      subject: subject.trim(),
      body_text: body,
      body_html: null,
      attachments: attachments.map((item) => ({
        filename: item.filename,
        mime: item.mime,
        data_base64: item.dataBase64,
      })),
      in_reply_to: seed.inReplyTo,
      references: seed.references,
    });
  };

  const shownError = localError ?? error;

  return (
    <div
      className="modal-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !sending) onClose();
      }}
    >
      <div className="compose panel" role="dialog" aria-modal="true" aria-label="Новое письмо">
        <div className="compose-head">
          <div className="compose-title">
            <span className="compose-icon">
              <Icon name={seed.mode === "reply" ? "reply" : "draft"} size={17} />
            </span>
            <h2>{seed.mode === "reply" ? "Ответ на письмо" : "Новое письмо"}</h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            disabled={sending}
            aria-label="Закрыть"
            title="Закрыть"
          >
            <Icon name="x" size={18} />
          </button>
        </div>

        <form
          className="compose-form"
          onSubmit={(event) => {
            event.preventDefault();
            submit();
          }}
        >
          <label className="field">
            <span className="field-label">От кого</span>
            <select
              className="field-input"
              value={accountId}
              onChange={(event) => setAccountId(event.target.value)}
              disabled={sending}
            >
              {accounts.map((item) => (
                <option key={item.account.id} value={item.account.id}>
                  {item.account.display_name} · {item.account.email}
                </option>
              ))}
            </select>
          </label>

          <label className="field">
            <span className="field-label">Кому</span>
            <input
              ref={toRef}
              className="field-input"
              value={to}
              onChange={(event) => setTo(event.target.value)}
              placeholder="name@example.com"
              autoComplete="off"
              spellCheck={false}
              disabled={sending}
              readOnly={seed.mode === "reply"}
              inputMode="email"
            />
          </label>

          <label className="field">
            <span className="field-label">Копия</span>
            <input
              className="field-input"
              value={cc}
              onChange={(event) => setCc(event.target.value)}
              placeholder="необязательно"
              autoComplete="off"
              spellCheck={false}
              disabled={sending}
              inputMode="email"
            />
          </label>

          <label className="field">
            <span className="field-label">Тема</span>
            <input
              className="field-input"
              value={subject}
              onChange={(event) => setSubject(event.target.value)}
              placeholder="Тема письма"
              autoComplete="off"
              disabled={sending}
            />
          </label>

          <label className="field field-body">
            <span className="sr-only">Текст письма</span>
            <textarea
              className="field-input field-textarea"
              value={body}
              onChange={(event) => setBody(event.target.value)}
              placeholder="Текст письма…"
              disabled={sending}
            />
          </label>

          <div className="compose-tools">
            <button
              type="button"
              className="attach-btn"
              disabled={sending || attaching}
              onClick={() => {
                if (isAndroid && pickAndroidFiles()) return;
                fileInputRef.current?.click();
              }}
              title="Прикрепить файлы"
            >
              <Icon
                name={attaching ? "spinner" : "paperclip"}
                size={15}
                className={attaching ? "spin" : undefined}
              />
              <span>{attaching ? "Прикрепляем…" : "Прикрепить файл"}</span>
            </button>
            <input
              ref={fileInputRef}
              type="file"
              multiple
              className="sr-only"
              tabIndex={-1}
              aria-hidden="true"
              onChange={(event) => {
                const files = Array.from(event.target.files ?? []);
                event.target.value = "";
                if (files.length > 0) onAttachFiles(files);
              }}
            />
            <span className="attach-hint">
              {isAndroid
                ? "до 25 МБ на файл · до 50 МБ всего"
                : "или перетащите файлы из Проводника в окно · до 25 МБ на файл"}
            </span>
          </div>

          {attachments.length > 0 && (
            <div className="attach-list" aria-label="Вложения к письму">
              {attachments.map((item) => (
                <span key={item.id} className="attach-chip" title={`${item.filename} · ${item.mime}`}>
                  <span className="attach-chip-icon">
                    <Icon name="file" size={15} />
                  </span>
                  <span className="attach-chip-name">{item.filename}</span>
                  <span className="attach-chip-size">{formatBytes(item.size)}</span>
                  <button
                    type="button"
                    className="attach-chip-remove"
                    onClick={() => onRemoveAttachment(item.id)}
                    disabled={sending}
                    aria-label={`Убрать вложение ${item.filename}`}
                    title="Убрать вложение"
                  >
                    <Icon name="x" size={13} strokeWidth={2.1} />
                  </button>
                </span>
              ))}
            </div>
          )}

          {shownError && (
            <div className="compose-error" role="alert">
              <Icon name="alert" size={15} />
              <span>{shownError}</span>
            </div>
          )}

          <div className="compose-foot">
            <span className="compose-hint">
              <Icon name="shield" size={13} />
              Письмо уходит через SMTP вашего ящика и сохраняется в «Отправленные»
            </span>
            <div className="compose-buttons">
              <button type="button" className="btn ghost" onClick={onClose} disabled={sending}>
                Отмена
              </button>
              <button type="submit" className="btn primary" disabled={sending}>
                <Icon name={sending ? "spinner" : "send"} size={16} className={sending ? "spin" : undefined} />
                <span>{sending ? "Отправляем…" : "Отправить"}</span>
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText } from "../api";
import type { MessageDetail, TranslateProviderId } from "../types";
import { Icon } from "../icons";
import { translateHtml } from "../translateHtml";
import {
  addressListText,
  displaySenderName,
  formatBytes,
  formatCompactDate,
  formatFullDate,
  providerLabel,
} from "../format";
import {
  languageName,
  translateProviderShort,
  translateServiceLabel,
} from "../translate";
import { EmailFrame } from "./EmailFrame";
import { LinkifiedText } from "./LinkifiedText";
import { SenderAvatar } from "./SenderAvatar";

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
  /** Translation service chosen in Settings (shown in the third-party warning). */
  translateProvider: TranslateProviderId;
  /** Translate an opened letter automatically (off by default). */
  translateAuto: boolean;
  /** The user already dismissed the third-party translation warning. */
  translateWarned: boolean;
  onTranslateWarned: (warned: boolean) => void;
}

/** Result of translating one letter; kept in memory for the current app session only. */
interface CachedTranslation {
  already: boolean;
  /** Translated subject, or `null` when the original is kept. */
  subject: string | null;
  /** Translated body text (empty when `already`, or for HTML letters — see `html`). */
  body: string;
  /** Translated HTML of an HTML letter: same layout and pictures, translated text nodes. */
  html?: string;
  detected: string | null;
  provider: string;
}

const translationCache = new Map<number, CachedTranslation>();

type TranslatePhase = "idle" | "translating" | "done" | "error";
type TranslateView = "original" | "translated";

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
  translateProvider,
  translateAuto,
  translateWarned,
  onTranslateWarned,
}: ReaderProps) {
  const messageId = detail?.summary.id ?? null;
  const [trPhase, setTrPhase] = useState<TranslatePhase>("idle");
  const [trData, setTrData] = useState<CachedTranslation | null>(null);
  const [trError, setTrError] = useState<string | null>(null);
  const [trView, setTrView] = useState<TranslateView>("original");
  const [trWarnOpen, setTrWarnOpen] = useState(false);
  const [trDontWarn, setTrDontWarn] = useState(false);
  const trSeqRef = useRef(0);
  const trAbortRef = useRef<AbortController | null>(null);
  const autoTriedRef = useRef<number | null>(null);
  const warnCancelRef = useRef<HTMLButtonElement>(null);

  // Switching letters: stop the in-flight HTML translation and restore the session cache or
  // reset the translation state. A letter left before its translation finished may auto-translate
  // again next time it is opened; completed ones are already in `translationCache`.
  useEffect(() => {
    trSeqRef.current += 1;
    trAbortRef.current?.abort();
    trAbortRef.current = null;
    if (autoTriedRef.current !== null && autoTriedRef.current !== messageId) {
      autoTriedRef.current = null;
    }
    setTrWarnOpen(false);
    setTrDontWarn(false);
    setTrError(null);
    const cached = messageId != null ? translationCache.get(messageId) : undefined;
    if (cached) {
      setTrData(cached);
      setTrPhase("done");
      setTrView(cached.already ? "original" : "translated");
    } else {
      setTrData(null);
      setTrPhase("idle");
      setTrView("original");
    }
  }, [messageId]);

  useEffect(() => () => trAbortRef.current?.abort(), []);

  const runTranslate = useCallback(async () => {
    if (!detail || !detail.has_body) return;
    const id = detail.summary.id;
    const bodyText = (detail.body_text ?? "").trim();
    const emailHtml = (detail.body_html ?? "").trim();
    if (!bodyText && !emailHtml) {
      setTrPhase("error");
      setTrError("В письме нет текста для перевода.");
      return;
    }
    const subjectText = (detail.summary.subject ?? "").trim();
    const seq = ++trSeqRef.current;
    trAbortRef.current?.abort();
    const abort = new AbortController();
    trAbortRef.current = abort;
    setTrPhase("translating");
    setTrError(null);
    try {
      let already = false;
      let bodyTranslated = "";
      let translatedHtml: string | undefined;
      let detected: string | null = null;
      let provider = "";
      let usePlainFallback = !emailHtml;
      if (emailHtml) {
        // HTML letters are translated in place so the layout and pictures stay in the
        // Translated view; only plain-text letters switch to the text renderer.
        const htmlRes = await translateHtml(
          emailHtml,
          (text) => api.translateText(text, "ru"),
          { signal: abort.signal },
        );
        if (trSeqRef.current !== seq || abort.signal.aborted) return;
        if (htmlRes.nodes === 0) {
          // HTML with no translatable text (for example a picture-only letter): fall back to
          // the plain body when the backend extracted text from it.
          if (!bodyText) {
            setTrPhase("error");
            setTrError("В письме нет текста для перевода.");
            return;
          }
          usePlainFallback = true;
        } else if (htmlRes.changed) {
          translatedHtml = htmlRes.html;
          detected = htmlRes.detected;
          provider = htmlRes.provider ?? "";
        } else {
          // Nothing changed: every text node is already Russian (or untranslatable as is).
          already = true;
          detected = htmlRes.detected ?? "ru";
          provider = htmlRes.provider ?? "";
        }
      }
      if (usePlainFallback) {
        const bodyRes = await api.translateText(bodyText, "ru");
        if (trSeqRef.current !== seq || abort.signal.aborted) return;
        if (bodyRes.already_target) {
          already = true;
          detected = bodyRes.detected ?? "ru";
          provider = bodyRes.provider;
        } else {
          bodyTranslated = bodyRes.translated;
          detected = bodyRes.detected;
          provider = bodyRes.provider;
        }
      }
      if (already) {
        const result: CachedTranslation = {
          already: true,
          subject: null,
          body: "",
          detected,
          provider,
        };
        translationCache.set(id, result);
        setTrData(result);
        setTrPhase("done");
        setTrView("original");
        return;
      }
      let translatedSubject: string | null = null;
      if (subjectText) {
        try {
          const subjectRes = await api.translateText(subjectText, "ru");
          if (trSeqRef.current !== seq) return;
          if (!subjectRes.already_target && subjectRes.translated.trim()) {
            translatedSubject = subjectRes.translated.trim();
          }
        } catch {
          /* the subject stays in the original language if it cannot be translated */
        }
      }
      const result: CachedTranslation = {
        already: false,
        subject: translatedSubject,
        body: bodyTranslated,
        html: translatedHtml,
        detected,
        provider,
      };
      translationCache.set(id, result);
      setTrData(result);
      setTrPhase("done");
      setTrView("translated");
    } catch (err) {
      if (trSeqRef.current !== seq || abort.signal.aborted) return;
      setTrPhase("error");
      setTrError(errorText(err));
    } finally {
      if (trAbortRef.current === abort) trAbortRef.current = null;
    }
  }, [detail]);

  // Auto-translation (Settings → Автоперевод): translate once per opened letter. Until the
  // third-party warning is dismissed, the same warning dialog is shown instead of a request.
  useEffect(() => {
    if (!detail || !detail.has_body) return;
    if (!translateAuto) return;
    const id = detail.summary.id;
    if (translationCache.has(id) || autoTriedRef.current === id) return;
    autoTriedRef.current = id;
    if (!translateWarned) {
      setTrDontWarn(false);
      setTrWarnOpen(true);
      return;
    }
    void runTranslate();
  }, [detail, translateAuto, translateWarned, runTranslate]);

  // Warning dialog: focus «Отмена» and close on Escape or Android system back
  // (otherwise Back would close the letter underneath the open dialog).
  useEffect(() => {
    if (!trWarnOpen) return;
    warnCancelRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setTrWarnOpen(false);
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      setTrWarnOpen(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [trWarnOpen]);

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
  const senderName = displaySenderName(s.from);
  const translatedReady = trPhase === "done" && trData !== null && !trData.already;
  const showTranslated = translatedReady && trView === "translated";
  const translatedSubject =
    showTranslated && trData?.subject ? trData.subject : null;
  const displaySubject = translatedSubject ?? (s.subject || "(без темы)");
  const originalSubject = s.subject || "(без темы)";
  const fullDate = formatFullDate(s.date);
  const compactDate = formatCompactDate(s.date);
  const hasHtml = !!(detail.body_html && detail.body_html.trim());

  const openWarnOrTranslate = () => {
    if (!detail.has_body || trPhase === "translating") return;
    if (translatedReady) {
      setTrView((view) => (view === "translated" ? "original" : "translated"));
      return;
    }
    if (trPhase === "done" && trData?.already) return;
    if (trPhase === "error" && translateWarned) {
      void runTranslate();
      return;
    }
    if (!translateWarned) {
      setTrDontWarn(false);
      setTrWarnOpen(true);
      return;
    }
    void runTranslate();
  };

  const confirmWarn = () => {
    setTrWarnOpen(false);
    if (trDontWarn) onTranslateWarned(true);
    void runTranslate();
  };

  const retryTranslate = () => {
    if (trPhase === "translating") return;
    if (!translateWarned) {
      setTrDontWarn(false);
      setTrWarnOpen(true);
      return;
    }
    void runTranslate();
  };

  const translateButtonLabel =
    trPhase === "translating"
      ? "Идёт перевод…"
      : translatedReady
        ? showTranslated
          ? "Показать оригинал"
          : "Показать перевод"
        : trPhase === "done" && trData?.already
          ? "Письмо уже на русском"
          : trPhase === "error"
            ? "Повторить перевод"
            : "Перевести письмо";

  const barProvider = trData ? translateServiceLabel(trData.provider) : "";
  const barLanguage = trData ? languageName(trData.detected) : "";

  return (
    <>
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
              className={`icon-btn tr-btn${showTranslated ? " tr-on" : ""}`}
              onClick={openWarnOrTranslate}
              disabled={
                !detail.has_body ||
                trPhase === "translating" ||
                (trPhase === "done" && !!trData?.already)
              }
              aria-label={translateButtonLabel}
              aria-pressed={translatedReady ? showTranslated : undefined}
              title={translateButtonLabel}
            >
              {trPhase === "translating" ? (
                <Icon name="spinner" size={18} className="spin" />
              ) : (
                <Icon name="translate" size={18} />
              )}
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
          <h1
            className="reader-subject"
            title={translatedSubject ? `Оригинал: ${originalSubject}` : undefined}
          >
            {displaySubject}
          </h1>

          <div className="sender-block">
            <span className="sender-avatar" aria-hidden="true">
              <SenderAvatar email={s.from.email} name={senderName} size={24} />
            </span>
            <div className="sender-main">
              <div className="sender-line">
                <span className="sender-name">{senderName}</span>
                <span className="sender-email" title={s.from.email}>
                  &lt;{s.from.email}&gt;
                </span>
                <time className="sender-date" dateTime={s.date} title={fullDate}>
                  <span className="sender-date-full">{fullDate}</span>
                  <span className="sender-date-short">{compactDate}</span>
                </time>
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
          </div>

          {trPhase === "translating" && (
            <div className="tr-bar is-busy" role="status" aria-live="polite">
              <Icon name="spinner" size={15} className="spin" />
              <span className="tr-bar-text">Перевод…</span>
            </div>
          )}

          {trPhase === "error" && trError && (
            <div className="tr-bar is-error" role="alert">
              <Icon name="alert" size={15} />
              <span className="tr-bar-text">{trError}</span>
              <div className="tr-bar-actions">
                <button type="button" className="btn ghost tr-bar-btn" onClick={retryTranslate}>
                  Повторить
                </button>
                <button
                  type="button"
                  className="icon-btn tr-bar-x"
                  onClick={() => {
                    setTrPhase("idle");
                    setTrError(null);
                  }}
                  aria-label="Скрыть ошибку перевода"
                  title="Скрыть"
                >
                  <Icon name="x" size={14} />
                </button>
              </div>
            </div>
          )}

          {trPhase === "done" && trData?.already && (
            <div className="tr-bar is-done is-already" role="status" aria-live="polite">
              <Icon name="check" size={15} />
              <span className="tr-bar-text">Письмо уже на русском</span>
              <div className="tr-bar-actions">
                <button
                  type="button"
                  className="icon-btn tr-bar-x"
                  onClick={() => {
                    setTrPhase("idle");
                    setTrData(null);
                    if (messageId != null) translationCache.delete(messageId);
                  }}
                  aria-label="Скрыть сообщение о переводе"
                  title="Скрыть"
                >
                  <Icon name="x" size={14} />
                </button>
              </div>
            </div>
          )}

          {translatedReady && trData && (
            <div className="tr-bar is-done" role="status" aria-live="polite">
              <Icon name="check" size={15} />
              <span className="tr-bar-text">
                Переведено
                {barLanguage ? ` · ${barLanguage} → русский` : ""} · {barProvider}
              </span>
              <div className="tr-toggle" role="group" aria-label="Язык письма">
                <button
                  type="button"
                  className={trView === "original" ? "active" : ""}
                  onClick={() => setTrView("original")}
                  aria-pressed={trView === "original"}
                >
                  Оригинал
                </button>
                <button
                  type="button"
                  className={trView === "translated" ? "active" : ""}
                  onClick={() => setTrView("translated")}
                  aria-pressed={trView === "translated"}
                >
                  Перевод
                </button>
              </div>
            </div>
          )}

          <div className="mail-body">
            {showTranslated && trData ? (
              hasHtml && trData.html ? (
                <EmailFrame
                  key={detail.summary.id}
                  html={trData.html}
                  messageId={detail.summary.id}
                  onExternalLink={onExternalLink}
                />
              ) : (
                <>
                  {hasHtml && (
                    <div className="tr-note">
                      <Icon name="info" size={14} />
                      <span>Письмо переведено как текст; вёрстка — в режиме «Оригинал».</span>
                    </div>
                  )}
                  <div className="mail-text" lang="ru">
                    <LinkifiedText text={trData.body} onLink={onExternalLink} />
                  </div>
                </>
              )
            ) : detail.has_body ? (
              hasHtml ? (
                <EmailFrame
                  key={detail.summary.id}
                  html={detail.body_html ?? ""}
                  messageId={detail.summary.id}
                  onExternalLink={onExternalLink}
                />
              ) : (
                <div className="mail-text">
                  <LinkifiedText text={detail.body_text} onLink={onExternalLink} />
                </div>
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
                  <div
                    className="attachment-chip"
                    key={file.id}
                    title={`${file.filename} · ${file.mime}`}
                  >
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

      {trWarnOpen && (
        <div
          className="modal-backdrop tr-warn-backdrop"
          role="presentation"
          onClick={(event) => {
            if (event.target === event.currentTarget) setTrWarnOpen(false);
          }}
        >
          <section
            className="tr-warn glass"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="tr-warn-title"
            aria-describedby="tr-warn-text"
          >
            <div className="tr-warn-head">
              <span className="tr-warn-icon" aria-hidden="true">
                <Icon name="translate" size={18} />
              </span>
              <h2 id="tr-warn-title">Перевести письмо?</h2>
            </div>
            <p id="tr-warn-text" className="tr-warn-text">
              Тема и текст письма будут отправлены во внешний сервис перевода —{" "}
              {translateProviderShort(translateProvider)}. Не переводите письма с паролями,
              кодами и личными данными, если не доверяете сервису.
            </p>
            <label className="tr-warn-check">
              <input
                type="checkbox"
                checked={trDontWarn}
                onChange={(event) => setTrDontWarn(event.target.checked)}
              />
              <span>Больше не предупреждать</span>
            </label>
            <div className="tr-warn-actions">
              <button
                ref={warnCancelRef}
                type="button"
                className="btn ghost"
                onClick={() => setTrWarnOpen(false)}
              >
                Отмена
              </button>
              <button type="button" className="btn primary" onClick={confirmWarn}>
                <Icon name="translate" size={15} />
                <span>Перевести</span>
              </button>
            </div>
          </section>
        </div>
      )}
    </>
  );
}

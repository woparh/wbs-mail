import { useEffect, useRef } from "react";
import type { UpdateInfo, UpdateProgress } from "../types";
import { WHATS_NEW } from "../whatsNew";
import { Icon } from "../icons";

const CONFETTI_COLORS = ["#a78bfa", "#22d3ee", "#f472b6", "#34d399", "#fbbf24", "#60a5fa"];

function cleanNoteLine(line: string): string {
  return line
    .replace(/\[([^\]]+)\]\((https?:[^)]+)\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/__([^_]+)__/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/<[^>]+>/g, "")
    .trim();
}

function parseReleaseNotes(raw: string | null | undefined): string[] {
  if (!raw) return [];
  const items: string[] = [];
  for (const line of raw.replace(/\r/g, "").split("\n")) {
    const s = line.trim();
    if (!s) continue;
    if (/^#{1,6}\s/.test(s)) {
      const heading = cleanNoteLine(s.replace(/^#{1,6}\s+/, ""));
      if (heading && !/что нового|what.?s new/i.test(heading)) items.push(heading);
      continue;
    }
    if (/^[-*•]\s+/.test(s) || /^\d+[.)]\s+/.test(s)) {
      const text = cleanNoteLine(s.replace(/^[-*•]\s+/, "").replace(/^\d+[.)]\s+/, ""));
      if (text) items.push(text);
    }
  }
  if (items.length === 0 && raw.trim()) {
    const paragraphs = raw
      .split(/\n{2,}/)
      .map(cleanNoteLine)
      .filter(Boolean);
    items.push(...paragraphs);
  }
  return items.slice(0, 8);
}

function formatMegabytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} МБ`;
  return `${Math.max(0, Math.round(bytes / 1024))} КБ`;
}

interface UpdateDialogProps {
  info: UpdateInfo;
  progress: UpdateProgress | null;
  installing: boolean;
  error: string | null;
  onInstall: () => void;
  onClose: () => void;
}

/** Dialog shown when GitHub Releases announces a newer signed Windows build. */
export function UpdateDialog({
  info,
  progress,
  installing,
  error,
  onInstall,
  onClose,
}: UpdateDialogProps) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const items = parseReleaseNotes(info.notes);
  const downloading = installing || progress !== null;
  const pct =
    progress?.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;
  const phase = progress?.phase === "installing" ? "installing" : downloading ? "downloading" : "idle";

  useEffect(() => {
    closeRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !installing) onClose();
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      if (!installing) onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [installing, onClose]);

  return (
    <div
      className="upd-back"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !installing) onClose();
      }}
    >
      <div
        className={`upd-dlg after-dlg panel ${phase === "installing" ? "is-installing" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={`Доступно обновление ${info.version ?? ""}`}
      >
        <button
          ref={closeRef}
          type="button"
          className="icon-btn upd-x"
          onClick={onClose}
          disabled={installing}
          aria-label="Закрыть окно обновления"
          title="Позже"
        >
          <Icon name="x" size={17} />
        </button>
        <div className="after-head">
          <span className="after-ico upd-ico" aria-hidden="true">
            <Icon name={phase === "installing" ? "refresh" : "download"} size={25} className={phase === "installing" ? "spin" : undefined} />
          </span>
          <small className="after-kicker">WBS Mail · обновление с GitHub</small>
          <h2>Доступна версия {info.version}</h2>
          <p className="after-sub">
            Сейчас установлена {info.current_version}. Обновление подписано и установится поверх
            текущей версии — письма, ящики и настройки сохранятся.
          </p>
        </div>

        {items.length > 0 && (
          <ul className="upd-list">
            {items.map((item, index) => (
              <li key={index}>
                <Icon name="check" size={14} />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        )}

        {phase === "downloading" && (
          <div className="upd-progress" role="status" aria-live="polite">
            <div className="upd-progress-row">
              <span>Скачиваем обновление…</span>
              <span>
                {pct !== null ? `${pct}%` : formatMegabytes(progress?.downloaded ?? 0)}
              </span>
            </div>
            <div className="upd-bar" aria-hidden="true">
              <span style={{ width: `${pct ?? 8}%` }} className={pct === null ? "indeterminate" : undefined} />
            </div>
          </div>
        )}
        {phase === "installing" && (
          <div className="upd-progress" role="status" aria-live="polite">
            <div className="upd-progress-row">
              <span>Устанавливаем обновление…</span>
            </div>
            <p className="upd-progress-note">
              Приложение сейчас закроется, установщик обновит WBS Mail и откроет его снова.
            </p>
          </div>
        )}
        {error && (
          <p className="upd-error" role="alert">
            <Icon name="alert" size={15} />
            <span>{error}</span>
          </p>
        )}

        <div className="upd-foot">
          <button
            type="button"
            className="btn primary"
            onClick={onInstall}
            disabled={installing}
            title="Скачать и установить обновление"
          >
            <Icon name="download" size={15} />
            <span>{installing ? "Обновляем…" : error ? "Повторить" : "Обновить"}</span>
          </button>
          <button type="button" className="btn ghost" onClick={onClose} disabled={installing}>
            Позже
          </button>
        </div>
      </div>
    </div>
  );
}

interface AfterUpdateDialogProps {
  version: string;
  onClose: () => void;
  onOpenWhatsNew: () => void;
}

/** One-time celebration after the app was updated and relaunched, like in WBS Kit. */
export function AfterUpdateDialog({ version, onClose, onOpenWhatsNew }: AfterUpdateDialogProps) {
  const primaryRef = useRef<HTMLButtonElement>(null);
  const release = WHATS_NEW.find((item) => item.version === version);
  const items = release ? release.items.slice(0, 5) : [];

  useEffect(() => {
    primaryRef.current?.focus();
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
      className="upd-back"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="upd-dlg after-dlg is-ok panel"
        role="dialog"
        aria-modal="true"
        aria-label={`WBS Mail обновлён до версии ${version}`}
      >
        <div className="after-confetti" aria-hidden="true">
          {Array.from({ length: 18 }).map((_, index) => (
            <span
              key={index}
              style={{
                left: `${(index * 37) % 100}%`,
                background: CONFETTI_COLORS[index % CONFETTI_COLORS.length],
                animationDelay: `${(index % 9) * 0.12}s`,
                animationDuration: `${2.2 + (index % 4) * 0.4}s`,
              }}
            />
          ))}
        </div>
        <div className="upd-dlg-glow" />
        <div className="after-head">
          <span className="after-ico" aria-hidden="true">
            <Icon name="check" size={26} />
          </span>
          <small className="after-kicker">Обновление установлено</small>
          <h2>WBS Mail обновлён до версии {version}</h2>
          <p className="after-sub">Готово! Вот главное из нового.</p>
        </div>
        {items.length > 0 && (
          <ul className="upd-list after-list">
            {items.map((item, index) => (
              <li key={index}>
                <Icon name="check" size={14} />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        )}
        <div className="upd-foot centered">
          <button ref={primaryRef} type="button" className="btn primary" onClick={onOpenWhatsNew}>
            <Icon name="sparkles" size={15} />
            <span>Что нового</span>
          </button>
          <button type="button" className="btn ghost" onClick={onClose}>
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
}

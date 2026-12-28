import { useEffect, useRef, useState } from "react";
import type { UpdateInfo, UpdatePhase, UpdateProgress } from "../types";
import { WHATS_NEW } from "../whatsNew";
import { isAndroid } from "../platform";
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
    if (/^[-*]\s+/.test(s) || /^\d+[.)]\s+/.test(s)) {
      const text = cleanNoteLine(s.replace(/^[-*]\s+/, "").replace(/^\d+[.)]\s+/, ""));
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
  return items;
}

function formatSize(bytes: number): { value: string; unit: "КБ" | "МБ" } {
  if (bytes >= 1024 * 1024) {
    return { value: (bytes / (1024 * 1024)).toFixed(1), unit: "МБ" };
  }
  return { value: `${Math.max(0, Math.round(bytes / 1024))}`, unit: "КБ" };
}

function formatRate(bytesPerSecond: number): { value: string; unit: "КБ/с" | "МБ/с" } {
  if (bytesPerSecond >= 1024 * 1024) {
    return { value: (bytesPerSecond / (1024 * 1024)).toFixed(1), unit: "МБ/с" };
  }
  return { value: `${Math.max(0, Math.round(bytesPerSecond / 1024))}`, unit: "КБ/с" };
}

function formatEta(seconds: number): string {
  const total = Math.max(0, Math.round(seconds || 0));
  if (total >= 3600) {
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const secs = total % 60;
    return `${hours}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

interface UpdateDialogProps {
  info: UpdateInfo;
  phase: UpdatePhase;
  progress: UpdateProgress | null;
  error: string | null;
  /** Calm status line under the ready/install actions (Android: installer or permission screen). */
  hint?: string | null;
  /** Android installs a downloaded APK through the system package installer, not an NSIS setup. */
  isAndroid?: boolean;
  onDownload: () => void;
  onInstall: () => void;
  onOpenReleasePage: () => void;
  onClose: () => void;
}

/** Update window matching WBS Kit: idle → downloading → verifying → ready → installing | error. */
export function UpdateDialog({
  info,
  phase,
  progress,
  error,
  hint,
  isAndroid = false,
  onDownload,
  onInstall,
  onOpenReleasePage,
  onClose,
}: UpdateDialogProps) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const [confirm, setConfirm] = useState(false);
  const [transfer, setTransfer] = useState<{ rate: number | null; eta: number | null }>({
    rate: null,
    eta: null,
  });
  const sampleRef = useRef<{ at: number; bytes: number } | null>(null);
  const lastTotalRef = useRef(0);

  const localEntry = WHATS_NEW.find((entry) => entry.version === String(info.version ?? ""));
  const parsed = parseReleaseNotes(info.notes);
  const rawItems = parsed.length > 0 ? parsed : (localEntry?.items ?? []);
  const items = rawItems.slice(0, 4);
  const rest = Math.max(0, rawItems.length - items.length);
  const busy = phase === "downloading" || phase === "verifying" || phase === "installing";
  const pct = progress?.total && progress.total > 0
    ? Math.max(0, Math.min(100, Math.round((progress.downloaded / progress.total) * 100)))
    : null;
  const got = progress?.downloaded ?? 0;
  const total = progress?.total ?? 0;
  const readyBytes = total > 0 ? total : lastTotalRef.current;

  useEffect(() => {
    if (progress?.total && progress.total > 0) lastTotalRef.current = progress.total;
  }, [progress?.total]);

  useEffect(() => {
    closeRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) onClose();
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      if (!busy) onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [busy, onClose]);

  useEffect(() => {
    if (phase !== "ready") setConfirm(false);
  }, [phase]);

  // Compute transfer speed and ETA from the chunk progress events (throttled to ~350 ms).
  useEffect(() => {
    if (phase !== "downloading" || !progress) {
      sampleRef.current = null;
      setTransfer({ rate: null, eta: null });
      return;
    }
    const now = performance.now();
    const previous = sampleRef.current;
    if (!previous) {
      sampleRef.current = { at: now, bytes: progress.downloaded };
      return;
    }
    const elapsed = (now - previous.at) / 1000;
    if (elapsed < 0.35) return;
    const rate = Math.max(0, (progress.downloaded - previous.bytes) / elapsed);
    sampleRef.current = { at: now, bytes: progress.downloaded };
    const remaining = progress.total && progress.total > progress.downloaded
      ? (progress.total - progress.downloaded) / Math.max(1, rate)
      : null;
    setTransfer({ rate, eta: remaining });
  }, [phase, progress]);

  return (
    <div
      className="upd-back"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !busy) onClose();
      }}
    >
      <div
        className={`upd-dlg glass ph-${phase}`}
        role="dialog"
        aria-modal="true"
        aria-label={`Вышла новая версия — ${info.version ?? ""}`}
      >
        <div className="upd-dlg-glow" aria-hidden="true" />
        <div className="upd-dlg-head">
          <span className="upd-dlg-ico" aria-hidden="true">
            <Icon name="sparkles" size={20} />
          </span>
          <div className="upd-dlg-titles">
            <small>Обновление WBS Mail</small>
            <h2>Вышла новая версия — {info.version}</h2>
            <div className="upd-dlg-vers">
              <span className="upd-ver old">
                Установлена <b>{info.current_version}</b>
              </span>
              <Icon name="chevron-right" size={13} />
              <span className="upd-ver new">
                Доступна <b>{info.version}</b>
              </span>
              {info.date && <span className="upd-ver-date">· {info.date}</span>}
            </div>
          </div>
          {!busy && (
            <button
              ref={closeRef}
              type="button"
              className="upd-dlg-x"
              onClick={onClose}
              aria-label="Закрыть окно обновления"
              title="Позже"
            >
              <Icon name="x" size={16} />
            </button>
          )}
        </div>

        <div className="upd-dlg-body">
          <h3>
            <Icon name="sparkles" size={14} /> Что нового в {info.version}
          </h3>
          {items.length > 0 ? (
            <ul className="upd-dlg-list">
              {items.map((item, index) => (
                <li key={index}>
                  <Icon name="check" size={14} />
                  <span>{item}</span>
                </li>
              ))}
            </ul>
          ) : (
            <div className="upd-dlg-empty">
              Описание изменений появится на странице релиза.
            </div>
          )}
          {rest > 0 && (
            <div className="upd-dlg-more">
              и ещё {rest} —{" "}
              <button type="button" className="upd-link" onClick={onOpenReleasePage}>
                Страница релиза
              </button>
            </div>
          )}

          {phase === "idle" && (
            <div className="upd-stage">
              <div className="upd-note">
                <Icon name="download" size={14} />
                <span>
                  {isAndroid
                    ? "WBS Mail скачает новый APK с GitHub, проверит его контрольную сумму и откроет системный установщик Android. Ящики, настройки и письма останутся на месте."
                    : "WBS Mail скачает подписанный установщик с GitHub, проверит подпись и сам обновит программу. Ящики, настройки и письма останутся на месте."}
                </span>
              </div>
              <div className="upd-actions">
                <button type="button" className="btn primary upd-go" onClick={onDownload}>
                  <Icon name="download" size={15} />
                  Обновить до {info.version}
                </button>
                <button type="button" className="btn ghost" onClick={onClose}>
                  Позже
                </button>
              </div>
            </div>
          )}

          {phase === "downloading" && (
            <div className="upd-stage is-dl" role="status" aria-live="polite">
              <div className="upd-stage-head">
                <span className="upd-spin" aria-hidden="true" />
                <b>Скачиваем обновление:</b>
                <span className="upd-pct">{pct !== null ? `${pct}%` : ""}</span>
              </div>
              <div className="upd-bar" aria-hidden="true">
                <div
                  className={`upd-bar-fill${pct === null ? " indeterminate" : ""}`}
                  style={pct !== null ? { width: `${pct}%` } : undefined}
                />
              </div>
              <div className="upd-stat">
                <span>
                  {total > 0
                    ? `${formatSize(got).value} ${formatSize(got).unit} / ${formatSize(total).value} ${formatSize(total).unit}`
                    : `${formatSize(got).value} ${formatSize(got).unit}`}
                </span>
                {transfer.rate !== null && transfer.rate > 0 && (
                  <span>
                    {formatRate(transfer.rate).value} {formatRate(transfer.rate).unit}
                  </span>
                )}
                {transfer.eta !== null && (
                  <span>осталось {formatEta(transfer.eta)}</span>
                )}
              </div>
            </div>
          )}

          {phase === "verifying" && (
            <div className="upd-stage" role="status" aria-live="polite">
              <div className="upd-stage-head">
                <span className="upd-spin" aria-hidden="true" />
                <b>Проверяем целостность файла:</b>
              </div>
              <div className="upd-bar indet" aria-hidden="true">
                <div className="upd-bar-fill" />
              </div>
            </div>
          )}

          {phase === "ready" && (
            <div className="upd-stage">
              <div className="upd-ready-badge">
                <Icon name="check" size={15} />
                <span>
                  Готово к установке
                  {readyBytes > 0
                    ? ` · ${formatSize(readyBytes).value} ${formatSize(readyBytes).unit}`
                    : ""}
                </span>
              </div>
              <div className="upd-actions">
                <button
                  type="button"
                  className="btn primary upd-go"
                  onClick={() => setConfirm(true)}
                >
                  <Icon name="zap" size={15} />
                  Установить
                </button>
                <button type="button" className="btn ghost" onClick={onClose}>
                  Позже
                </button>
              </div>
              {confirm && (
                <div className="upd-confirm glass">
                  <b>{isAndroid ? "Открыть системный установщик?" : "Установить обновление сейчас?"}</b>
                  <small>
                    {isAndroid
                      ? `Android покажет экран установки WBS Mail ${info.version}. Подтвердите установку — приложение заменится, данные останутся на месте. Если Google Play Protect предупредит о приложении не из Google Play, выберите «Установить всё равно»: APK подписан тем же ключом, что и прошлая версия.`
                      : `WBS Mail закроется, заменит файлы на версию ${info.version} и запустится заново. Настройки, ящики и данные останутся на месте.`}
                  </small>
                  <div className="upd-actions">
                    <button
                      type="button"
                      className="btn primary upd-go"
                      onClick={() => {
                        setConfirm(false);
                        onInstall();
                      }}
                    >
                      <Icon name="zap" size={15} />
                      {isAndroid ? "Открыть установщик" : "Установить и перезапустить"}
                    </button>
                    <button
                      type="button"
                      className="btn ghost"
                      onClick={() => setConfirm(false)}
                    >
                      Отменить
                    </button>
                  </div>
                </div>
              )}
              {hint && !confirm && (
                <div className="upd-note" role="status">
                  <Icon name="info" size={14} />
                  <span>{hint}</span>
                </div>
              )}
            </div>
          )}

          {phase === "installing" && (
            <div className="upd-stage is-inst" role="status" aria-live="polite">
              <div className="upd-stage-head">
                <span className="upd-spin big" aria-hidden="true" />
                <b>{isAndroid ? "Открываем установщик Android…" : `Устанавливаем ${info.version}…`}</b>
              </div>
              {isAndroid ? (
                <ol className="upd-inst-steps">
                  <li className="done">
                    <Icon name="check" size={13} /> Файл скачан и проверен
                  </li>
                  <li className="active">
                    <i className="upd-dot" /> Открываем системный установщик
                  </li>
                  <li>
                    <i className="upd-dot" /> Подтвердите установку в Android
                  </li>
                </ol>
              ) : (
                <ol className="upd-inst-steps">
                  <li className="done">
                    <Icon name="check" size={13} /> Останавливаем WBS Mail
                  </li>
                  <li className="active">
                    <i className="upd-dot" /> Заменяем файлы на новые
                  </li>
                  <li>
                    <i className="upd-dot" /> Запускаем WBS Mail заново
                  </li>
                </ol>
              )}
              <div className="upd-bar indet" aria-hidden="true">
                <div className="upd-bar-fill" />
              </div>
              <small className="upd-hint">
                {isAndroid
                  ? "Android попросит подтвердить установку. Если появится вопрос о разрешении — разрешите установку из WBS Mail."
                  : "Окно закроется само — программа вернётся через пару секунд уже обновлённой."}
              </small>
            </div>
          )}

          {phase === "error" && (
            <div className="upd-stage is-err">
              <div className="upd-note err" role="alert">
                <Icon name="alert" size={15} />
                <span>Не удалось выполнить обновление: {error || "неизвестная ошибка"}</span>
              </div>
              <div className="upd-actions">
                <button type="button" className="btn primary" onClick={onDownload}>
                  <Icon name="refresh" size={14} />
                  Повторить
                </button>
                <button type="button" className="btn" onClick={onOpenReleasePage}>
                  <Icon name="external-link" size={14} />
                  Страница релиза
                </button>
                <button type="button" className="btn ghost" onClick={onClose}>
                  Позже
                </button>
              </div>
            </div>
          )}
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

/** One-time celebration after the app was updated and relaunched, matching WBS Kit. */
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
        className="upd-dlg after-dlg glass is-ok"
        role="dialog"
        aria-modal="true"
        aria-label={`Обновление установлено — ${version}`}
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
        <div className="upd-dlg-glow" aria-hidden="true" />
        <div className="after-head">
          <span className="after-ico" aria-hidden="true">
            <Icon name="check" size={26} />
          </span>
          <h2>Обновление установлено — {version}</h2>
          <small>
            {isAndroid
              ? "WBS Mail скачал обновление, а установщик Android поставил новую версию."
              : "WBS Mail сам скачал и поставил новую версию."}
          </small>
        </div>
        {items.length > 0 && (
          <ul className="upd-dlg-list after-list">
            {items.map((item, index) => (
              <li key={index}>
                <Icon name="check" size={14} />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        )}
        <div className="upd-dlg-foot centered">
          <button ref={primaryRef} type="button" className="btn primary" onClick={onOpenWhatsNew}>
            <Icon name="sparkles" size={15} />
            Что нового
          </button>
          <button type="button" className="btn ghost" onClick={onClose}>
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
}

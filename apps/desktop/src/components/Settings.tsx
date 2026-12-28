import { useEffect, useRef, useState } from "react";
import { api, errorText } from "../api";
import { formatRelative, initials, plural, providerLabel } from "../format";
import { Icon, LogoMark, type IconName } from "../icons";
import { ACCENTS, type ThemeMode } from "../themes";
import { LEGAL_DOCS, LEGAL_ORDER, type LegalDocId } from "../legal";
import { LegalDialog } from "./LegalDialog";
import type { AccountOverview, Bootstrap } from "../types";
import {
  isAndroid,
  openAndroidNotificationSettings,
  type NotificationPermissionState,
} from "../platform";

export type SettingsTab =
  | "accounts"
  | "appearance"
  | "notifications"
  | "startup"
  | "about";

interface SettingsProps {
  version: string;
  theme: ThemeMode;
  accent: string;
  onThemeChange: (theme: ThemeMode) => void;
  onAccentChange: (accent: string) => void;
  notifPermission: NotificationPermissionState | "unsupported";
  onFixNotifications: () => void;
  onClose: () => void;
  onNotify: (kind: "ok" | "err" | "info", text: string) => void;
  initialTab?: SettingsTab;
  accounts: AccountOverview[];
  realSupported: boolean;
  supportNote: string | null;
  onConnect: () => void;
  /** Removes a real mailbox and returns the fresh bootstrap (or rejects with a Russian error). */
  onRemoveAccount: (accountId: string) => Promise<Bootstrap>;
  onOpenGithub: () => void;
  onOpenReleases: () => void;
  onCheckUpdates: () => void;
  checkingUpdate: boolean;
}

const TABS: Array<{ id: SettingsTab; label: string; icon: IconName }> = [
  { id: "accounts", label: "Почта", icon: "mail" },
  { id: "appearance", label: "Оформление", icon: "palette" },
  { id: "notifications", label: "Уведомления", icon: "bell" },
  { id: "startup", label: "Запуск", icon: "rocket" },
  { id: "about", label: "О программе", icon: "info" },
];

const LEGAL_ICONS: Record<LegalDocId, IconName> = {
  privacy: "shield",
  terms: "file",
  license: "check",
  "third-party": "layers",
};

function permissionLabel(state: NotificationPermissionState | "unsupported"): string {
  if (isAndroid) {
    if (state === "granted") return "Включены";
    if (state === "prompt") return "Ещё не запрашивались";
    return "Выключены";
  }
  return "Системные уведомления Windows";
}

export function Settings({
  version,
  theme,
  accent,
  onThemeChange,
  onAccentChange,
  notifPermission,
  onFixNotifications,
  onClose,
  onNotify,
  initialTab = "appearance",
  accounts,
  realSupported,
  supportNote,
  onConnect,
  onRemoveAccount,
  onOpenGithub,
  onOpenReleases,
  onCheckUpdates,
  checkingUpdate,
}: SettingsProps) {
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [legalDoc, setLegalDoc] = useState<LegalDocId | null>(null);
  const legalDocRef = useRef<LegalDocId | null>(legalDoc);
  legalDocRef.current = legalDoc;
  const [autostart, setAutostart] = useState<{
    supported: boolean;
    enabled: boolean;
    command: string | null;
  } | null>(null);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const [autostartError, setAutostartError] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [removeError, setRemoveError] = useState<{ accountId: string; message: string } | null>(
    null,
  );
  const realAccounts = accounts;

  useEffect(() => {
    if (
      confirmDeleteId &&
      !accounts.some((overview) => overview.account.id === confirmDeleteId)
    ) {
      setConfirmDeleteId(null);
    }
  }, [accounts, confirmDeleteId]);

  const removeAccount = async (overview: AccountOverview) => {
    const account = overview.account;
    if (removingId) return;
    setRemovingId(account.id);
    setRemoveError(null);
    try {
      await onRemoveAccount(account.id);
      setConfirmDeleteId(null);
      onNotify("ok", `Ящик ${account.email} удалён`);
    } catch (error) {
      setRemoveError({ accountId: account.id, message: errorText(error) });
    } finally {
      setRemovingId(null);
    }
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // The legal reader on top handles its own Escape; close only the settings window.
      if (event.key === "Escape" && !legalDocRef.current) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    if (isAndroid) return;
    let disposed = false;
    api
      .getAutostart()
      .then((state) => {
        if (!disposed) setAutostart(state);
      })
      .catch((error) => {
        if (!disposed) setAutostartError(errorText(error));
      });
    return () => {
      disposed = true;
    };
  }, []);

  const toggleAutostart = async () => {
    if (!autostart || !autostart.supported || autostartBusy) return;
    setAutostartBusy(true);
    setAutostartError(null);
    try {
      const next = await api.setAutostart(!autostart.enabled);
      setAutostart(next);
      onNotify(
        "ok",
        next.enabled
          ? "WBS Mail будет запускаться при входе в Windows"
          : "Автозапуск WBS Mail отключён",
      );
    } catch (error) {
      const message = errorText(error);
      setAutostartError(message);
      onNotify("err", message);
    } finally {
      setAutostartBusy(false);
    }
  };

  const openNotificationPrefs = async () => {
    if (isAndroid) {
      if (notifPermission === "prompt") onFixNotifications();
      else openAndroidNotificationSettings();
      return;
    }
    try {
      await api.openNotificationSettings();
    } catch (error) {
      onNotify("err", errorText(error));
    }
  };

  const permissionOn =
    notifPermission === "granted" || (!isAndroid && notifPermission === "unsupported");

  return (
    <div
      className="modal-backdrop settings-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="settings panel" role="dialog" aria-modal="true" aria-label="Настройки">
        <div className="settings-head">
          <div className="compose-title">
            <span className="compose-icon">
              <Icon name="settings" size={17} />
            </span>
            <div>
              <h2>Настройки</h2>
              <p className="settings-sub">WBS Mail · версия {version}</p>
            </div>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            aria-label="Закрыть настройки"
            title="Закрыть"
          >
            <Icon name="x" size={18} />
          </button>
        </div>

        <div className="settings-body">
          <div className="settings-tabs" role="tablist" aria-label="Разделы настроек">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                role="tab"
                aria-selected={tab === item.id}
                className={`settings-tab ${tab === item.id ? "active" : ""}`}
                onClick={() => setTab(item.id)}
              >
                <Icon name={item.icon} size={17} />
                <span>{item.label}</span>
              </button>
            ))}
          </div>

          <div className="settings-content" role="tabpanel">
            {tab === "accounts" && (
              <section className="settings-pane accounts-pane">
                {!realSupported ? (
                  <div className="accounts-empty panel-inset">
                    <span className="accounts-empty-icon">
                      <Icon name="shield" size={25} />
                    </span>
                    <h3>Подключение ящиков пока недоступно</h3>
                    <p>
                      {supportNote ??
                        "На этой платформе нет системного хранилища секретов для почтовых паролей и токенов."}
                    </p>
                    <p className="accounts-empty-sub">
                      Новые версии с поддержкой почтовых ящиков выходят в GitHub Releases.
                    </p>
                  </div>
                ) : realAccounts.length === 0 ? (
                  <>
                    <div className="accounts-empty panel-inset">
                      <span className="accounts-empty-icon">
                        <Icon name="mail" size={25} />
                      </span>
                      <h3>Ящики ещё не подключены</h3>
                      <p>
                        Подключите свою почту — её письма появятся в единой ленте, а поиск и чтение
                        будут работать даже без сети.
                      </p>
                      <button type="button" className="btn primary" onClick={onConnect}>
                        <Icon name="plus" size={16} />
                        <span>Подключить почту</span>
                      </button>
                    </div>
                    <div className="accounts-security-note">
                      <Icon name="shield" size={16} />
                      <p>
                        <strong>Где хранятся доступы.</strong> Пароли приложений и OAuth-токены
                        лежат в Windows Credential Manager («Диспетчер учётных данных»), а не в базе
                        писем. При удалении ящика они стираются вместе с локальным кешем.
                      </p>
                    </div>
                  </>
                ) : (
                  <>
                    <div className="accounts-head">
                      <div>
                        <h3>Подключённые ящики</h3>
                        <p>
                          {realAccounts.length}{" "}
                          {plural(realAccounts.length, "ящик", "ящика", "ящиков")} подключено
                        </p>
                      </div>
                      <button type="button" className="btn primary" onClick={onConnect}>
                        <Icon name="plus" size={16} />
                        <span>Добавить ящик</span>
                      </button>
                    </div>
                    <div className="accounts-list">
                      {realAccounts.map((overview) => {
                        const account = overview.account;
                        const confirming = confirmDeleteId === account.id;
                        const removing = removingId === account.id;
                        return (
                          <article
                            key={account.id}
                            className={`accounts-card panel-inset ${confirming ? "confirming" : ""}`}
                          >
                            <div className="accounts-card-row">
                              <span
                                className="accounts-card-avatar"
                                style={{
                                  background: `color-mix(in srgb, ${account.color} 24%, transparent)`,
                                  color: account.color,
                                  borderColor: `color-mix(in srgb, ${account.color} 48%, transparent)`,
                                }}
                              >
                                {initials(account.display_name, account.email)}
                              </span>
                              <div className="accounts-card-text">
                                <strong>
                                  {account.display_name || providerLabel(account.provider)}
                                </strong>
                                <span className="accounts-card-email">{account.email}</span>
                                <div className="accounts-card-meta">
                                  <span className="accounts-chip">
                                    {providerLabel(account.provider)}
                                  </span>
                                  <span className="accounts-chip">
                                    {account.auth_kind === "oauth2"
                                      ? "Вход через браузер"
                                      : "Пароль приложения"}
                                  </span>
                                </div>
                                <span className="accounts-card-sync">
                                  {overview.total}{" "}
                                  {plural(overview.total, "письмо", "письма", "писем")} в кеше ·
                                  обновлён {formatRelative(overview.last_synced_at, new Date())}
                                </span>
                              </div>
                              <div className="accounts-card-side">
                                {overview.unread > 0 && (
                                  <span className="accounts-unread">
                                    Непрочитанных: {overview.unread}
                                  </span>
                                )}
                                {!confirming && (
                                  <button
                                    type="button"
                                    className="btn ghost accounts-delete-btn"
                                    onClick={() => {
                                      setRemoveError(null);
                                      setConfirmDeleteId(account.id);
                                    }}
                                    disabled={removingId !== null}
                                    aria-expanded={false}
                                  >
                                    <Icon name="trash" size={15} />
                                    <span>Удалить</span>
                                  </button>
                                )}
                              </div>
                            </div>

                            {confirming && (
                              <div
                                className="accounts-confirm"
                                role="alertdialog"
                                aria-label={`Удалить ящик ${account.email}`}
                              >
                                <div className="accounts-confirm-text">
                                  <strong>Удалить ящик {account.email}?</strong>
                                  <p>
                                    Письма из локального кеша, очередь отправки и сохранённый пароль
                                    будут удалены с этого компьютера. На сервере почты письма
                                    останутся.
                                  </p>
                                </div>
                                {removeError?.accountId === account.id && (
                                  <div className="connect-error" role="alert">
                                    <Icon name="alert" size={15} />
                                    <span>{removeError.message}</span>
                                  </div>
                                )}
                                <div className="accounts-confirm-actions">
                                  <button
                                    type="button"
                                    className="btn ghost"
                                    onClick={() => {
                                      setConfirmDeleteId(null);
                                      setRemoveError(null);
                                    }}
                                    disabled={removing}
                                  >
                                    Отмена
                                  </button>
                                  <button
                                    type="button"
                                    className="btn danger"
                                    onClick={() => void removeAccount(overview)}
                                    disabled={removingId !== null}
                                  >
                                    {removing ? (
                                      <Icon name="spinner" size={16} className="spin" />
                                    ) : (
                                      <Icon name="trash" size={15} />
                                    )}
                                    <span>{removing ? "Удаляем…" : "Удалить ящик"}</span>
                                  </button>
                                </div>
                              </div>
                            )}
                          </article>
                        );
                      })}
                    </div>
                    <div className="accounts-security-note">
                      <Icon name="shield" size={16} />
                      <p>
                        <strong>Где хранятся доступы.</strong> Пароли приложений и OAuth-токены
                        лежат в Windows Credential Manager («Диспетчер учётных данных»), а не в базе
                        писем. При удалении ящика они стираются вместе с локальным кешем. Письма
                        на сервере не затрагиваются.
                      </p>
                    </div>
                  </>
                )}
              </section>
            )}

            {tab === "appearance" && (
              <section className="settings-pane">
                <h3>Тема</h3>
                <div className="theme-cards">
                  <button
                    type="button"
                    className={`theme-card ${theme === "dark" ? "active" : ""}`}
                    onClick={() => onThemeChange("dark")}
                    aria-pressed={theme === "dark"}
                  >
                    <span className="theme-preview dark">
                      <Icon name="moon" size={18} />
                    </span>
                    <span>
                      <strong>Тёмная</strong>
                      <small>Глубокий синий и аметист</small>
                    </span>
                  </button>
                  <button
                    type="button"
                    className={`theme-card ${theme === "light" ? "active" : ""}`}
                    onClick={() => onThemeChange("light")}
                    aria-pressed={theme === "light"}
                  >
                    <span className="theme-preview light">
                      <Icon name="sun" size={18} />
                    </span>
                    <span>
                      <strong>Светлая</strong>
                      <small>Молочное стекло и мягкие тени</small>
                    </span>
                  </button>
                </div>

                <h3>Акцент</h3>
                <div className="settings-accents">
                  {ACCENTS.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className={`accent-card ${accent === item.id ? "active" : ""}`}
                      onClick={() => onAccentChange(item.id)}
                      aria-pressed={accent === item.id}
                    >
                      <span
                        className="accent-dot"
                        style={{
                          background: `linear-gradient(135deg, ${item.from}, ${item.via} 55%, ${item.to})`,
                        }}
                      >
                        {accent === item.id && <Icon name="check" size={13} strokeWidth={2.6} />}
                      </span>
                      <span>{item.label}</span>
                    </button>
                  ))}
                </div>

                <div className="settings-glass-note">
                  <span className="settings-glass-dot" aria-hidden="true" />
                  <p>
                    {isAndroid
                      ? "На Android интерфейс использует собственное аметистовое свечение и полупрозрачные панели."
                      : "Жидкое стекло: окно прозрачное, а размытие фона делает сама Windows. Светлая и тёмная темы меняют оттенок стекла."}
                  </p>
                </div>
              </section>
            )}

            {tab === "notifications" && (
              <section className="settings-pane">
                <h3>Уведомления о новых письмах</h3>
                <div className="setting-card">
                  <div className="setting-row">
                    <div className="setting-row-text">
                      <strong>{permissionLabel(notifPermission)}</strong>
                      <p>
                        О новых письмах сообщают только системные уведомления — фирменная карточка
                        WBS Mail. Внутри приложения баннеров нет. Нажатие на уведомление открывает
                        письмо.
                      </p>
                    </div>
                    <span className={`status-pill ${permissionOn ? "on" : "off"}`}>
                      <span className="status-dot" />
                      {permissionOn ? "Активны" : "Выключены"}
                    </span>
                  </div>
                  <div className="setting-actions">
                    <button type="button" className="btn" onClick={() => void openNotificationPrefs()}>
                      <Icon name="bell" size={15} />
                      <span>
                        {isAndroid
                          ? notifPermission === "prompt"
                            ? "Разрешить уведомления"
                            : "Настройки уведомлений"
                          : "Настройки уведомлений Windows"}
                      </span>
                    </button>
                  </div>
                </div>
                <p className="settings-note">
                  {isAndroid
                    ? "Если уведомления выключены, включите их в параметрах приложения. При отказе в разрешении система больше не показывает запрос — поможет только экран настроек."
                    : "Если карточки не появляются, проверьте в параметрах Windows, что уведомления для WBS Mail включены и не действует режим «Не беспокоить»."}
                </p>
              </section>
            )}

            {tab === "startup" && (
              <section className="settings-pane">
                <h3>Запуск приложения</h3>
                {isAndroid ? (
                  <p className="settings-note">
                    На Android автозапуск не требуется: WBS Mail запускается с рабочего стола или из
                    списка приложений. Уведомления приходят, пока приложение открыто.
                  </p>
                ) : autostartError && !autostart ? (
                  <div className="compose-error" role="alert">
                    <Icon name="alert" size={15} />
                    <span>{autostartError}</span>
                  </div>
                ) : !autostart ? (
                  <p className="splash-note">
                    <Icon name="spinner" size={16} className="spin" />
                    Проверяем автозапуск…
                  </p>
                ) : (
                  <>
                    <div className="setting-card">
                      <div className="setting-row">
                        <div className="setting-row-text">
                          <strong>Запускать WBS Mail при входе в Windows</strong>
                          <p>
                            {autostart.supported
                              ? "Добавляет WBS Mail в автозагрузку текущего пользователя. Права администратора не нужны, отключается здесь же."
                              : "Автозапуск поддерживается только в Windows."}
                          </p>
                        </div>
                        <button
                          type="button"
                          role="switch"
                          aria-checked={autostart.enabled}
                          aria-label="Запускать WBS Mail при входе в Windows"
                          className={`switch ${autostart.enabled ? "on" : ""}`}
                          disabled={!autostart.supported || autostartBusy}
                          onClick={() => void toggleAutostart()}
                        >
                          <span className="switch-thumb" />
                        </button>
                      </div>
                    </div>
                    {autostart.command && (
                      <>
                        <h3>Команда автозапуска</h3>
                        <code className="settings-code">{autostart.command}</code>
                      </>
                    )}
                    {autostartError && (
                      <div className="compose-error" role="alert">
                        <Icon name="alert" size={15} />
                        <span>{autostartError}</span>
                      </div>
                    )}
                    <p className="settings-note">
                      Запись хранится только в вашем профиле: раздел реестра
                      <code> HKCU\Software\Microsoft\Windows\CurrentVersion\Run</code>, значение
                      «WBS Mail».
                    </p>
                  </>
                )}
              </section>
            )}

            {tab === "about" && (
              <section className="settings-pane">
                <div className="about-card">
                  <LogoMark size={64} />
                  <div>
                    <h3>
                      <span className="brand-soft">WB</span>
                      <span className="brand-violet">S</span>
                      <span className="brand-soft"> Mail</span>
                    </h3>
                    <p>Версия {version}</p>
                  </div>
                </div>
                <dl className="about-facts">
                  <div>
                    <dt>Движок</dt>
                    <dd>Rust · единая лента, цепочки, поиск, вложения</dd>
                  </div>
                  <div>
                    <dt>Интерфейс</dt>
                    <dd>Tauri 2 · React 19 · жидкое стекло WBS</dd>
                  </div>
                  <div>
                    <dt>Платформа</dt>
                    <dd>{isAndroid ? "Android" : "Windows"}</dd>
                  </div>
                  <div>
                    <dt>Ящики</dt>
                    <dd>
                      {accounts.length > 0
                        ? `${accounts.length} ${plural(accounts.length, "ящик", "ящика", "ящиков")} подключено`
                        : "пока не подключены"}
                    </dd>
                  </div>
                </dl>

                <h3>Обновления и исходный код</h3>
                <div className="about-actions">
                  {isAndroid ? (
                    <button
                      type="button"
                      className="btn primary about-action-main"
                      onClick={onOpenReleases}
                    >
                      <Icon name="github" size={16} />
                      <span>Релизы для Android на GitHub</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn primary about-action-main"
                      onClick={onCheckUpdates}
                      disabled={checkingUpdate}
                    >
                      <Icon
                        name={checkingUpdate ? "spinner" : "download"}
                        size={16}
                        className={checkingUpdate ? "spin" : undefined}
                      />
                      <span>{checkingUpdate ? "Проверяем обновления…" : "Проверить обновления"}</span>
                    </button>
                  )}
                  <button type="button" className="btn ghost" onClick={onOpenGithub}>
                    <Icon name="github" size={15} />
                    <span>Открыть на GitHub</span>
                  </button>
                </div>
                <p className="settings-note">
                  {isAndroid
                    ? "На Android новая версия ставится вручную: скачайте APK со страницы релизов GitHub и установите поверх текущей версии — письма и настройки сохранятся."
                    : "WBS Mail сам проверяет GitHub Releases при запуске, скачивает подписанный установщик и ставит его поверх текущей версии. Письма, ящики и настройки сохраняются. Исходный код открыт на GitHub."}
                </p>

                <h3>Документы</h3>
                <div className="about-legal">
                  {LEGAL_ORDER.map((id) => (
                    <button
                      key={id}
                      type="button"
                      className="about-legal-item panel-inset"
                      onClick={() => setLegalDoc(id)}
                    >
                      <span className="about-legal-icon" aria-hidden="true">
                        <Icon name={LEGAL_ICONS[id]} size={17} />
                      </span>
                      <span className="about-legal-text">
                        <strong>{LEGAL_DOCS[id].title}</strong>
                        <small>{LEGAL_DOCS[id].subtitle}</small>
                      </span>
                      <Icon name="chevron-right" size={16} />
                    </button>
                  ))}
                </div>
                <p className="settings-note">© 2026 WopBlockStudio (WBS) · wopblockstudio.ru</p>
              </section>
            )}
          </div>
        </div>
      </div>
      {legalDoc && <LegalDialog docId={legalDoc} onClose={() => setLegalDoc(null)} />}
    </div>
  );
}

import { useEffect, useRef, useState, type CSSProperties } from "react";
import { api, errorText } from "../api";
import { formatRelative, plural, providerLabel } from "../format";
import { Icon, LogoMark, type IconName } from "../icons";
import { LOGO_VARIANTS, type LogoVariant } from "../logo";
import { ACCENTS, type ThemeMode } from "../themes";
import { LEGAL_DOCS, LEGAL_ORDER, type LegalDocId } from "../legal";
import { LegalDialog } from "./LegalDialog";
import { WbsGlassSettings } from "./WbsGlassSettings";
import { HubToggle, PageHead, SetGroup } from "./HubChrome";
import { ProviderLogo } from "./ProviderLogo";
import { TranslateSettings } from "./TranslateSettings";
import type { AccountOverview, TranslateProviderId, WbsGlassPrefs } from "../types";
import {
  isAndroid,
  openAndroidNotificationSettings,
  secretStoreTitle,
  type NotificationPermissionState,
} from "../platform";

export type SettingsSection =
  | "accounts"
  | "appearance"
  | "notifications"
  | "startup"
  | "documents";

interface SettingsProps {
  theme: ThemeMode;
  accent: string;
  logo: LogoVariant;
  snow: boolean;
  wbsglass: WbsGlassPrefs;
  onThemeChange: (theme: ThemeMode) => void;
  onAccentChange: (accent: string) => void;
  onLogoChange: (logo: LogoVariant) => void;
  onSnowChange: (snow: boolean) => void;
  onWbsGlassPreview: (wbsglass: WbsGlassPrefs) => void;
  onWbsGlassCommit: (wbsglass: WbsGlassPrefs) => void;
  notificationsOn: boolean;
  onNotificationsChange: (enabled: boolean) => void;
  minimizeToTray: boolean;
  onMinimizeToTrayChange: (enabled: boolean) => void;
  notifPermission: NotificationPermissionState | "unsupported";
  onFixNotifications: () => void;
  onNotify: (kind: "ok" | "err" | "info", text: string) => void;
  section: SettingsSection;
  onSectionChange: (section: SettingsSection) => void;
  accounts: AccountOverview[];
  realSupported: boolean;
  supportNote: string | null;
  onConnect: () => void;
  onRemoveAccount: (accountId: string) => Promise<unknown>;
  translateProvider: TranslateProviderId;
  onTranslateProviderChange: (provider: TranslateProviderId) => void;
  translateAuto: boolean;
  onTranslateAutoChange: (auto: boolean) => void;
  translateFolderId: string;
  onTranslateFolderChange: (folderId: string) => void;
  translateWarned: boolean;
  onTranslateWarnedChange: (warned: boolean) => void;
}

const CATS: Array<{ id: SettingsSection; label: string; icon: IconName; color: string }> = [
  { id: "accounts", label: "Почта", icon: "mail", color: "#67e8f9" },
  { id: "appearance", label: "Оформление", icon: "palette", color: "#c4b5fd" },
  { id: "notifications", label: "Уведомления", icon: "bell", color: "#6ee7b7" },
  { id: "startup", label: "Запуск", icon: "rocket", color: "#f9a8d4" },
  { id: "documents", label: "Документы", icon: "shield", color: "#fcd34d" },
];

const GROUP_HAY: Record<SettingsSection, string> = {
  accounts:
    "почта почтовые ящики подключить добавить удалить gmail яндекс vk mail outlook icloud yahoo imap пароль приложение перевод переводчик переводить язык ключ deepl google cloud yandex translate",
  appearance:
    "оформление тема тёмная светлая акцент палитра цвет логотип логотипчик конверт стекло wbsglass hyperglass снег снегопад матовость оттенок преломление насыщенность заливка прозрачность рабочий стол",
  notifications:
    "уведомления уведомление письма колокольчик windows android разрешение новые письма показывать включить выключить тумблер карточки",
  startup:
    "запуск автозапуск windows виндовс старт вход включение компьютера трей скрыть свернуть закрыть закрытие окна крестик поведение",
  documents: "документы лицензия политика конфиденциальность соглашение пользовательское mit сторонние компоненты",
};

const LEGAL_ICONS: Record<LegalDocId, IconName> = {
  privacy: "shield",
  terms: "file",
  license: "check",
  "third-party": "layers",
};

function permissionLabel(state: NotificationPermissionState | "unsupported"): string {
  if (isAndroid) {
    if (state === "granted") return "Уведомления включены";
    if (state === "prompt") return "Уведомления ещё не запрашивались";
    return "Уведомления выключены";
  }
  return "Системные уведомления Windows";
}

/** Full-page «Настройки» in the WBS Kit hub format with WBS Mail categories. */
export function Settings({
  theme,
  accent,
  logo,
  snow,
  wbsglass,
  onThemeChange,
  onAccentChange,
  onLogoChange,
  onSnowChange,
  onWbsGlassPreview,
  onWbsGlassCommit,
  notificationsOn,
  onNotificationsChange,
  minimizeToTray,
  onMinimizeToTrayChange,
  notifPermission,
  onFixNotifications,
  onNotify,
  section,
  onSectionChange,
  accounts,
  realSupported,
  supportNote,
  onConnect,
  onRemoveAccount,
  translateProvider,
  onTranslateProviderChange,
  translateAuto,
  onTranslateAutoChange,
  translateFolderId,
  onTranslateFolderChange,
  translateWarned,
  onTranslateWarnedChange,
}: SettingsProps) {
  const [legalDoc, setLegalDoc] = useState<LegalDocId | null>(null);
  const [query, setQuery] = useState("");
  const activeTabRef = useRef<HTMLButtonElement>(null);

  // On phones the section rail is a horizontal scroller. When «Настройки» opens on a section
  // remembered from the previous visit (e.g. «Документы»), pull its tab into view so the
  // active section is never hidden past the right edge.
  useEffect(() => {
    if (query) return;
    activeTabRef.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [section, query]);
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

  const q = query.trim().toLowerCase();
  const words = q.split(/[^\p{L}\p{N}]+/u).filter((word) => word.length >= 3);
  const match = (hay: string) => {
    if (!q) return true;
    const value = hay.toLowerCase();
    if (!words.length) return value.includes(q);
    return words.some((word) => value.includes(word));
  };
  const force = (id: SettingsSection) => (q ? match(GROUP_HAY[id]) : undefined);

  useEffect(() => {
    if (
      confirmDeleteId &&
      !accounts.some((overview) => overview.account.id === confirmDeleteId)
    ) {
      setConfirmDeleteId(null);
    }
  }, [accounts, confirmDeleteId]);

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

  const toggleAutostart = async (nextEnabled: boolean) => {
    if (!autostart || !autostart.supported || autostartBusy) return;
    setAutostartBusy(true);
    setAutostartError(null);
    try {
      const next = await api.setAutostart(nextEnabled);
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
    <div className="page page--settings">
      <PageHead title="Настройки" sub="Всё сохраняется сразу." />

      <div className="set-layout">
        <nav className={`set-nav glass${q ? " off" : ""}`} aria-label="Разделы настроек">
          {CATS.filter((item) => !isAndroid || item.id !== "startup").map((item) => {
            const active = !q && section === item.id;
            return (
              <button
                key={item.id}
                ref={active ? activeTabRef : undefined}
                type="button"
                className={`set-nav-item${active ? " active" : ""}`}
                disabled={!!q}
                tabIndex={q ? -1 : 0}
                aria-current={active ? "page" : undefined}
                onClick={() => {
                  if (!q) onSectionChange(item.id);
                }}
              >
                <span className="set-nav-ico" style={{ color: item.color }}>
                  <Icon name={item.icon} size={16} />
                </span>
                <span className="set-nav-txt">{item.label}</span>
              </button>
            );
          })}
        </nav>

        <div className="set-main">
          <div className="set-search">
            <input
              className="field"
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Поиск по настройкам"
              aria-label="Поиск по настройкам"
              spellCheck={false}
            />
            {query && (
              <button type="button" className="btn sm ghost" onClick={() => setQuery("")}>
                Очистить
              </button>
            )}
          </div>

          <div
            className={`set-cols${q ? "" : " cat-mode"}`}
            data-sec={q ? "all" : section}
          >
            <SetGroup
              id="accounts"
              icon="mail"
              color="#67e8f9"
              title="Почтовые ящики"
              sub="Подключение, список и удаление"
              focus={!q && section === "accounts"}
              forceOpen={force("accounts")}
            >
              <div className="accounts-pane hub-accounts set-full">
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
                        лежат в {secretStoreTitle}, а не в базе писем. При удалении ящика они
                        стираются вместе с локальным кешем.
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
                                style={{ "--pcolor": account.color } as CSSProperties}
                                aria-hidden="true"
                              >
                                <ProviderLogo provider={account.provider} size={22} />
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
                                    будут удалены с этого устройства. На сервере почты письма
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
                        лежат в {secretStoreTitle}, а не в базе писем. При удалении ящика они
                        стираются вместе с локальным кешем. Письма на сервере не затрагиваются.
                      </p>
                    </div>
                  </>
                )}
                <TranslateSettings
                  provider={translateProvider}
                  onProviderChange={onTranslateProviderChange}
                  auto={translateAuto}
                  onAutoChange={onTranslateAutoChange}
                  folderId={translateFolderId}
                  onFolderChange={onTranslateFolderChange}
                  warned={translateWarned}
                  onWarnedChange={onTranslateWarnedChange}
                  onNotify={onNotify}
                />
              </div>
            </SetGroup>

            <SetGroup
              id="appearance"
              icon="palette"
              color="#c4b5fd"
              title="Оформление"
              sub={`${isAndroid ? "Тема, акцент и логотип" : "Тема, акцент, логотип, снег и стекло"}${accent ? ` · палитра «${ACCENTS.find((item) => item.id === accent)?.label ?? accent}»` : ""}`}
              focus={!q && section === "appearance"}
              forceOpen={force("appearance")}
            >
              <div className="set-col set-full">
                <span className="label">Тема</span>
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
                      <small>Глубокий синий и мягкое стекло</small>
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
              </div>

              <div className="set-col set-full">
                <span className="label">Акцент</span>
                <div className="pal-grid" role="radiogroup" aria-label="Акцент">
                  {ACCENTS.map((item) => {
                    const on = accent === item.id;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="radio"
                        aria-checked={on}
                        className={`pal-card${on ? " active" : ""}`}
                        onClick={() => onAccentChange(item.id)}
                      >
                        <span
                          className="pal-sw"
                          style={{
                            background: `linear-gradient(135deg, ${item.from} 0%, ${item.via} 48%, ${item.to} 100%)`,
                          }}
                          aria-hidden="true"
                        />
                        <span className="pal-name">{item.label}</span>
                        {on && (
                          <span className="pal-check" aria-hidden="true">
                            <Icon name="check" size={11} strokeWidth={3} />
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="set-col set-full">
                <span className="label">{isAndroid ? "Логотип в приложении" : "Логотип"}</span>
                <div className="logo-cards" role="radiogroup" aria-label="Выбор логотипа WBS Mail">
                  {LOGO_VARIANTS.map((item) => {
                    const on = logo === item.id;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="radio"
                        aria-checked={on}
                        className={`logo-card ${on ? "active" : ""}`}
                        onClick={() => onLogoChange(item.id)}
                        title={item.hint}
                      >
                        <span className="logo-card-preview">
                          <LogoMark size={54} variant={item.id} />
                        </span>
                        <span className="logo-card-text">
                          <strong>{item.label}</strong>
                          <small>{item.hint}</small>
                        </span>
                        {on && (
                          <span className="logo-card-check" aria-hidden="true">
                            <Icon name="check" size={11} strokeWidth={2.6} />
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Snow and live WBSGlass blur are desktop-only: Android turns backdrop
                  filters off and keeps its own opaque aurora, so these controls are hidden
                  there instead of offering settings that do nothing. */}
              {!isAndroid && (
                <>
                  <div className="set-row set-full">
                    <div className="txt">
                      <b>Снег на фоне</b>
                      <small>
                        Мягкий падающий снег поверх фоновой авроры. Включён по умолчанию,
                        отключается здесь же.
                      </small>
                    </div>
                    <HubToggle
                      on={snow}
                      onChange={(next) => {
                        onSnowChange(next);
                        onNotify("ok", next ? "Снег включён" : "Снег выключен");
                      }}
                      label="Снег на фоне"
                    />
                  </div>

                  <WbsGlassSettings
                    value={wbsglass}
                    onPreview={onWbsGlassPreview}
                    onCommit={(next) => {
                      onWbsGlassCommit(next);
                      onNotify("ok", "Параметры WBSGlass сохранены");
                    }}
                  />

                  <div className="settings-glass-note set-full">
                    <span className="settings-glass-dot" aria-hidden="true" />
                    <p>
                      Жидкое стекло: окно прозрачное, а размытие фона делает сама Windows. Когда
                      WBSGlass включён, нативный Acrylic снимается и за панелями виден рабочий стол.
                      Светлая и тёмная темы меняют оттенок стекла. Акцент, тема и логотип
                      сохраняются между запусками.
                    </p>
                  </div>
                </>
              )}
            </SetGroup>

            <SetGroup
              id="notifications"
              icon="bell"
              color="#6ee7b7"
              title="Уведомления"
              sub="О новых письмах — системными карточками"
              focus={!q && section === "notifications"}
              forceOpen={force("notifications")}
            >
              <div className="set-row">
                <div className="txt">
                  <b>Показывать уведомления о новых письмах</b>
                  <small>
                    Когда выключено, WBS Mail не показывает системные карточки о новых письмах.
                    Разрешение Windows и Android при этом не меняется.
                  </small>
                </div>
                <HubToggle
                  on={notificationsOn}
                  onChange={(next) => {
                    onNotificationsChange(next);
                    onNotify(
                      "ok",
                      next
                        ? "Уведомления о новых письмах включены"
                        : "Уведомления о новых письмах выключены",
                    );
                  }}
                  label="Показывать уведомления о новых письмах"
                />
              </div>
              <div className="set-row">
                <div className="txt">
                  <b>{permissionLabel(notifPermission)}</b>
                  <small>
                    О новых письмах сообщают только системные уведомления — фирменная карточка
                    WBS Mail. Внутри приложения баннеров нет. Нажатие на уведомление открывает
                    письмо.
                  </small>
                </div>
                <span className={`status-pill ${permissionOn ? "on" : "off"}`}>
                  <i />
                  {permissionOn ? "Активны" : "Выключены"}
                </span>
              </div>
              <div className="set-col">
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
              <div className="hint set-full">
                {isAndroid
                  ? "Если уведомления выключены, включите их в параметрах приложения. При отказе в разрешении система больше не показывает запрос — поможет только экран настроек."
                  : "Если карточки не появляются, проверьте в параметрах Windows, что уведомления для WBS Mail включены и не действует режим «Не беспокоить»."}
              </div>
            </SetGroup>

            {!isAndroid && (
            <SetGroup
              id="startup"
              icon="rocket"
              color="#f9a8d4"
              title="Запуск"
              sub="Автозапуск с Windows, трей и закрытие окна"
              focus={!q && section === "startup"}
              forceOpen={force("startup")}
            >
              {isAndroid ? (
                <div className="hint set-full">
                  На Android автозапуск не требуется: WBS Mail запускается с рабочего стола или из
                  списка приложений. Уведомления приходят, пока приложение открыто.
                </div>
              ) : autostartError && !autostart ? (
                <div className="compose-error set-full" role="alert">
                  <Icon name="alert" size={15} />
                  <span>{autostartError}</span>
                </div>
              ) : !autostart ? (
                <p className="splash-note set-full">
                  <Icon name="spinner" size={16} className="spin" />
                  Проверяем автозапуск…
                </p>
              ) : (
                <>
                  <div className="set-row">
                    <div className="txt">
                      <b>Запускать WBS Mail при входе в Windows</b>
                      <small>
                        {autostart.supported
                          ? "Добавляет WBS Mail в автозагрузку текущего пользователя. При входе в Windows программа запускается без окна — ждёт в трее. Права администратора не нужны, отключается здесь же."
                          : "Автозапуск поддерживается только в Windows."}
                      </small>
                    </div>
                    <HubToggle
                      on={autostart.enabled}
                      onChange={(next) => void toggleAutostart(next)}
                      disabled={!autostart.supported || autostartBusy}
                      label="Запускать WBS Mail при входе в Windows"
                    />
                  </div>
                  {autostart.command && (
                    <div className="set-col set-full">
                      <span className="label">Команда автозапуска</span>
                      <code className="settings-code">{autostart.command}</code>
                    </div>
                  )}
                  {autostartError && (
                    <div className="compose-error set-full" role="alert">
                      <Icon name="alert" size={15} />
                      <span>{autostartError}</span>
                    </div>
                  )}
                  <div className="hint set-full">
                    Запись хранится только в вашем профиле: раздел реестра{" "}
                    <code>HKCU\Software\Microsoft\Windows\CurrentVersion\Run</code>, значение «WBS
                    Mail».
                  </div>
                </>
              )}
              {!isAndroid && (
                <>
                  <div className="set-row">
                    <div className="txt">
                      <b>Скрывать в трей при закрытии</b>
                      <small>
                        Крестик окна не завершает WBS Mail: программа остаётся в системном трее и
                        продолжает следить за почтой. Полностью закрыть — «Выйти» в меню иконки в
                        трее или снятие задачи в Диспетчере задач.
                      </small>
                    </div>
                    <HubToggle
                      on={minimizeToTray}
                      onChange={(next) => {
                        onMinimizeToTrayChange(next);
                        onNotify(
                          "ok",
                          next
                            ? "Закрытие окна будет скрывать WBS Mail в трей"
                            : "Закрытие окна будет закрывать WBS Mail",
                        );
                      }}
                      label="Скрывать в трей при закрытии"
                    />
                  </div>
                  <div className="hint set-full">
                    В трее: левый клик по иконке открывает окно, правый — меню «Открыть WBS Mail» и
                    «Выйти». Иконка трея повторяет выбранный логотип.
                  </div>
                </>
              )}
            </SetGroup>
            )}

            <SetGroup
              id="documents"
              icon="shield"
              color="#fcd34d"
              title="Документы"
              sub="Лицензия, политика и соглашение"
              focus={!q && section === "documents"}
              forceOpen={force("documents")}
            >
              <div className="hub-docs set-full">
                {LEGAL_ORDER.map((id) => (
                  <button
                    key={id}
                    type="button"
                    className="hub-doc"
                    onClick={() => setLegalDoc(id)}
                  >
                    <span className="hub-doc-ico" aria-hidden="true">
                      <Icon name={LEGAL_ICONS[id]} size={16} />
                    </span>
                    <span className="hub-doc-txt">
                      <b>{LEGAL_DOCS[id].title}</b>
                      <small>{LEGAL_DOCS[id].subtitle}</small>
                    </span>
                    <Icon name="chevron-right" size={16} />
                  </button>
                ))}
              </div>
              <div className="hint set-full">
                Документы открываются в отдельном полноэкранном окне и доступны без сети.
              </div>
            </SetGroup>
          </div>

          {q && (
            <div className="hint" style={{ marginTop: 12 }}>
              Показаны только совпадения — очистите поиск, чтобы увидеть все настройки.
            </div>
          )}
        </div>
      </div>

      {legalDoc && (
        <LegalDialog docId={legalDoc} logo={logo} onClose={() => setLegalDoc(null)} />
      )}
    </div>
  );
}

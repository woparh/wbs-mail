import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
} from "react";
import { api, errorText } from "../api";
import { Icon } from "../icons";
import { isAndroid, secretStoreLabel } from "../platform";
import type {
  AuthKind,
  ConnectionSecurity,
  ConnectOutcome,
  CustomServerInput,
  OAuthStart,
  ProviderKind,
  ProviderPreset,
} from "../types";

interface ConnectWizardProps {
  supported: boolean;
  supportNote: string | null;
  onClose: () => void;
  /** Called once the account is saved and the first sync has finished (or returned a warning). */
  onConnected: (outcome: ConnectOutcome) => void | Promise<void>;
}

type Step = "provider" | "auth" | "waiting" | "success";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const OAUTH_REDIRECT = "http://127.0.0.1:53682/callback";
const GMAIL_APP_PASSWORDS_URL = "https://myaccount.google.com/apppasswords";

const PROVIDER_MARKS: Record<ProviderKind, string> = {
  gmail: "G",
  yandex: "Я",
  vk_mail: "VK",
  outlook: "O",
  icloud: "iC",
  yahoo: "Y!",
  custom: "@",
};

function parsePort(value: string): number | null {
  if (!/^\d+$/.test(value.trim())) return null;
  const port = Number(value.trim());
  return Number.isInteger(port) && port >= 1 && port <= 65535 ? port : null;
}

function colorStyle(color: string): CSSProperties {
  return { "--pcolor": color } as CSSProperties;
}

/** Prefer an app password when the provider accepts it, so the wizard opens on a usable path. */
function preferredAuthMode(preset: ProviderPreset): AuthKind {
  if (preset.auth_modes.includes("app_password")) return "app_password";
  return preset.auth_modes[0] ?? "app_password";
}

/**
 * Built-in services expect an app password without separators (Google prints it as
 * `abcd efgh ijkl mnop`). Custom servers may use spaces inside passwords, so only trim there.
 */
function normalizeAppPassword(value: string, provider: ProviderKind): string {
  if (provider === "custom") return value.trim();
  return value.replace(/[\s\u200B-\u200D\u2060\uFEFF]/g, "");
}

export function ConnectWizard({
  supported,
  supportNote,
  onClose,
  onConnected,
}: ConnectWizardProps) {
  const [presets, setPresets] = useState<ProviderPreset[] | null>(null);
  const [presetsError, setPresetsError] = useState<string | null>(null);
  const [presetsAttempt, setPresetsAttempt] = useState(0);
  const [step, setStep] = useState<Step>("provider");

  const [provider, setProvider] = useState<ProviderKind>("gmail");
  const [email, setEmail] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [authMode, setAuthMode] = useState<AuthKind>("app_password");
  const [password, setPassword] = useState("");
  const [imapHost, setImapHost] = useState("");
  const [imapPort, setImapPort] = useState("993");
  const [imapSecurity, setImapSecurity] = useState<ConnectionSecurity>("tls");
  const [smtpHost, setSmtpHost] = useState("");
  const [smtpPort, setSmtpPort] = useState("587");
  const [smtpSecurity, setSmtpSecurity] = useState<ConnectionSecurity>("start_tls");

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [oauth, setOauth] = useState<OAuthStart | null>(null);
  const [browserOpened, setBrowserOpened] = useState(true);
  const [reopenError, setReopenError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<ConnectOutcome | null>(null);

  const emailRef = useRef<HTMLInputElement>(null);
  const passwordRef = useRef<HTMLInputElement>(null);
  const onConnectedRef = useRef(onConnected);
  onConnectedRef.current = onConnected;

  const preset = useMemo(
    () => presets?.find((item) => item.kind === provider) ?? null,
    [presets, provider],
  );
  const normalizedPassword = normalizeAppPassword(password, provider);
  const gmailPasswordWarning =
    provider === "gmail" &&
    authMode === "app_password" &&
    normalizedPassword.length > 0 &&
    !/^[A-Za-z]{16}$/.test(normalizedPassword);

  useEffect(() => {
    if (!supported) return;
    let disposed = false;
    setPresets(null);
    setPresetsError(null);
    api
      .listProviderPresets()
      .then((list) => {
        if (disposed) return;
        setPresets(list);
        const initial = list.find((item) => item.kind === "gmail") ?? list[0];
        if (initial) {
          setProvider(initial.kind);
          setAuthMode(preferredAuthMode(initial));
        }
      })
      .catch((loadError) => {
        if (!disposed) setPresetsError(errorText(loadError));
      });
    return () => {
      disposed = true;
    };
  }, [presetsAttempt, supported]);

  // Keep the auth mode valid when the provider changes.
  useEffect(() => {
    if (!preset) return;
    if (!preset.auth_modes.includes(authMode)) {
      setAuthMode(preferredAuthMode(preset));
    }
  }, [authMode, preset]);

  useEffect(() => {
    if (step !== "provider" || !presets) return;
    const timer = window.setTimeout(() => emailRef.current?.focus(), 50);
    return () => window.clearTimeout(timer);
  }, [presets, step]);

  useEffect(() => {
    if (step !== "auth") return;
    const timer = window.setTimeout(() => {
      if (authMode === "app_password") {
        passwordRef.current?.focus();
      }
    }, 50);
    return () => window.clearTimeout(timer);
  }, [authMode, step]);

  const chooseProvider = useCallback(
    (kind: ProviderKind) => {
      if (busy) return;
      setProvider(kind);
      setError(null);
      const next = presets?.find((item) => item.kind === kind);
      if (next && !next.auth_modes.includes(authMode)) {
        setAuthMode(preferredAuthMode(next));
      }
      emailRef.current?.focus();
    },
    [authMode, busy, presets],
  );

  const handleEmailChange = (value: string) => {
    setEmail(value);
    if (!presets) return;
    const at = value.lastIndexOf("@");
    if (at < 0) return;
    const domain = value.slice(at + 1).trim().toLowerCase().replace(/\.$/, "");
    if (!domain || !domain.includes(".")) return;
    const matched = presets.find(
      (item) => item.kind !== "custom" && item.domains.includes(domain),
    );
    const nextKind: ProviderKind = matched ? matched.kind : "custom";
    if (nextKind !== provider) chooseProvider(nextKind);
  };

  const goToAuth = (event?: FormEvent) => {
    event?.preventDefault();
    if (!preset) {
      setError("Выберите почтовый сервис из списка.");
      return;
    }
    const value = email.trim();
    if (!EMAIL_RE.test(value) || /[\s\u0000-\u001f]/.test(value)) {
      setError("Укажите корректный адрес почты, например name@example.com.");
      emailRef.current?.focus();
      return;
    }
    setError(null);
    setStep("auth");
  };

  const startOAuth = async () => {
    if (!preset || busy) return;
    if (!preset.oauth_ready) {
      setError(
        `Вход через браузер для ${preset.label} не настроен: не задан ${preset.oauth_env ?? "WBSMAIL_*_CLIENT_ID"}.`,
      );
      return;
    }
    setBusy(true);
    setError(null);
    setReopenError(null);
    try {
      const started = await api.oauthStart(provider, email.trim(), displayName.trim());
      setOauth(started);
      setBrowserOpened(started.browser_opened);
      setStep("waiting");
    } catch (startError) {
      setError(errorText(startError));
    } finally {
      setBusy(false);
    }
  };

  const connectWithPassword = async (event?: FormEvent) => {
    event?.preventDefault();
    if (!preset || busy) return;
    const trimmedEmail = email.trim();
    if (!EMAIL_RE.test(trimmedEmail)) {
      setError("Укажите корректный адрес почты.");
      setStep("provider");
      return;
    }
    const pass = normalizeAppPassword(password, provider);
    if (!pass) {
      setError(provider === "custom" ? "Введите пароль от почты." : "Введите пароль приложения.");
      passwordRef.current?.focus();
      return;
    }
    let custom: CustomServerInput | null = null;
    if (provider === "custom") {
      const imapHostValue = imapHost.trim();
      const smtpHostValue = smtpHost.trim();
      const imapPortValue = parsePort(imapPort);
      const smtpPortValue = parsePort(smtpPort);
      if (!imapHostValue) {
        setError("Укажите адрес IMAP-сервера.");
        return;
      }
      if (imapPortValue === null) {
        setError("Порт IMAP должен быть числом от 1 до 65535.");
        return;
      }
      if (!smtpHostValue) {
        setError("Укажите адрес SMTP-сервера.");
        return;
      }
      if (smtpPortValue === null) {
        setError("Порт SMTP должен быть числом от 1 до 65535.");
        return;
      }
      custom = {
        imap_host: imapHostValue,
        imap_port: imapPortValue,
        imap_security: imapSecurity,
        smtp_host: smtpHostValue,
        smtp_port: smtpPortValue,
        smtp_security: smtpSecurity,
      };
    }
    setBusy(true);
    setError(null);
    try {
      const result = await api.connectAccountPassword({
        provider,
        email: trimmedEmail,
        display_name: displayName.trim(),
        password: pass,
        custom,
      });
      setPassword("");
      setOutcome(result);
      setStep("success");
      try {
        await onConnectedRef.current(result);
      } catch {
        /* the app reports its own refresh failure via toast */
      }
    } catch (connectError) {
      setError(errorText(connectError));
    } finally {
      setBusy(false);
    }
  };

  const handleAuthSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (authMode === "oauth2") {
      void startOAuth();
    } else {
      void connectWithPassword();
    }
  };

  // OAuth: poll the background flow every second until it finishes.
  useEffect(() => {
    if (step !== "waiting" || !oauth) return;
    let disposed = false;
    let timer: number | undefined;
    const flowId = oauth.flow_id;
    const poll = async () => {
      try {
        const status = await api.oauthStatus(flowId);
        if (disposed) return;
        if (status.state === "connected" && status.outcome) {
          const result = status.outcome;
          setOauth(null);
          setOutcome(result);
          setStep("success");
          try {
            await onConnectedRef.current(result);
          } catch {
            /* the app reports its own refresh failure via toast */
          }
          return;
        }
        if (status.state === "failed") {
          setOauth(null);
          setError(status.message ?? "Не удалось войти через браузер.");
          setStep("auth");
          return;
        }
        if (status.state === "cancelled") {
          setOauth(null);
          setStep("auth");
          return;
        }
        timer = window.setTimeout(() => {
          void poll();
        }, 900);
      } catch (pollError) {
        if (disposed) return;
        setOauth(null);
        setError(errorText(pollError));
        setStep("auth");
      }
    };
    void poll();
    return () => {
      disposed = true;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [oauth, step]);

  const openGmailAppPasswords = async () => {
    setError(null);
    try {
      await api.openExternalLink(GMAIL_APP_PASSWORDS_URL);
    } catch (openError) {
      setError(errorText(openError));
    }
  };

  const reopenBrowser = async () => {
    if (!oauth) return;
    setReopenError(null);
    try {
      await api.oauthReopen(oauth.flow_id);
      setBrowserOpened(true);
    } catch (reopenFailure) {
      setReopenError(errorText(reopenFailure));
    }
  };

  const cancelWaiting = async () => {
    if (!oauth) return;
    const flowId = oauth.flow_id;
    try {
      await api.oauthCancel(flowId);
    } catch {
      /* already finished */
    }
    // If the flow managed to finish during the click, do not throw the result away.
    try {
      const status = await api.oauthStatus(flowId);
      if (status.state === "connected" && status.outcome) {
        const result = status.outcome;
        setOauth(null);
        setOutcome(result);
        setStep("success");
        try {
          await onConnectedRef.current(result);
        } catch {
          /* surfaced by the app toast */
        }
        return;
      }
    } catch {
      /* flow was cancelled and removed */
    }
    setOauth(null);
    setError(null);
    setReopenError(null);
    setStep("auth");
  };

  const requestClose = useCallback(() => {
    if (busy) return;
    if (step === "waiting" && oauth) {
      void api.oauthCancel(oauth.flow_id).catch(() => {
        /* already finished */
      });
    }
    onClose();
  }, [busy, oauth, onClose, step]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") requestClose();
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      requestClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [requestClose]);

  const subtitle =
    step === "provider"
      ? "Шаг 1 из 2 · сервис и адрес почты"
      : step === "auth"
        ? "Шаг 2 из 2 · вход и проверка подключения"
        : step === "waiting"
          ? "Вход через браузер"
          : "Готово";

  const providerStyle = colorStyle(preset?.color ?? "#8b5cf6");
  const canSubmitAuth =
    !busy && preset !== null && (authMode !== "oauth2" || preset.oauth_ready);

  return (
    <div
      className="modal-backdrop connect-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) requestClose();
      }}
    >
      <div
        className="connect panel"
        role="dialog"
        aria-modal="true"
        aria-label="Подключение почты"
      >
        <div className="connect-head">
          <div className="compose-title">
            <span className="compose-icon">
              <Icon name="mail" size={17} />
            </span>
            <div>
              <h2>Подключение почты</h2>
              <p className="settings-sub">{supported ? subtitle : "Реальные ящики"}</p>
            </div>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={requestClose}
            disabled={busy}
            aria-label="Закрыть мастер подключения"
            title="Закрыть"
          >
            <Icon name="x" size={18} />
          </button>
        </div>

        <div className="connect-body">
          {!supported ? (
            <div className="connect-unavailable">
              <span className="connect-wait-orb">
                <Icon name="shield" size={27} />
              </span>
              <h3>Подключение пока недоступно</h3>
              <p>
                {supportNote ??
                  "На этой платформе нет системного хранилища секретов для почтовых паролей, поэтому подключение ящиков пока недоступно."}
              </p>
            </div>
          ) : presetsError ? (
            <div className="connect-unavailable">
              <span className="connect-wait-orb">
                <Icon name="alert" size={27} />
              </span>
              <h3>Не удалось загрузить список сервисов</h3>
              <p>{presetsError}</p>
              <button
                type="button"
                className="btn"
                onClick={() => setPresetsAttempt((value) => value + 1)}
              >
                <Icon name="refresh" size={15} />
                <span>Повторить</span>
              </button>
            </div>
          ) : !presets || !preset ? (
            <p className="splash-note connect-loading">
              <Icon name="spinner" size={16} className="spin" />
              Загружаем почтовые сервисы…
            </p>
          ) : step === "provider" ? (
            <>
              <div>
                <h3 className="connect-section-title">Почтовый сервис</h3>
                <div className="provider-grid" role="group" aria-label="Почтовый сервис">
                  {presets.map((item) => {
                    const active = provider === item.kind;
                    return (
                      <button
                        key={item.kind}
                        type="button"
                        className={`provider-card ${active ? "active" : ""} ${
                          item.kind === "custom" ? "custom" : ""
                        }`}
                        style={colorStyle(item.color)}
                        onClick={() => chooseProvider(item.kind)}
                        aria-pressed={active}
                      >
                        <span className="provider-badge">{PROVIDER_MARKS[item.kind]}</span>
                        <span className="provider-text">
                          <span className="provider-name">{item.label}</span>
                          <span className="provider-domain">
                            {item.domains[0] ?? "IMAP + SMTP вручную"}
                          </span>
                        </span>
                        {active && (
                          <span className="provider-check" aria-hidden="true">
                            <Icon name="check" size={12} strokeWidth={2.6} />
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>

              <form id="connect-provider-form" className="connect-form" onSubmit={goToAuth}>
                <div className="connect-row">
                  <label className="connect-field">
                    <span className="connect-label">Адрес почты</span>
                    <input
                      ref={emailRef}
                      className="connect-input"
                      type="email"
                      value={email}
                      onChange={(event) => handleEmailChange(event.target.value)}
                      placeholder="name@example.com"
                      autoComplete="email"
                      inputMode="email"
                      spellCheck={false}
                      disabled={busy}
                    />
                  </label>
                  <label className="connect-field">
                    <span className="connect-label">Имя отправителя</span>
                    <input
                      className="connect-input"
                      value={displayName}
                      onChange={(event) => setDisplayName(event.target.value)}
                      placeholder="необязательно"
                      autoComplete="name"
                      disabled={busy}
                    />
                  </label>
                </div>
                <p className="connect-hint">
                  Сервис определяется по домену адреса — его можно выбрать вручную. Пароль не
                  хранится в базе писем.
                </p>
                {error && (
                  <div className="connect-error" role="alert">
                    <Icon name="alert" size={15} />
                    <span>{error}</span>
                  </div>
                )}
              </form>
            </>
          ) : step === "auth" ? (
            <>
              <div className="connect-summary">
                <span className="provider-badge" style={providerStyle}>
                  {PROVIDER_MARKS[provider]}
                </span>
                <span className="connect-summary-text">
                  <strong>{preset.label}</strong>
                  <small>
                    {email.trim()}
                    {displayName.trim() ? ` · ${displayName.trim()}` : ""}
                  </small>
                </span>
                <button
                  type="button"
                  className="btn ghost connect-change"
                  onClick={() => {
                    setError(null);
                    setStep("provider");
                  }}
                  disabled={busy}
                >
                  Изменить
                </button>
              </div>

              {(isAndroid
                ? preset.auth_modes.filter((mode) => mode === "app_password")
                : preset.auth_modes
              ).length > 1 && (
                <div className="connect-modes" role="group" aria-label="Способ входа">
                  {(isAndroid
                    ? preset.auth_modes.filter((mode) => mode === "app_password")
                    : preset.auth_modes
                  ).map((mode) => (
                    <button
                      key={mode}
                      type="button"
                      className={`connect-mode ${authMode === mode ? "active" : ""}`}
                      onClick={() => {
                        setAuthMode(mode);
                        setError(null);
                      }}
                      disabled={busy}
                      aria-pressed={authMode === mode}
                    >
                      {mode === "app_password" ? "Пароль приложения" : "Вход через браузер"}
                    </button>
                  ))}
                </div>
              )}

              <form id="connect-auth-form" className="connect-form" onSubmit={handleAuthSubmit}>
                {authMode === "app_password" ? (
                  <>
                    <label className="connect-field">
                      <span className="connect-label">
                        {provider === "custom" ? "Пароль от почты" : "Пароль приложения"}
                      </span>
                      <input
                        ref={passwordRef}
                        className="connect-input"
                        type="password"
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                        onPaste={(event) => {
                          if (provider === "custom") return;
                          const pasted = event.clipboardData.getData("text");
                          if (!pasted) return;
                          event.preventDefault();
                          setPassword(normalizeAppPassword(pasted, provider));
                        }}
                        placeholder={
                          provider === "custom"
                            ? "Пароль"
                            : provider === "gmail"
                              ? "16 букв пароля приложения (пробелы не важны)"
                              : "Пароль приложения из настроек сервиса"
                        }
                        autoComplete="off"
                        spellCheck={false}
                        disabled={busy}
                      />
                    </label>

                    {provider === "gmail" && authMode === "app_password" && !isAndroid && (
                      <div className="connect-apppasswords">
                        <button
                          type="button"
                          className="btn ghost connect-change"
                          onClick={() => void openGmailAppPasswords()}
                          disabled={busy}
                        >
                          Открыть пароли приложений Google
                        </button>
                        <span className="connect-hint">
                          Откроется страница Google, где создаётся пароль из 16 букв.
                        </span>
                      </div>
                    )}

                    {provider === "custom" && (
                      <div className="connect-custom">
                        <div className="connect-server">
                          <span className="connect-server-title">IMAP · входящая почта</span>
                          <label className="connect-field">
                            <span className="connect-label">Сервер</span>
                            <input
                              className="connect-input"
                              value={imapHost}
                              onChange={(event) => setImapHost(event.target.value)}
                              placeholder="imap.example.com"
                              autoComplete="off"
                              spellCheck={false}
                              disabled={busy}
                            />
                          </label>
                          <div className="connect-server-row">
                            <label className="connect-field">
                              <span className="connect-label">Порт</span>
                              <input
                                className="connect-input"
                                value={imapPort}
                                onChange={(event) => setImapPort(event.target.value)}
                                placeholder="993"
                                inputMode="numeric"
                                disabled={busy}
                              />
                            </label>
                            <label className="connect-field">
                              <span className="connect-label">Шифрование</span>
                              <select
                                className="connect-input"
                                value={imapSecurity}
                                onChange={(event) =>
                                  setImapSecurity(event.target.value as ConnectionSecurity)
                                }
                                disabled={busy}
                              >
                                <option value="tls">TLS</option>
                                <option value="start_tls">STARTTLS</option>
                              </select>
                            </label>
                          </div>
                        </div>

                        <div className="connect-server">
                          <span className="connect-server-title">SMTP · отправка</span>
                          <label className="connect-field">
                            <span className="connect-label">Сервер</span>
                            <input
                              className="connect-input"
                              value={smtpHost}
                              onChange={(event) => setSmtpHost(event.target.value)}
                              placeholder="smtp.example.com"
                              autoComplete="off"
                              spellCheck={false}
                              disabled={busy}
                            />
                          </label>
                          <div className="connect-server-row">
                            <label className="connect-field">
                              <span className="connect-label">Порт</span>
                              <input
                                className="connect-input"
                                value={smtpPort}
                                onChange={(event) => setSmtpPort(event.target.value)}
                                placeholder="587"
                                inputMode="numeric"
                                disabled={busy}
                              />
                            </label>
                            <label className="connect-field">
                              <span className="connect-label">Шифрование</span>
                              <select
                                className="connect-input"
                                value={smtpSecurity}
                                onChange={(event) =>
                                  setSmtpSecurity(event.target.value as ConnectionSecurity)
                                }
                                disabled={busy}
                              >
                                <option value="tls">TLS</option>
                                <option value="start_tls">STARTTLS</option>
                              </select>
                            </label>
                          </div>
                        </div>
                      </div>
                    )}

                    <div className="connect-note">
                      <Icon name="info" size={15} />
                      <p>{preset.notes_ru}</p>
                    </div>

                    {gmailPasswordWarning && (
                      <div className="connect-note warn" role="note">
                        <Icon name="alert" size={15} />
                        <p>
                          Похоже, это не пароль приложения Gmail: он состоит ровно из 16 букв,
                          которые Google показывает группами по четыре.
                        </p>
                      </div>
                    )}
                  </>
                ) : isAndroid ? (
                  <div className="connect-note warn" role="note">
                    <Icon name="alert" size={15} />
                    <p>
                      <strong>Вход через браузер на Android пока не поддерживается.</strong>{" "}
                      {preset.auth_modes.includes("app_password")
                        ? "Выберите «Пароль приложения» — вход по нему уже работает."
                        : "Для этого сервиса это единственный способ входа, поэтому на Android он пока недоступен. Подключите ящик в Windows-версии или выберите другой сервис."}
                    </p>
                  </div>
                ) : (
                  <>
                    <div className="connect-note">
                      <Icon name="shield" size={15} />
                      <p>
                        Откроется системный браузер. Разрешите WBS Mail доступ к почте — после
                        подтверждения мастер сам получит токены, сохранит их в системном хранилище
                        и синхронизирует ящик. Адрес возврата: <code>{OAUTH_REDIRECT}</code>{" "}
                        (локальный порт 53682).
                      </p>
                    </div>
                    {!preset.oauth_ready ? (
                      <div className="connect-note warn" role="note">
                        <Icon name="alert" size={15} />
                        <p>
                          <strong>Вход через браузер не настроен.</strong> Не задан{" "}
                          <code>{preset.oauth_env ?? "WBSMAIL_*_CLIENT_ID"}</code>. Зарегистрируйте
                          OAuth-приложение у провайдера и задайте переменные окружения перед
                          запуском WBS Mail.{" "}
                          {preset.auth_modes.includes("app_password")
                            ? "Пока можно войти по паролю приложения."
                            : "Для этого сервиса это единственный способ входа, поэтому сейчас он недоступен."}
                        </p>
                      </div>
                    ) : (
                      <div className="connect-note">
                        <Icon name="info" size={15} />
                        <p>
                          OAuth-приложение настроено. В окне браузера войдите в {preset.label} и
                          разрешите доступ к почте.
                        </p>
                      </div>
                    )}
                  </>
                )}

                {error && (
                  <div className="connect-error" role="alert">
                    <Icon name="alert" size={15} />
                    <span>{error}</span>
                  </div>
                )}
              </form>
            </>
          ) : step === "waiting" ? (
            <div className="connect-wait" role="status" aria-live="polite">
              <span className="connect-wait-orb">
                <Icon name="spinner" size={28} className="spin" />
              </span>
              <h3>Ожидаем подтверждение в браузере</h3>
              <p>
                Войдите в <strong>{email.trim()}</strong> и разрешите доступ. После подтверждения
                вкладка браузера покажет «Готово» — мастер завершит вход и синхронизирует ящик сам.
              </p>
              {!browserOpened && (
                <div className="connect-note warn" role="note">
                  <Icon name="alert" size={15} />
                  <p>
                    Не удалось открыть браузер автоматически. Нажмите «Открыть браузер ещё раз».
                  </p>
                </div>
              )}
              {reopenError && (
                <div className="connect-error" role="alert">
                  <Icon name="alert" size={15} />
                  <span>{reopenError}</span>
                </div>
              )}
              <p className="connect-wait-meta">
                Адрес возврата: <code>{oauth?.redirect_uri ?? OAUTH_REDIRECT}</code>
              </p>
            </div>
          ) : (
            outcome && (
              <div className="connect-success">
                <span className="connect-success-icon">
                  <Icon name="check" size={30} strokeWidth={2.2} />
                </span>
                <h3>Ящик подключён</h3>
                <p className="connect-success-mail">
                  <strong>{outcome.account.display_name}</strong> · {outcome.account.email}
                </p>
                <div className="connect-stats">
                  <div className="connect-stat">
                    <strong>{outcome.report.mailboxes_synced}</strong>
                    <span>папок синхронизировано</span>
                  </div>
                  <div className="connect-stat">
                    <strong>{outcome.report.new_messages}</strong>
                    <span>писем загружено</span>
                  </div>
                </div>
                {outcome.warning ? (
                  <div className="connect-note warn" role="note">
                    <Icon name="alert" size={15} />
                    <p>{outcome.warning}</p>
                  </div>
                ) : (
                  <p className="connect-success-sub">
                    Письма уже в единой ленте. Пароль или токены хранятся в системном хранилище{" "}
                    {secretStoreLabel}, а не в базе писем.
                  </p>
                )}
              </div>
            )
          )}
        </div>

        {supported && !presetsError && presets && preset && (
          <>
            {step === "provider" && (
              <div className="connect-foot">
                <button type="button" className="btn ghost" onClick={requestClose} disabled={busy}>
                  Отмена
                </button>
                <button type="submit" form="connect-provider-form" className="btn primary">
                  Далее
                </button>
              </div>
            )}
            {step === "auth" && (
              <div className="connect-foot">
                <button
                  type="button"
                  className="btn ghost"
                  onClick={() => {
                    setError(null);
                    setStep("provider");
                  }}
                  disabled={busy}
                >
                  Назад
                </button>
                <button
                  type="submit"
                  form="connect-auth-form"
                  className="btn primary"
                  disabled={!canSubmitAuth}
                >
                  {busy ? (
                    <Icon name="spinner" size={16} className="spin" />
                  ) : authMode === "oauth2" ? (
                    <Icon name="shield" size={15} />
                  ) : (
                    <Icon name="check" size={16} strokeWidth={2.2} />
                  )}
                  <span>
                    {busy
                      ? authMode === "oauth2"
                        ? "Открываем браузер…"
                        : "Проверяем IMAP и синхронизируем…"
                      : authMode === "oauth2"
                        ? "Войти через браузер"
                        : "Подключить и синхронизировать"}
                  </span>
                </button>
              </div>
            )}
            {step === "waiting" && (
              <div className="connect-foot">
                <button
                  type="button"
                  className="btn ghost"
                  onClick={() => void cancelWaiting()}
                >
                  Отмена
                </button>
                <button type="button" className="btn" onClick={() => void reopenBrowser()}>
                  <Icon name="refresh" size={15} />
                  <span>Открыть браузер ещё раз</span>
                </button>
              </div>
            )}
            {step === "success" && (
              <div className="connect-foot end">
                <button type="button" className="btn primary" onClick={requestClose}>
                  Готово
                </button>
              </div>
            )}
          </>
        )}

        {supported && presetsError && (
          <div className="connect-foot end">
            <button type="button" className="btn ghost" onClick={requestClose}>
              Закрыть
            </button>
          </div>
        )}

        {!supported && (
          <div className="connect-foot end">
            <button type="button" className="btn" onClick={requestClose}>
              Понятно
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

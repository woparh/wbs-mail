import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent as ReactFocusEvent,
  type FormEvent,
} from "react";
import { api, errorText } from "../api";
import { Icon } from "../icons";
import { isAndroid, openExternalUrl, secretStoreLabel } from "../platform";
import { ProviderLogo } from "./ProviderLogo";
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
const APP_PASSWORD_16_LETTERS_RE = /^[A-Za-z]{16}$/;

interface ProviderGuide {
  /** Placeholder for the app-password (or custom server password) field. */
  placeholder: string;
  /** Official page where the provider creates an app password, opened in the system browser. */
  appPasswordUrl?: string;
  appPasswordButton?: string;
  appPasswordHint?: string;
  /** Non-blocking warning when the cleaned password does not look like the provider's format. */
  passwordWarning?: (normalized: string) => string | null;
  /** Plain explanation for browser-only services that have no OAuth client configured. */
  browserOnlyUnavailable?: string;
}

const PROVIDER_GUIDES: Record<ProviderKind, ProviderGuide> = {
  gmail: {
    placeholder: "16 букв пароля приложения (пробелы не важны)",
    appPasswordUrl: "https://myaccount.google.com/apppasswords",
    appPasswordButton: "Открыть пароли приложений Google",
    appPasswordHint: "Откроется страница Google, где создаётся пароль из 16 букв.",
    passwordWarning: (value) =>
      APP_PASSWORD_16_LETTERS_RE.test(value)
        ? null
        : "Похоже, это не пароль приложения Gmail: он состоит ровно из 16 букв, которые Google показывает группами по четыре.",
  },
  yandex: {
    placeholder: "Пароль приложения из Яндекс ID",
    appPasswordUrl: "https://id.yandex.ru/security/app-passwords",
    appPasswordButton: "Открыть пароли приложений Яндекса",
    appPasswordHint: "Откроется Яндекс ID: создайте пароль для почтового клиента.",
  },
  vk_mail: {
    placeholder: "Пароль для внешнего приложения",
    appPasswordUrl: "https://account.mail.ru/user/2-step-auth/passwords/",
    appPasswordButton: "Открыть пароли для внешних приложений",
    appPasswordHint:
      "Откроется Mail.ru. Нужен привязанный телефон и доступ «Полный доступ к Почте (IMAP, SMTP)».",
  },
  outlook: {
    placeholder: "Пароль приложения",
    browserOnlyUnavailable:
      "Outlook и Microsoft 365 принимают только вход через браузер. В этой версии WBS Mail он ещё не настроен, поэтому Outlook пока нельзя подключить здесь. Выберите другой сервис или «Другую почту».",
  },
  icloud: {
    placeholder: "Пароль приложения Apple (можно с дефисами)",
    appPasswordUrl: "https://account.apple.com/",
    appPasswordButton: "Открыть Apple Account",
    appPasswordHint:
      "Войдите → «Вход и безопасность» → «Пароли приложений» → создайте пароль.",
    passwordWarning: (value) =>
      APP_PASSWORD_16_LETTERS_RE.test(value.replace(/-/g, ""))
        ? null
        : "Похоже, это не пароль приложения Apple: он состоит из 16 букв, обычно с дефисами через каждые четыре (xxxx-xxxx-xxxx-xxxx).",
  },
  yahoo: {
    placeholder: "16 букв пароля приложения",
    appPasswordUrl: "https://login.yahoo.com/account/security",
    appPasswordButton: "Открыть безопасность Yahoo",
    appPasswordHint: "Войдите → «Внешние подключения» → «Создать пароль приложения».",
    passwordWarning: (value) =>
      APP_PASSWORD_16_LETTERS_RE.test(value)
        ? null
        : "Похоже, это не пароль приложения Yahoo: обычно он состоит из 16 букв. Проверьте, что вставлен пароль приложения, а не обычный пароль.",
  },
  custom: {
    placeholder: "Пароль или пароль приложения",
  },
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

  const bodyRef = useRef<HTMLDivElement>(null);
  const emailRef = useRef<HTMLInputElement>(null);
  const passwordRef = useRef<HTMLInputElement>(null);
  const errorRef = useRef<HTMLDivElement>(null);
  const onConnectedRef = useRef(onConnected);
  onConnectedRef.current = onConnected;

  const preset = useMemo(
    () => presets?.find((item) => item.kind === provider) ?? null,
    [presets, provider],
  );
  const guide = PROVIDER_GUIDES[provider];
  // Only offer sign-in modes that actually work here: browser OAuth is unavailable on
  // Android and for services without configured OAuth client credentials.
  const availableAuthModes = useMemo(() => {
    if (!preset) return [];
    return preset.auth_modes.filter(
      (mode) => mode === "app_password" || (!isAndroid && preset.oauth_ready),
    );
  }, [preset]);
  const normalizedPassword = normalizeAppPassword(password, provider);
  const passwordWarning =
    authMode === "app_password" && normalizedPassword.length > 0
      ? (guide.passwordWarning?.(normalizedPassword) ?? null)
      : null;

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
    if (!availableAuthModes.includes(authMode)) {
      setAuthMode(availableAuthModes[0] ?? preferredAuthMode(preset));
    }
  }, [authMode, availableAuthModes, preset]);

  useEffect(() => {
    // Android: focusing the field on open pops the soft keyboard over the wizard while the
    // user is still reading the provider grid — only focus after an explicit tap.
    if (isAndroid) return;
    if (step !== "provider" || !presets) return;
    const timer = window.setTimeout(() => emailRef.current?.focus(), 50);
    return () => window.clearTimeout(timer);
  }, [presets, step]);

  useEffect(() => {
    if (isAndroid) return;
    if (step !== "auth") return;
    const timer = window.setTimeout(() => {
      if (authMode === "app_password") {
        passwordRef.current?.focus();
      }
    }, 50);
    return () => window.clearTimeout(timer);
  }, [authMode, step]);

  // The alert renders at the bottom of the scrollable wizard body; on a phone the sticky
  // footer used to hide it completely. Scroll the alert into view whenever it appears. On
  // Android the keyboard inset can arrive ~1.4 s after the tap and shrink the body again, so
  // repeat the reveal after it has settled (60 ms alone left the alert below the fold).
  useEffect(() => {
    if (!error && !reopenError) return;
    const timers = [60, 350, 900, 1600].map((delay) =>
      window.setTimeout(() => {
        errorRef.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
      }, delay),
    );
    return () => timers.forEach((timer) => window.clearTimeout(timer));
  }, [error, reopenError, step]);

  // A new step starts at the top of the wizard body: otherwise the previous scroll position
  // (or the browser scrolling to a control that just got focus) left the account summary and
  // the «Изменить» button under the sticky header.
  useEffect(() => {
    bodyRef.current?.scrollTo({ top: 0 });
  }, [step]);

  // Android: the soft keyboard overlays the WebView and the wizard only shrinks when the IME
  // inset arrives; WebView does not scroll the tapped field into the now-smaller body on its
  // own, so the email/password field stayed under the footer until the first typed character
  // (and in a short landscape strip it was not visible at all). Scroll the whole .connect-field
  // (label + input) to the middle of the body. These timers give an instant reaction when the
  // IME is quick; the observer below covers slow keyboards where the inset arrives >1 s later
  // (observed on 412×915).
  const revealFocusedField = (event: ReactFocusEvent<HTMLDivElement>) => {
    if (!isAndroid) return;
    const target = event.target as HTMLElement | null;
    if (!target || !/^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName)) return;
    const field = (target.closest(".connect-field") as HTMLElement | null) ?? target;
    for (const delay of [260, 650]) {
      window.setTimeout(() => {
        if (document.activeElement === target) {
          field.scrollIntoView({ block: "center", inline: "nearest", behavior: "auto" });
        }
      }, delay);
    }
  };

  // React to the keyboard actually opening/closing (the root gets data-kb when the IME inset
  // becomes non-zero): reveal the focused field, and on close return the body to the top so
  // the step summary and «Изменить» are not left scrolled under the header.
  useEffect(() => {
    if (!isAndroid) return;
    const root = document.documentElement;
    let wasOpen = root.hasAttribute("data-kb");
    const observer = new MutationObserver(() => {
      const open = root.hasAttribute("data-kb");
      if (open === wasOpen) return;
      wasOpen = open;
      if (open) {
        const reveal = () => {
          // An alert is the most important thing on screen: if the keyboard opened while an
          // error is shown, reveal the alert rather than the field.
          if (errorRef.current && bodyRef.current?.contains(errorRef.current)) {
            errorRef.current.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "auto" });
            return;
          }
          const active = document.activeElement as HTMLElement | null;
          if (!active || !bodyRef.current?.contains(active)) return;
          if (!/^(INPUT|SELECT|TEXTAREA)$/.test(active.tagName)) return;
          const field = (active.closest(".connect-field") as HTMLElement | null) ?? active;
          field.scrollIntoView({ block: "center", inline: "nearest", behavior: "auto" });
        };
        requestAnimationFrame(reveal);
        window.setTimeout(reveal, 180);
      } else {
        bodyRef.current?.scrollTo({ top: 0 });
      }
    });
    observer.observe(root, { attributes: true, attributeFilter: ["data-kb"] });
    return () => observer.disconnect();
  }, []);

  const chooseProvider = useCallback(
    (kind: ProviderKind) => {
      if (busy) return;
      if (kind !== provider) setPassword("");
      setProvider(kind);
      setError(null);
      const next = presets?.find((item) => item.kind === kind);
      if (next && !next.auth_modes.includes(authMode)) {
        setAuthMode(preferredAuthMode(next));
      }
      // Android: a programmatic focus pops the soft keyboard while the email field may still
      // be below the visible part of the scrolling body (it ended up under the footer).
      // Bring the field into view instead; the keyboard opens only when the user taps it.
      if (isAndroid) {
        emailRef.current?.scrollIntoView({ block: "center", behavior: "smooth" });
      } else {
        emailRef.current?.focus();
      }
    },
    [authMode, busy, presets, provider],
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
        guide.browserOnlyUnavailable ?? `Вход через браузер для ${preset.label} сейчас недоступен.`,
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
      // Android: focusing here popped the soft keyboard over the wizard and the alert ended up
      // far below the shrunken body. The error effect scrolls the alert into view instead.
      if (!isAndroid) passwordRef.current?.focus();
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

  const openProviderPage = async (url: string) => {
    setError(null);
    try {
      await openExternalUrl(url);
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
      // Android system Back mirrors the in-wizard «Назад» on step 2: go back to the provider
      // step with the entered address kept, and close the wizard only from step 1.
      if (step === "auth" && !busy) {
        setError(null);
        setStep("provider");
        return;
      }
      requestClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [busy, requestClose, step]);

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
    !busy &&
    preset !== null &&
    availableAuthModes.length > 0 &&
    (authMode !== "oauth2" || preset.oauth_ready);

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

        <div className="connect-body" ref={bodyRef} onFocusCapture={revealFocusedField}>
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
                  {presets
                    .filter((item) => !(isAndroid && item.kind === "outlook"))
                    .map((item) => {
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
                        <span className="provider-badge">
                          <ProviderLogo provider={item.kind} size={22} />
                        </span>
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
                {availableAuthModes.length === 0 && guide.browserOnlyUnavailable && (
                  <div className="connect-note warn" role="note">
                    <Icon name="alert" size={15} />
                    <p>{guide.browserOnlyUnavailable}</p>
                  </div>
                )}
                {error && (
                  <div ref={errorRef} className="connect-error" role="alert">
                    <Icon name="alert" size={15} />
                    <span>{error}</span>
                  </div>
                )}
              </form>
            </>
          ) : step === "auth" ? (
            <>
              <div className="connect-summary">
                <span className="provider-badge" style={providerStyle} aria-hidden="true">
                  <ProviderLogo provider={provider} size={22} />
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

              {availableAuthModes.length > 1 && (
                <div className="connect-modes" role="group" aria-label="Способ входа">
                  {availableAuthModes.map((mode) => (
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
                        placeholder={guide.placeholder}
                        autoComplete="off"
                        spellCheck={false}
                        disabled={busy}
                      />
                    </label>

                    {guide.appPasswordUrl && (
                      <div className="connect-apppasswords">
                        <button
                          type="button"
                          className="btn ghost connect-change"
                          onClick={() => {
                            if (guide.appPasswordUrl) void openProviderPage(guide.appPasswordUrl);
                          }}
                          disabled={busy}
                        >
                          {guide.appPasswordButton ?? "Открыть страницу пароля приложения"}
                        </button>
                        {guide.appPasswordHint && (
                          <span className="connect-hint">{guide.appPasswordHint}</span>
                        )}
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

                    {passwordWarning && (
                      <div className="connect-note warn" role="note">
                        <Icon name="alert" size={15} />
                        <p>{passwordWarning}</p>
                      </div>
                    )}
                  </>
                ) : isAndroid ? (
                  <div className="connect-note warn" role="note">
                    <Icon name="alert" size={15} />
                    <p>
                      {!preset.oauth_ready && guide.browserOnlyUnavailable ? (
                        guide.browserOnlyUnavailable
                      ) : (
                        <>
                          <strong>Вход через браузер на Android пока не поддерживается.</strong>{" "}
                          {preset.auth_modes.includes("app_password")
                            ? "Выберите «Пароль приложения» — вход по нему уже работает."
                            : "Для этого сервиса это единственный способ входа, поэтому на Android он пока недоступен. Подключите ящик в Windows-версии или выберите другой сервис."}
                        </>
                      )}
                    </p>
                  </div>
                ) : !preset.oauth_ready ? (
                  <div className="connect-note warn" role="note">
                    <Icon name="alert" size={15} />
                    <p>
                      {guide.browserOnlyUnavailable ??
                        `Вход через браузер для ${preset.label} сейчас недоступен.`}
                    </p>
                  </div>
                ) : (
                  <div className="connect-note">
                    <Icon name="shield" size={15} />
                    <p>
                      Откроется системный браузер. Разрешите WBS Mail доступ к почте — после
                      подтверждения мастер сам получит токены, сохранит их в системном хранилище
                      и синхронизирует ящик. Адрес возврата: <code>{OAUTH_REDIRECT}</code>{" "}
                      (локальный порт 53682).
                    </p>
                  </div>
                )}

                {error && (
                  <div ref={errorRef} className="connect-error" role="alert">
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
                <div ref={errorRef} className="connect-error" role="alert">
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
                <button
                  type="submit"
                  form="connect-provider-form"
                  className="btn primary"
                  disabled={availableAuthModes.length === 0}
                >
                  Далее
                </button>
              </div>
            )}
            {step === "auth" && (
              <div
                className={`connect-foot${availableAuthModes.length === 0 ? " end" : ""}`}
              >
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
                {availableAuthModes.length > 0 && (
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
                )}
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

import { useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Icon, LogoMark, type IconName } from "../icons";
import { legalAcceptanceText } from "../legal";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";
import { isAndroid } from "../platform";

/** localStorage key holding the legal revision the user accepted. */
export const LEGAL_ACCEPTED_KEY = "wbs-mail-legal-accepted";

interface AcceptanceProps {
  version?: string;
  logo?: LogoVariant;
  onAccept: () => void;
}

interface AcceptanceStep {
  label: string;
  icon: IconName;
}

const STEPS: AcceptanceStep[] = [
  { label: "Знакомство", icon: "sparkles" },
  { label: "Соглашение", icon: "shield" },
  { label: "Готово", icon: "check" },
];

/**
 * First-launch window in the exact WBS Kit onboarding shell: custom title bar, step rail,
 * glass main panel, scrollable legal text and the same footer with step dots. It holds WBS
 * Mail's own texts for the user agreement, privacy policy and MIT license.
 */
export function Acceptance({ version, logo = DEFAULT_LOGO, onAccept }: AcceptanceProps) {
  const [step, setStep] = useState(0);
  const [agree, setAgree] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const docsRef = useRef<HTMLDivElement>(null);
  const legalText = useMemo(() => legalAcceptanceText(), []);

  useEffect(() => {
    if (isAndroid) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    try {
      const win = getCurrentWindow();
      win
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => {});
      win
        .onResized(() => {
          win
            .isMaximized()
            .then((value) => {
              if (!disposed) setMaximized(value);
            })
            .catch(() => {});
        })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    } catch {
      /* plain browser preview */
    }
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // Short documents (or large windows) need no scrolling - allow accepting right away.
  useEffect(() => {
    if (step !== 1) return;
    const el = docsRef.current;
    if (!el) return;
    const check = () => {
      if (el.scrollHeight <= el.clientHeight + 24) setScrolled(true);
    };
    check();
    const timer = window.setTimeout(check, 120);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(check);
    observer?.observe(el);
    return () => {
      window.clearTimeout(timer);
      observer?.disconnect();
    };
  }, [step]);

  const onDocsScroll = () => {
    const el = docsRef.current;
    if (el && el.scrollTop + el.clientHeight >= el.scrollHeight - 16) setScrolled(true);
  };

  const minimizeWindow = () => {
    if (isAndroid) return;
    try {
      void getCurrentWindow().minimize().catch(() => {});
    } catch {
      /* preview */
    }
  };

  const toggleMaximize = () => {
    if (isAndroid) return;
    try {
      void getCurrentWindow()
        .toggleMaximize()
        .catch(() => {});
    } catch {
      /* preview */
    }
  };

  const closeWindow = () => {
    if (isAndroid) return;
    try {
      void getCurrentWindow().close().catch(() => {});
    } catch {
      /* preview */
    }
  };

  const canGoTo = (index: number) => index <= step || (index === 2 && agree);
  const goTo = (index: number) => {
    if (canGoTo(index)) setStep(index);
  };

  return (
    <div className="ob-shell acc-onboarding">
      <div className="ob-glow g1" aria-hidden="true" />
      <div className="ob-glow g2" aria-hidden="true" />
      <header
        className="ob-bar"
        data-tauri-drag-region={isAndroid ? undefined : true}
      >
        <div className="ob-brand" data-tauri-drag-region={isAndroid ? undefined : true}>
          <LogoMark size={26} variant={logo} />
          <b>
            WBS <i>Mail</i>
          </b>
          <small>Настройка WBS Mail</small>
        </div>
        {!isAndroid && (
          <div className="ob-bar-btns">
            <button
              type="button"
              title="Свернуть"
              aria-label="Свернуть окно"
              onClick={minimizeWindow}
            >
              <Icon name="minimize" size={15} />
            </button>
            <button
              type="button"
              title={maximized ? "Восстановить" : "Развернуть"}
              aria-label={maximized ? "Восстановить окно" : "Развернуть окно"}
              onClick={toggleMaximize}
            >
              <Icon name={maximized ? "restore" : "maximize"} size={14} />
            </button>
            <button
              type="button"
              className="close"
              title="Закрыть"
              aria-label="Закрыть окно"
              onClick={closeWindow}
            >
              <Icon name="close" size={15} />
            </button>
          </div>
        )}
      </header>

      <div className="ob-body">
        <aside className="ob-rail" aria-label="Шаги настройки">
          {STEPS.map((item, index) => {
            const cls = index === step ? "active" : index < step ? "done" : "";
            return (
              <button
                key={item.label}
                type="button"
                className={`ob-rail-item ${cls}`}
                onClick={() => goTo(index)}
                aria-current={index === step ? "step" : undefined}
              >
                <span className="ic">
                  <Icon name={item.icon} size={15} />
                </span>
                <span className="tx">{item.label}</span>
                {index < step && <Icon name="check" size={13} className="ok" />}
              </button>
            );
          })}
          <div className="ob-rail-foot">
            <span>
              Шаг {step + 1} из {STEPS.length}
            </span>
            {version && <span>v{version}</span>}
          </div>
        </aside>

        <main className="ob-main">
          {step === 0 && (
            <section className="ob-step" key="welcome">
              <div className="ob-hero">
                <span className="ob-hero-logo">
                  <LogoMark size={92} variant={logo} />
                </span>
                <h1>Добро пожаловать в WBS Mail</h1>
                <p>
                  Все почтовые ящики в одном окне: Gmail, Яндекс Почта, VK Mail, iCloud, Yahoo и
                  свой сервер по IMAP.
                </p>
              </div>
              <div className="ob-cards3">
                <article className="ob-card">
                  <span
                    className="ic"
                    style={{ background: "rgba(255,107,91,0.16)", color: "#ffb3a3" }}
                  >
                    <Icon name="inbox" size={18} />
                  </span>
                  <b>Одна лента</b>
                  <small>
                    Письма из всех подключённых ящиков собраны вместе — удобно читать, искать и
                    отвечать.
                  </small>
                </article>
                <article className="ob-card">
                  <span
                    className="ic"
                    style={{ background: "rgba(34,211,238,0.16)", color: "#67e8f9" }}
                  >
                    <Icon name="shield" size={18} />
                  </span>
                  <b>Пароли под защитой</b>
                  <small>
                    Пароли приложений и OAuth-токены хранятся в системном хранилище, а не в
                    переписке или логах.
                  </small>
                </article>
                <article className="ob-card">
                  <span
                    className="ic"
                    style={{ background: "rgba(167,139,250,0.16)", color: "#c4b5fd" }}
                  >
                    <Icon name="sparkles" size={18} />
                  </span>
                  <b>Обновления с GitHub</b>
                  <small>
                    Новые версии приходят с GitHub Releases, проверяются по подписи и ставятся
                    поверх старых.
                  </small>
                </article>
              </div>
              <p className="ob-note">
                <Icon name="info" size={14} />
                Займёт меньше минуты. До принятия условий WBS Mail ничего не подключает и не
                отправляет.
              </p>
            </section>
          )}

          {step === 1 && (
            <section className="ob-step ob-eula-step" key="legal">
              <h1>Соглашение, лицензия и конфиденциальность</h1>
              <p className="ob-sub">Прочитайте условия и примите их, чтобы продолжить.</p>
              <div className="ob-eula-points">
                <span>
                  <Icon name="check" size={13} />
                  WBS Mail бесплатен для личных и рабочих задач — исходный код открыт по лицензии
                  MIT.
                </span>
                <span>
                  <Icon name="check" size={13} />
                  Письма, ящики и настройки хранятся на этом устройстве; пароли — в системном
                  хранилище.
                </span>
                <span>
                  <Icon name="check" size={13} />
                  WBS Mail не продаёт данные и не читает переписку для рекламы.
                </span>
                <span>
                  <Icon name="check" size={13} />
                  Обновления приходят с GitHub Releases и проверяются по цифровой подписи.
                </span>
              </div>
              <div
                className="ob-eula"
                ref={docsRef}
                tabIndex={0}
                onScroll={onDocsScroll}
                aria-label="Пользовательское соглашение, политика конфиденциальности и лицензия MIT"
              >
                <pre>{legalText}</pre>
              </div>
              <label className={"ob-agree" + (!scrolled && !agree ? " dim" : "")}>
                <input
                  type="checkbox"
                  checked={agree}
                  disabled={!scrolled && !agree}
                  onChange={(event) => setAgree(event.target.checked)}
                />
                <span>
                  Я принимаю пользовательское соглашение, политику конфиденциальности и лицензию
                  MIT
                </span>
              </label>
            </section>
          )}

          {step === 2 && (
            <section className="ob-step" key="done">
              <div className="ob-done-icon">
                <Icon name="check" size={34} />
              </div>
              <h1>Всё готово</h1>
              <p className="ob-sub">
                Условия приняты. Подключайте почту — письма появятся в одном окне.
              </p>
              <div className="ob-summary">
                <div>
                  <span>Документы</span>
                  <b>Приняты</b>
                </div>
                <div>
                  <span>Версия</span>
                  <b>{version ? `WBS Mail ${version}` : "WBS Mail"}</b>
                </div>
                <div>
                  <span>Данные</span>
                  <b>На этом устройстве</b>
                </div>
                <div>
                  <span>Пароли</span>
                  <b>{isAndroid ? "Android Keystore" : "Credential Manager"}</b>
                </div>
              </div>
              <p className="ob-note">
                <Icon name="info" size={14} />
                Тему, акцент и логотип можно поменять в любой момент в «Настройках».
              </p>
            </section>
          )}

          <footer className="ob-actions">
            {step > 0 && (
              <button
                type="button"
                className="ob-btn ghost"
                onClick={() => setStep((current) => Math.max(0, current - 1))}
              >
                <Icon name="chevron-left" size={15} />
                Назад
              </button>
            )}
            <div className="ob-dots" aria-hidden="true">
              {STEPS.map((item, index) => (
                <span
                  key={item.label}
                  className={index === step ? "on" : index < step ? "past" : ""}
                  onClick={() => goTo(index)}
                />
              ))}
            </div>
            {step === 0 && (
              <button type="button" className="ob-btn primary" onClick={() => setStep(1)}>
                Начать настройку
                <Icon name="chevron-right" size={15} />
              </button>
            )}
            {step === 1 && (
              <button
                type="button"
                className="ob-btn primary"
                onClick={() => setStep(2)}
                disabled={!agree}
              >
                Принять и продолжить
                <Icon name="chevron-right" size={15} />
              </button>
            )}
            {step === 2 && (
              <button type="button" className="ob-btn primary" onClick={onAccept}>
                Открыть WBS Mail
                <Icon name="rocket" size={15} />
              </button>
            )}
          </footer>
        </main>
      </div>
    </div>
  );
}

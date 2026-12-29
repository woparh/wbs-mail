import { useEffect, useRef, useState } from "react";
import { api, errorText } from "../api";
import { Icon } from "../icons";
import { secretStoreTitle } from "../platform";
import {
  TRANSLATE_PROVIDERS,
  translateProviderMeta,
  translateProviderShort,
} from "../translate";
import type { TranslateProviderId } from "../types";
import { HubToggle } from "./HubChrome";

interface TranslateSettingsProps {
  provider: TranslateProviderId;
  onProviderChange: (provider: TranslateProviderId) => void;
  auto: boolean;
  onAutoChange: (auto: boolean) => void;
  folderId: string;
  onFolderChange: (folderId: string) => void;
  warned: boolean;
  onWarnedChange: (warned: boolean) => void;
  onNotify: (kind: "ok" | "err" | "info", text: string) => void;
}

/** «Перевод писем» card inside Settings → Почта. */
export function TranslateSettings({
  provider,
  onProviderChange,
  auto,
  onAutoChange,
  folderId,
  onFolderChange,
  warned,
  onWarnedChange,
  onNotify,
}: TranslateSettingsProps) {
  const meta = translateProviderMeta(provider);
  const id = meta.id;
  const [hasKey, setHasKey] = useState(false);
  const [keyInput, setKeyInput] = useState("");
  const [saving, setSaving] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [folderInput, setFolderInput] = useState(folderId);
  const [confirmAuto, setConfirmAuto] = useState(false);
  const [dontWarn, setDontWarn] = useState(false);
  const cancelAutoRef = useRef<HTMLButtonElement>(null);

  // The saved key status comes from the secret store; the key itself never reaches the UI.
  useEffect(() => {
    let disposed = false;
    api
      .getTranslateSettings()
      .then((settings) => {
        if (!disposed) setHasKey(settings.has_key);
      })
      .catch(() => {
        /* preview without Tauri: keep «ключ не задан» */
      });
    return () => {
      disposed = true;
    };
  }, []);

  useEffect(() => {
    setFolderInput(folderId);
  }, [folderId]);

  // Warning dialog for turning auto-translation on: focus «Отмена» and close on Escape
  // or Android system back.
  useEffect(() => {
    if (!confirmAuto) return;
    setDontWarn(false);
    cancelAutoRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setConfirmAuto(false);
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      setConfirmAuto(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [confirmAuto]);

  const saveKey = async () => {
    const value = keyInput.trim();
    if (!value || saving) return;
    setSaving(true);
    setError(null);
    try {
      const stored = await api.setTranslateKey(value);
      setHasKey(stored);
      setKeyInput("");
      onNotify("ok", "Ключ перевода сохранён в " + secretStoreTitle);
    } catch (err) {
      const message = errorText(err);
      setError(message);
      onNotify("err", message);
    } finally {
      setSaving(false);
    }
  };

  const clearKey = async () => {
    if (clearing) return;
    setClearing(true);
    setError(null);
    try {
      await api.clearTranslateKey();
      setHasKey(false);
      setKeyInput("");
      onNotify("ok", "Ключ перевода удалён");
    } catch (err) {
      const message = errorText(err);
      setError(message);
      onNotify("err", message);
    } finally {
      setClearing(false);
    }
  };

  const commitFolder = () => {
    const next = folderInput.trim();
    if (next !== folderId) onFolderChange(next);
  };

  const toggleAuto = (next: boolean) => {
    if (!next) {
      setConfirmAuto(false);
      onAutoChange(false);
      onNotify("ok", "Автоперевод писем выключен");
      return;
    }
    if (warned) {
      onAutoChange(true);
      onNotify("ok", "Автоперевод писем включён");
      return;
    }
    setConfirmAuto(true);
  };

  const acceptAuto = () => {
    if (dontWarn) onWarnedChange(true);
    onAutoChange(true);
    setConfirmAuto(false);
    onNotify("ok", "Автоперевод писем включён");
  };

  return (
    <section className="translate-card panel-inset" aria-label="Перевод писем">
      <div className="translate-card-head">
        <span className="translate-card-icon" aria-hidden="true">
          <Icon name="translate" size={18} />
        </span>
        <div className="translate-card-title">
          <h3>Перевод писем</h3>
          <p>
            Тема и текст письма отправляются в выбранный сервис перевода. Ключ хранится в{" "}
            {secretStoreTitle}, а не в настройках и не в письмах.
          </p>
        </div>
      </div>

      <label className="translate-field">
        <span className="translate-label">Сервис</span>
        <select
          className="field-input"
          value={id}
          onChange={(event) => {
            setError(null);
            onProviderChange(event.target.value as TranslateProviderId);
          }}
          aria-label="Сервис перевода"
        >
          {TRANSLATE_PROVIDERS.map((item) => (
            <option key={item.id} value={item.id}>
              {item.label}
            </option>
          ))}
        </select>
      </label>

      {meta.needsKey ? (
        <>
          {meta.needsFolder && (
            <label className="translate-field">
              <span className="translate-label">Каталог (folder_id)</span>
              <input
                className="field-input"
                type="text"
                value={folderInput}
                onChange={(event) => setFolderInput(event.target.value)}
                onBlur={commitFolder}
                onKeyDown={(event) => {
                  if (event.key === "Enter") commitFolder();
                }}
                placeholder="b1g…"
                autoComplete="off"
                spellCheck={false}
                aria-label="Каталог Yandex Cloud (folder_id)"
              />
            </label>
          )}
          <div className="translate-key-row">
            <label className="translate-field translate-key-field">
              <span className="translate-label">Ключ API</span>
              <input
                className="field-input"
                type="password"
                value={keyInput}
                onChange={(event) => setKeyInput(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") void saveKey();
                }}
                placeholder={
                  hasKey ? "Ключ сохранён — введите новый, чтобы заменить" : "Вставьте ключ сервиса"
                }
                autoComplete="off"
                spellCheck={false}
                aria-label="Ключ API сервиса перевода"
              />
            </label>
            <div className="translate-key-actions">
              <button
                type="button"
                className="btn primary"
                onClick={() => void saveKey()}
                disabled={saving || !keyInput.trim()}
              >
                {saving ? (
                  <Icon name="spinner" size={15} className="spin" />
                ) : (
                  <Icon name="check" size={15} />
                )}
                <span>{saving ? "Сохраняем…" : "Сохранить"}</span>
              </button>
              <button
                type="button"
                className="btn ghost"
                onClick={() => void clearKey()}
                disabled={clearing || (!hasKey && !keyInput)}
              >
                <Icon name="trash" size={15} />
                <span>{clearing ? "Удаляем…" : "Удалить"}</span>
              </button>
            </div>
          </div>
          <div className="translate-key-status">
            <span className={`status-pill ${hasKey ? "on" : "off"}`}>
              <i />
              {hasKey ? "Ключ сохранён" : "Ключ не задан"}
            </span>
            <small>
              {id === "deepl"
                ? "Ключ DeepL с суффиксом :fx использует бесплатный тариф. Из России DeepL может быть недоступен без VPN."
                : id === "yandex_cloud"
                  ? "Нужны API-ключ сервисного аккаунта и каталог (folder_id) из Yandex Cloud."
                  : "Ключ Google Cloud Translation API. Хранится в " + secretStoreTitle + "."}
            </small>
          </div>
        </>
      ) : (
        <div className="translate-free-note">
          <Icon name="sparkles" size={15} />
          <span>
            Ключ не нужен: письмо переводится через бесплатный сервис Google, а если он
            недоступен — через MyMemory. В настройках можно указать свой ключ DeepL, Google Cloud
            или Yandex Cloud.
          </span>
        </div>
      )}

      {error && (
        <div className="connect-error translate-error" role="alert">
          <Icon name="alert" size={15} />
          <span>{error}</span>
        </div>
      )}

      <div className="set-row translate-auto-row">
        <div className="txt">
          <b>Переводить письма автоматически</b>
          <small>
            Открытое письмо на другом языке само отправится в сервис перевода — так же, как по
            кнопке «Перевести». Уже русские письма не переводятся.
          </small>
        </div>
        <HubToggle
          on={auto}
          onChange={toggleAuto}
          label="Переводить письма автоматически"
        />
      </div>

      {confirmAuto && (
        <div
          className="translate-confirm"
          role="alertdialog"
          aria-label="Включить автоперевод писем?"
        >
          <div className="translate-confirm-text">
            <strong>Включить автоперевод?</strong>
            <p>
              Темы и тексты открытых писем будут отправляться в сервис перевода —{" "}
              {translateProviderShort(id)}. Не переводите так письма с паролями,
              кодами и личными данными, если не доверяете сервису.
            </p>
          </div>
          <label className="translate-check">
            <input
              type="checkbox"
              checked={dontWarn}
              onChange={(event) => setDontWarn(event.target.checked)}
            />
            <span>Больше не предупреждать</span>
          </label>
          <div className="translate-confirm-actions">
            <button
              ref={cancelAutoRef}
              type="button"
              className="btn ghost"
              onClick={() => setConfirmAuto(false)}
            >
              Отмена
            </button>
            <button type="button" className="btn primary" onClick={acceptAuto}>
              <Icon name="translate" size={15} />
              <span>Включить</span>
            </button>
          </div>
        </div>
      )}

      <div className="hint translate-hint">
        Перевод выполняется на устройстве запросом к выбранному сервису: текст письма и тема
        покидают устройство и обрабатываются по правилам этого сервиса. Вложения и картинки не
        отправляются.
      </div>
    </section>
  );
}

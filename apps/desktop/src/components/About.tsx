import { useState } from "react";
import type { AccountOverview, UpdateInfo } from "../types";
import { Icon, LogoMark, Wordmark } from "../icons";
import type { LogoVariant } from "../logo";
import { isAndroid } from "../platform";
import { LEGAL_DOCS, legalDocPlainText } from "../legal";
import { plural } from "../format";
import { PageHead } from "./HubChrome";
import { LegalDialog } from "./LegalDialog";

export interface UpdateCheckState {
  at: number | null;
  ok: boolean | null;
  error: string | null;
}

interface AboutProps {
  version: string;
  logo: LogoVariant;
  accounts: AccountOverview[];
  updateInfo: UpdateInfo | null;
  checkingUpdate: boolean;
  updateCheck: UpdateCheckState;
  onCheckUpdates: () => void;
  onOpenUpdateDialog: () => void;
  onOpenReleases: () => void;
  onOpenAllReleases: () => void;
}

function formatCheckTime(ms: number | null): string {
  if (!ms) return "—";
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(date.getDate())}.${pad(date.getMonth() + 1)}.${date.getFullYear()}  ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** Full-page «О программе» in the WBS Kit hub format with WBS Mail's own data. */
export function About({
  version,
  logo,
  accounts,
  updateInfo,
  checkingUpdate,
  updateCheck,
  onCheckUpdates,
  onOpenUpdateDialog,
  onOpenReleases,
  onOpenAllReleases,
}: AboutProps) {
  const [licenseOpen, setLicenseOpen] = useState(false);
  const [legalDoc, setLegalDoc] = useState<"privacy" | null>(null);

  const hasUpdate = Boolean(updateInfo?.available && updateInfo.version);
  const latest = hasUpdate && updateInfo?.version ? updateInfo.version : version;
  const onGithub = hasUpdate
    ? `v${latest}`
    : updateCheck.error
      ? "нет ответа"
      : updateCheck.ok
        ? `v${version}`
        : "не проверялось";
  const accountsLabel =
    accounts.length > 0
      ? `${accounts.length} ${plural(accounts.length, "ящик", "ящика", "ящиков")}`
      : "пока не подключены";

  return (
    <div className="page">
      <PageHead
        title="О программе"
        sub="Единая лента, поиск и чтение без сети, вложения и несколько ящиков — всё в одном спокойном приложении."
      />

      <div className="glass about-hero sheen">
        <div className="sheen-line" aria-hidden="true" />
        <div className="about-logo brand">
          <LogoMark size={64} variant={logo} />
        </div>
        <div style={{ minWidth: 0 }}>
          <div className="about-name">
            <span className="about-wordmark">
              <Wordmark />
            </span>
            <span className="chip">v{version}</span>
          </div>
          <div className="about-tag">
            Продукт WopBlockStudio · WBS Mail — wopblockstudio.ru
          </div>
          <div className="about-chips">
            <span className="chip cyan">Единая лента</span>
            <span className="chip cyan">Несколько ящиков</span>
            <span className="chip cyan">Поиск без сети</span>
            <span className="chip cyan">Вложения</span>
            <span className="chip cyan">Windows и Android</span>
          </div>
        </div>
      </div>

      <div className="about-grid">
        <div className="glass set-card">
          <h4>
            <Icon name="sparkles" size={15} style={{ color: "#c4b5fd" }} /> Возможности
          </h4>
          <div className="kv">
            <span>Почтовые ящики</span>
            <b>{accountsLabel}</b>
          </div>
          <div className="kv">
            <span>Поиск и чтение</span>
            <b>работают без сети</b>
          </div>
          <div className="kv">
            <span>Вложения</span>
            <b>до 25 МБ на файл</b>
          </div>
          <div className="kv">
            <span>Автообновление</span>
            <b>{isAndroid ? "APK с GitHub, установщик Android" : "подписанный установщик"}</b>
          </div>
        </div>
        <div className="glass set-card">
          <h4>
            <Icon name="sparkles" size={15} style={{ color: "#67e8f9" }} /> Сведения о сборке
          </h4>
          <div className="kv">
            <span>Приложение</span>
            <b>WBS Mail {version}</b>
          </div>
          <div className="kv">
            <span>Разработчик</span>
            <b>WopBlockStudio</b>
          </div>
          <div className="kv">
            <span>Сайт</span>
            <b>wopblockstudio.ru</b>
          </div>
          <div className="kv">
            <span>Платформа</span>
            <b>{isAndroid ? "Android" : "Windows"}</b>
          </div>
          <div className="kv">
            <span>Лицензия</span>
            <b>MIT License</b>
          </div>
        </div>
      </div>

      <div className={`glass set-card upd-card${hasUpdate ? " has" : ""}`} style={{ marginTop: 16 }}>
        <h4>
          <Icon
            name="refresh"
            size={15}
            style={{ color: hasUpdate ? "#6ee7b7" : "#93c5fd" }}
          />{" "}
          Обновления
        </h4>
        <div className="kv">
          <span>Установленная версия</span>
          <b>v{version}</b>
        </div>
        <div className="kv">
          <span>На GitHub</span>
          <b>{onGithub}</b>
        </div>
        <div className="kv">
          <span>Последняя проверка</span>
          <b>{formatCheckTime(updateCheck.at)}</b>
        </div>

        {hasUpdate && (
          <div className="upd-banner">
            <i />
            <div>
              <b>Вышла новая версия {latest}</b>
              <small>
                {updateInfo?.date ? `от ${updateInfo.date} · ` : ""}
                {isAndroid
                  ? "WBS Mail скачает обновление с GitHub (патч или APK), проверит контрольную сумму и откроет системный установщик Android."
                  : "WBS Mail скачает подписанный установщик и обновит программу сам."}
              </small>
            </div>
          </div>
        )}
        {hasUpdate && updateInfo?.notes && (
          <pre className="upd-notes">{updateInfo.notes}</pre>
        )}
        {updateCheck.error && (
          <div className="hint" style={{ marginTop: 8 }}>
            Не удалось проверить обновления: {updateCheck.error}. Проверьте интернет-соединение и
            попробуйте ещё раз.
          </div>
        )}
        {!hasUpdate && updateCheck.ok && (
          <div className="hint" style={{ marginTop: 8 }}>
            Обновлений нет — у вас свежая версия.
          </div>
        )}

        <div style={{ display: "flex", gap: 10, marginTop: 12, flexWrap: "wrap" }}>
          <button
            type="button"
            className={`btn sm${isAndroid ? " primary" : ""}`}
            onClick={onCheckUpdates}
            disabled={checkingUpdate}
          >
            <Icon name="refresh" size={13} className={checkingUpdate ? "spin" : undefined} />
            {checkingUpdate ? "Проверяем…" : "Проверить обновления"}
          </button>
          {hasUpdate && (
            <button type="button" className="btn primary sm" onClick={onOpenUpdateDialog}>
              <Icon name="sparkles" size={13} />
              Что нового
            </button>
          )}
          {hasUpdate && (
            <button type="button" className="btn sm" onClick={onOpenReleases}>
              <Icon name="download" size={13} />
              Скачать {latest}
            </button>
          )}
          {hasUpdate ? (
            <button type="button" className="btn sm" onClick={onOpenReleases}>
              <Icon name="external-link" size={13} />
              Страница релиза
            </button>
          ) : (
            <button type="button" className="btn sm" onClick={onOpenAllReleases}>
              <Icon name="external-link" size={13} />
              Все версии на GitHub
            </button>
          )}
        </div>
      </div>

      <div className="glass set-card" style={{ marginTop: 16 }}>
        <h4>
          <Icon name="shield" size={15} style={{ color: "#6ee7b7" }} /> Приватность и данные
        </h4>
        <div className="kv">
          <span>Письма и вложения</span>
          <b>хранятся на устройстве</b>
        </div>
        <div className="kv">
          <span>Пароли и токены</span>
          <b>{isAndroid ? "Android Keystore" : "Windows Credential Manager"}</b>
        </div>
        <div className="kv">
          <span>Передача данных</span>
          <b>только с вашим почтовым сервером</b>
        </div>
        <div className="kv">
          <span>Реклама и телеметрия</span>
          <b>не собираются</b>
        </div>
        <div className="hint" style={{ marginTop: 10, lineHeight: 1.65 }}>
          {isAndroid
            ? "WBS Mail хранит письма в локальном кеше на этом устройстве, а пароли приложений — в Android Keystore. При удалении ящика его кеш и сохранённые доступы стираются; письма на сервере почты не затрагиваются."
            : "WBS Mail хранит письма в локальном кеше на этом устройстве, а пароли приложений и OAuth-токены — в системном хранилище секретов. При удалении ящика его кеш и сохранённые доступы стираются; письма на сервере почты не затрагиваются."}
        </div>
        <button
          type="button"
          className="btn sm"
          style={{ marginTop: 10 }}
          onClick={() => setLegalDoc("privacy")}
        >
          <Icon name="shield" size={13} />
          Политика конфиденциальности
        </button>
      </div>

      <div className="glass set-card" style={{ marginTop: 16 }}>
        <h4>
          <Icon name="file" size={15} style={{ color: "#c4b5fd" }} /> Лицензионное соглашение
        </h4>
        <div className="hint" style={{ marginBottom: 10 }}>
          Бесплатно для личного и рабочего использования. Открытый исходный код — MIT. Полный текст
          ниже.
        </div>
        <button type="button" className="btn sm" onClick={() => setLicenseOpen((value) => !value)}>
          <Icon name="file" size={13} />
          {licenseOpen ? "Скрыть текст лицензии" : "Показать текст лицензии"}
        </button>
        {licenseOpen && (
          <pre className="lic-text">{legalDocPlainText(LEGAL_DOCS.license)}</pre>
        )}
      </div>

      {legalDoc && (
        <LegalDialog docId={legalDoc} logo={logo} onClose={() => setLegalDoc(null)} />
      )}
    </div>
  );
}

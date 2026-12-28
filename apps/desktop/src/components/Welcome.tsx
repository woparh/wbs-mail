import { Icon, LogoMark } from "../icons";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";
import { isAndroid, secretStoreLabel } from "../platform";

interface WelcomeProps {
  logo?: LogoVariant;
  supported: boolean;
  supportNote: string | null;
  onConnect: () => void;
}

/**
 * Shown on a fresh install (or after the last mailbox is removed): WBS Mail no longer ships
 * fictional demo mail, so the empty workspace invites the user to connect a real mailbox.
 */
export function Welcome({ logo = DEFAULT_LOGO, supported, supportNote, onConnect }: WelcomeProps) {
  return (
    <section className="panel welcome" aria-label="Добро пожаловать в WBS Mail">
      <div className="welcome-inner">
        <span className="welcome-mark">
          <LogoMark size={104} variant={logo} />
        </span>
        <h2>Добро пожаловать в WBS Mail</h2>
        {supported ? (
          <>
            <p className="welcome-lead">
              {isAndroid
                ? "Подключите почтовый ящик — Gmail, Яндекс Почту, VK Mail, iCloud, Yahoo или свой сервер по IMAP. Письма из всех ящиков появятся в одной ленте."
                : "Подключите почтовый ящик — Gmail, Яндекс Почту, VK Mail, Outlook или свой сервер по IMAP. Письма из всех ящиков появятся в одной ленте."}
            </p>
            <button type="button" className="btn primary welcome-connect" onClick={onConnect}>
              <Icon name="plus" size={16} />
              <span>Подключить почту</span>
            </button>
            <ul className="welcome-points">
              <li>
                <Icon name="shield" size={16} />
                <span>Пароли и токены хранятся в {secretStoreLabel}, а не в базе писем.</span>
              </li>
              <li>
                <Icon name="layers" size={16} />
                <span>Письма кешируются на устройстве — поиск и чтение работают даже без сети.</span>
              </li>
              <li>
                <Icon name="check" size={16} />
                <span>Без рекламы, телеметрии и посторонних передач данных.</span>
              </li>
            </ul>
          </>
        ) : (
          <>
            <p className="welcome-lead">
              {supportNote ??
                "На этой платформе почтовые ящики пока не подключаются: системное хранилище секретов ещё не готово."}
            </p>
            <button type="button" className="btn ghost welcome-connect" onClick={onConnect}>
              <Icon name="shield" size={16} />
              <span>Подробнее</span>
            </button>
          </>
        )}
      </div>
    </section>
  );
}

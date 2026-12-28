import type { FolderRole } from "../types";
import { NAV_ROLES } from "../types";
import type { ThemeMode } from "../themes";
import { Icon, type IconName, LogoMark } from "../icons";
import { roleLabel } from "../format";

const ROLE_ICONS: Record<string, IconName> = {
  inbox: "inbox",
  flagged: "star",
  sent: "send",
  drafts: "draft",
  archive: "archive",
  junk: "spam",
  trash: "trash",
};

const OPTIONAL_ROLES = new Set<FolderRole>(["sent", "drafts", "junk", "trash"]);

interface RailProps {
  role: FolderRole;
  onRoleChange: (role: FolderRole) => void;
  onCompose: () => void;
  unreadInbox: number;
  theme: ThemeMode;
  onToggleTheme: () => void;
  onOpenSettings: () => void;
  onOpenWhatsNew: () => void;
  whatsNewOpen?: boolean;
  hasWhatsNew?: boolean;
  onOpenGithub: () => void;
  syncing?: boolean;
  onSync?: () => void;
}

export function Rail({
  role,
  onRoleChange,
  onCompose,
  unreadInbox,
  theme,
  onToggleTheme,
  onOpenSettings,
  onOpenWhatsNew,
  whatsNewOpen = false,
  hasWhatsNew = false,
  onOpenGithub,
  syncing = false,
  onSync,
}: RailProps) {
  return (
    <nav className="panel rail" aria-label="Папки и действия">
      <div className="rail-logo" title="WBS Mail">
        <LogoMark size={38} />
      </div>

      <button
        type="button"
        className="compose-btn"
        onClick={onCompose}
        aria-label="Написать письмо"
        title="Написать письмо"
      >
        <Icon name="plus" size={22} strokeWidth={2.1} />
      </button>

      <div className="rail-divider" />

      <div className="rail-nav">
        {NAV_ROLES.map((item) => {
          const active = role === item;
          return (
            <button
              key={item}
              type="button"
              className={`rail-btn ${active ? "active" : ""} ${OPTIONAL_ROLES.has(item) ? "optional" : ""}`}
              onClick={() => onRoleChange(item)}
              aria-label={roleLabel(item)}
              aria-current={active ? "page" : undefined}
              title={roleLabel(item)}
            >
              <Icon
                name={ROLE_ICONS[item]}
                size={20}
                filled={item === "flagged"}
                strokeWidth={item === "flagged" ? 1.5 : 1.75}
              />
              {item === "inbox" && unreadInbox > 0 && (
                <span className="rail-badge" aria-hidden="true">
                  {unreadInbox > 99 ? "99+" : unreadInbox}
                </span>
              )}
            </button>
          );
        })}
      </div>

      <div className="rail-spacer" />

      <div className="rail-bottom">
        {onSync && (
          <button
            type="button"
            className="rail-btn rail-sync"
            onClick={onSync}
            disabled={syncing}
            aria-label={syncing ? "Идёт синхронизация" : "Синхронизировать почту"}
            title={syncing ? "Синхронизация…" : "Синхронизировать"}
          >
            <Icon name="refresh" size={20} className={syncing ? "spin" : undefined} />
          </button>
        )}
        <button
          type="button"
          className="rail-btn"
          onClick={onOpenSettings}
          aria-label="Настройки"
          title="Настройки"
        >
          <Icon name="settings" size={20} />
        </button>
        <button
          type="button"
          className={`rail-btn ${whatsNewOpen ? "active" : ""}`}
          onClick={onOpenWhatsNew}
          aria-label={hasWhatsNew ? "Что нового — есть невиданные изменения" : "Что нового"}
          aria-haspopup="dialog"
          title="Что нового"
        >
          <Icon name="sparkles" size={20} />
          {hasWhatsNew && <span className="rail-dot" aria-hidden="true" />}
        </button>
        <button
          type="button"
          className="rail-btn"
          onClick={onToggleTheme}
          aria-label={theme === "dark" ? "Включить светлую тему" : "Включить тёмную тему"}
          title={theme === "dark" ? "Светлая тема" : "Тёмная тема"}
        >
          <Icon name={theme === "dark" ? "sun" : "moon"} size={20} />
        </button>
        <button
          type="button"
          className="rail-btn rail-github"
          onClick={onOpenGithub}
          aria-label="WBS Mail на GitHub"
          title="Открыть исходный код и релизы на GitHub"
        >
          <Icon name="github" size={20} />
        </button>
      </div>
    </nav>
  );
}

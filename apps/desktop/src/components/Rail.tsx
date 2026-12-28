import type { FolderRole } from "../types";
import { Icon, LogoMark, type IconName } from "../icons";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";
import { roleLabel } from "../format";

export type HubTab = "mail" | "whatsnew" | "settings" | "about";

const FOLDER_ITEMS: Array<{ role: FolderRole; icon: IconName }> = [
  { role: "inbox", icon: "inbox" },
  { role: "flagged", icon: "star" },
  { role: "sent", icon: "send" },
  { role: "drafts", icon: "draft" },
  { role: "archive", icon: "archive" },
  { role: "trash", icon: "trash" },
];

interface RailProps {
  logo?: LogoVariant;
  tab: HubTab;
  role: FolderRole;
  onSelectRole: (role: FolderRole) => void;
  onTabChange: (tab: HubTab) => void;
  onCompose: () => void;
  unreadInbox: number;
  hasWhatsNew?: boolean;
  hasUpdate?: boolean;
}

/** Floating icon dock ported from WBS Kit's «Aurora Dock» hub shell. */
export function Rail({
  logo = DEFAULT_LOGO,
  tab,
  role,
  onSelectRole,
  onTabChange,
  onCompose,
  unreadInbox,
  hasWhatsNew = false,
  hasUpdate = false,
}: RailProps) {
  const pageItem = (id: HubTab, icon: IconName, label: string) => {
    const active = tab === id;
    return (
      <button
        key={id}
        type="button"
        className={`rail-item${active ? " active" : ""}`}
        data-tip={label}
        aria-label={label}
        aria-current={active ? "page" : undefined}
        onClick={() => onTabChange(id)}
      >
        <Icon name={icon} size={19} strokeWidth={1.9} />
        {id === "whatsnew" && hasWhatsNew && <i className="rail-dot" aria-hidden="true" />}
        {id === "about" && hasUpdate && <i className="rail-dot upd" aria-hidden="true" />}
      </button>
    );
  };

  return (
    <aside className="rail glass" aria-label="Папки и разделы">
      <div className="rail-brand" title="WBS Mail">
        <span className="mark brand">
          <LogoMark size={42} variant={logo} />
        </span>
      </div>
      <nav className="rail-nav" aria-label="Почта">
        {FOLDER_ITEMS.map((item) => {
          const active = tab === "mail" && role === item.role;
          const label = roleLabel(item.role);
          return (
            <button
              key={item.role}
              type="button"
              className={`rail-item${active ? " active" : ""}`}
              data-tip={label}
              aria-label={label}
              aria-current={active ? "page" : undefined}
              onClick={() => onSelectRole(item.role)}
            >
              <Icon
                name={item.icon}
                size={19}
                filled={item.role === "flagged"}
                strokeWidth={item.role === "flagged" ? 1.5 : 1.9}
              />
              {item.role === "inbox" && unreadInbox > 0 && (
                <span className="rail-badge" aria-hidden="true">
                  {unreadInbox > 99 ? "99+" : unreadInbox}
                </span>
              )}
            </button>
          );
        })}
        <span className="rail-sep" aria-hidden="true" />
        {pageItem("whatsnew", "sparkles", "Что нового")}
        {pageItem("settings", "settings", "Настройки")}
        {pageItem("about", "info", "О программе")}
      </nav>
      <button
        type="button"
        className="rail-fab"
        data-tip="Написать письмо"
        aria-label="Написать письмо"
        onClick={onCompose}
      >
        <Icon name="plus" size={20} strokeWidth={2.1} />
      </button>
    </aside>
  );
}

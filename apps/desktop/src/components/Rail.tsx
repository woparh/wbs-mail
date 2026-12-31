import { useEffect, useRef, useState } from "react";
import type { FolderRole } from "../types";
import { Icon, LogoMark, type IconName } from "../icons";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";
import { roleLabel } from "../format";

export type HubTab = "mail" | "whatsnew" | "settings" | "about";

const FOLDER_ITEMS: Array<{ role: FolderRole; icon: IconName; optional?: boolean }> = [
  { role: "inbox", icon: "inbox" },
  { role: "flagged", icon: "star", optional: true },
  { role: "sent", icon: "send" },
  { role: "drafts", icon: "draft", optional: true },
  { role: "archive", icon: "archive", optional: true },
  { role: "trash", icon: "trash", optional: true },
];

/** Folders that stay in the compact phone dock; the rest live in «Ещё». */
const MORE_ROLES: FolderRole[] = ["flagged", "drafts", "archive", "trash"];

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
  /** A dialog/compose/drop overlay is on top: the dock is hidden and the «Ещё» sheet must close. */
  overlayOpen?: boolean;
  /** A letter is open: on a phone the dock is hidden, so its «Ещё» sheet must close as well. */
  readerOpen?: boolean;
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
  overlayOpen = false,
  readerOpen = false,
}: RailProps) {
  const [moreOpen, setMoreOpen] = useState(false);
  const moreBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (overlayOpen || readerOpen) setMoreOpen(false);
  }, [overlayOpen, readerOpen]);

  useEffect(() => {
    if (!moreOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setMoreOpen(false);
        moreBtnRef.current?.focus();
      }
    };
    // Android hardware Back closes the sheet instead of switching tabs or leaving the app.
    const onBack = (event: Event) => {
      event.preventDefault();
      setMoreOpen(false);
      moreBtnRef.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [moreOpen]);

  // The «Ещё» sheet belongs to the phone dock only: close it when the window grows back.
  useEffect(() => {
    const mq = window.matchMedia(
      "(max-width: 780px), (max-height: 520px) and (orientation: landscape)",
    );
    const onChange = () => {
      if (!mq.matches) setMoreOpen(false);
    };
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  const moreActive =
    tab === "whatsnew" || tab === "about" || (tab === "mail" && MORE_ROLES.includes(role));

  const selectRole = (next: FolderRole) => {
    setMoreOpen(false);
    onSelectRole(next);
  };
  const selectTab = (next: HubTab) => {
    setMoreOpen(false);
    onTabChange(next);
  };
  const compose = () => {
    setMoreOpen(false);
    onCompose();
  };

  const pageItem = (id: HubTab, icon: IconName, label: string, optional = false) => {
    const active = tab === id;
    return (
      <button
        key={id}
        type="button"
        className={`rail-item${active ? " active" : ""}${optional ? " optional" : ""}`}
        data-tip={label}
        aria-label={label}
        aria-current={active ? "page" : undefined}
        onClick={() => selectTab(id)}
      >
        <Icon name={icon} size={19} strokeWidth={1.9} />
        {id === "whatsnew" && hasWhatsNew && <i className="rail-dot" aria-hidden="true" />}
        {id === "about" && hasUpdate && <i className="rail-dot upd" aria-hidden="true" />}
      </button>
    );
  };

  return (
    <>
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
                className={`rail-item${active ? " active" : ""}${item.optional ? " optional" : ""}`}
                data-tip={label}
                aria-label={label}
                aria-current={active ? "page" : undefined}
                onClick={() => selectRole(item.role)}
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
          {pageItem("whatsnew", "sparkles", "Что нового", true)}
          {pageItem("settings", "settings", "Настройки")}
          {pageItem("about", "info", "О программе", true)}
          {/* Phone dock only: the remaining folders and pages live in this sheet. */}
          <button
            ref={moreBtnRef}
            type="button"
            className={`rail-item rail-more${moreActive ? " active" : ""}${moreOpen ? " open" : ""}`}
            data-tip="Ещё"
            aria-label="Ещё"
            aria-controls="rail-more-menu"
            aria-expanded={moreOpen}
            onClick={() => setMoreOpen((open) => !open)}
          >
            <Icon name="more" size={19} strokeWidth={2.2} />
          </button>
        </nav>
        <button
          type="button"
          className="rail-fab"
          data-tip="Написать письмо"
          aria-label="Написать письмо"
          onClick={compose}
        >
          <Icon name="plus" size={20} strokeWidth={2.1} />
        </button>
      </aside>

      {moreOpen && (
        <>
          <div className="rail-more-back" aria-hidden="true" onClick={() => setMoreOpen(false)} />
          <nav id="rail-more-menu" className="rail-more-menu glass" aria-label="Дополнительные разделы">
            {FOLDER_ITEMS.filter((item) => item.optional).map((item) => {
              const active = tab === "mail" && role === item.role;
              return (
                <button
                  key={item.role}
                  type="button"
                  className={`rail-more-item${active ? " active" : ""}`}
                  aria-current={active ? "page" : undefined}
                  onClick={() => selectRole(item.role)}
                >
                  <Icon
                    name={item.icon}
                    size={18}
                    filled={item.role === "flagged"}
                    strokeWidth={item.role === "flagged" ? 1.5 : 1.9}
                  />
                  <span>{roleLabel(item.role)}</span>
                </button>
              );
            })}
            <span className="rail-more-sep" aria-hidden="true" />
            <button
              type="button"
              className={`rail-more-item${tab === "whatsnew" ? " active" : ""}`}
              aria-current={tab === "whatsnew" ? "page" : undefined}
              onClick={() => selectTab("whatsnew")}
            >
              <Icon name="sparkles" size={18} strokeWidth={1.9} />
              <span>Что нового</span>
              {hasWhatsNew && <i className="rail-dot" aria-hidden="true" />}
            </button>
            <button
              type="button"
              className={`rail-more-item${tab === "about" ? " active" : ""}`}
              aria-current={tab === "about" ? "page" : undefined}
              onClick={() => selectTab("about")}
            >
              <Icon name="info" size={18} strokeWidth={1.9} />
              <span>О программе</span>
              {hasUpdate && <i className="rail-dot upd" aria-hidden="true" />}
            </button>
          </nav>
        </>
      )}
    </>
  );
}

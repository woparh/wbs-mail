import { useEffect, useRef, useState } from "react";
import type { AccountOverview } from "../types";
import { Icon } from "../icons";
import { ProviderLogo } from "./ProviderLogo";
import { plural, providerLabel } from "../format";

interface AccountMenuProps {
  accounts: AccountOverview[];
  /** Total unread across every mailbox; derived from `accounts` when omitted. */
  totalUnread?: number;
  accountFilter: string | null;
  onAccountFilter: (accountId: string | null) => void;
  /**
   * `topbar` — the compact strip on wide Windows windows;
   * `narrow` — the single button above the search on phones and narrow windows.
   */
  variant: "topbar" | "narrow";
}

/**
 * One compact mailbox picker with a dropdown of every account: colour, service, full address
 * and unread count, plus «Все ящики». Replaces both the squeezed pill row in the desktop top
 * bar and the tall horizontal mailbox strip on phones.
 */
export function AccountMenu({
  accounts,
  totalUnread,
  accountFilter,
  onAccountFilter,
  variant,
}: AccountMenuProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const allUnread = totalUnread ?? accounts.reduce((sum, item) => sum + item.unread, 0);
  const activeOverview =
    accountFilter !== null
      ? (accounts.find((item) => item.account.id === accountFilter) ?? null)
      : null;

  // Close the mailbox menu on outside click, Escape or Android system back;
  // close it if the selected mailbox is gone.
  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setMenuOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenuOpen(false);
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      setMenuOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [menuOpen]);

  useEffect(() => {
    if (accountFilter !== null && !accounts.some((item) => item.account.id === accountFilter)) {
      setMenuOpen(false);
    }
  }, [accounts, accountFilter]);

  const pickAccount = (accountId: string | null) => {
    onAccountFilter(accountId);
    setMenuOpen(false);
  };

  const triggerUnread = activeOverview ? activeOverview.unread : allUnread;
  const triggerName = activeOverview
    ? activeOverview.account.email || providerLabel(activeOverview.account.provider)
    : "Все ящики";
  const triggerTitle = activeOverview
    ? `${activeOverview.account.display_name} · ${providerLabel(activeOverview.account.provider)} · ${activeOverview.account.email}`
    : "Выбрать почтовый ящик";

  const rootClass = variant === "topbar" ? "topbar-accounts" : "narrow-accounts";
  const buttonClass =
    variant === "topbar"
      ? `topbar-pill topbar-accounts-btn ${menuOpen ? "open" : ""}`
      : `acct-pill narrow-accounts-btn ${menuOpen ? "open" : ""}`;
  const nameClass = variant === "topbar" ? "topbar-pill-name" : "narrow-accounts-name";

  return (
    <div className={rootClass} ref={menuRef}>
      <button
        type="button"
        className={buttonClass}
        onClick={() => setMenuOpen((value) => !value)}
        aria-haspopup="listbox"
        aria-expanded={menuOpen}
        title={triggerTitle}
      >
        {activeOverview ? (
          <ProviderLogo
            provider={activeOverview.account.provider}
            size={variant === "topbar" ? 16 : 18}
            className="topbar-logo"
          />
        ) : (
          <Icon name="users" size={13} />
        )}
        <span className={nameClass}>{triggerName}</span>
        {triggerUnread > 0 && <span className="topbar-badge">{triggerUnread}</span>}
        <Icon
          name="chevron-down"
          size={13}
          className={`topbar-chev${menuOpen ? " open" : ""}`}
        />
      </button>

      {menuOpen && (
        <div className="topbar-menu" role="listbox" aria-label="Фильтр по ящику">
          <button
            type="button"
            role="option"
            aria-selected={accountFilter === null}
            className={`topbar-menu-item ${accountFilter === null ? "active" : ""}`}
            onClick={() => pickAccount(null)}
          >
            <span className="topbar-menu-ic" aria-hidden="true">
              <Icon name="users" size={14} />
            </span>
            <span className="topbar-menu-txt">
              <b>Все ящики</b>
              <small>
                {accounts.length} {plural(accounts.length, "ящик", "ящика", "ящиков")}
                {allUnread > 0
                  ? ` · ${allUnread} ${plural(allUnread, "непрочитанное", "непрочитанных", "непрочитанных")}`
                  : ""}
              </small>
            </span>
            {allUnread > 0 && <span className="topbar-badge">{allUnread}</span>}
          </button>
          <div className="topbar-menu-sep" role="presentation" />
          {accounts.map((item) => {
            const account = item.account;
            const active = accountFilter === account.id;
            return (
              <button
                key={account.id}
                type="button"
                role="option"
                aria-selected={active}
                className={`topbar-menu-item ${active ? "active" : ""}`}
                onClick={() => pickAccount(account.id)}
                title={`${account.display_name} · ${providerLabel(account.provider)} · ${account.email}`}
              >
                <span className="topbar-menu-ic" aria-hidden="true">
                  <ProviderLogo provider={account.provider} size={22} />
                </span>
                <span className="topbar-menu-txt">
                  <b>{providerLabel(account.provider)}</b>
                  <small>{account.email || account.display_name}</small>
                </span>
                {item.unread > 0 && <span className="topbar-badge">{item.unread}</span>}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

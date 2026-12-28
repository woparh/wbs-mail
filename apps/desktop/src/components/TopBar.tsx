import type { AccountOverview } from "../types";
import { Icon } from "../icons";
import { formatRelative } from "../format";
import { AccountMenu } from "./AccountMenu";

interface TopBarProps {
  accounts: AccountOverview[];
  totalUnread: number;
  accountFilter: string | null;
  onAccountFilter: (accountId: string | null) => void;
  syncing: boolean;
  onSync: () => void;
  outboxCount: number;
  version: string;
  now: Date;
  onConnect: () => void;
  realSupported: boolean;
  supportNote: string | null;
}

/**
 * Compact single-row strip that replaced the wide left sidebar on desktop: mailbox filter and
 * «Добавить ящик» (or the connect call to action on a fresh install) on the left, sync and
 * mailbox status on the right. Hidden on phones.
 *
 * The filter is a dropdown with every mailbox spelled out (service, full address, unread count):
 * a row of pills used to squeeze or cut addresses in half once several mailboxes were connected.
 */
export function TopBar({
  accounts,
  totalUnread,
  accountFilter,
  onAccountFilter,
  syncing,
  onSync,
  outboxCount,
  version,
  now,
  onConnect,
  realSupported,
  supportNote,
}: TopBarProps) {
  const showAccounts = accounts.length > 0;
  const cachedTotal = accounts.reduce((sum, item) => sum + item.total, 0);
  const lastSynced = accounts.reduce<string | null>((latest, item) => {
    if (!item.last_synced_at) return latest;
    if (!latest || new Date(item.last_synced_at) > new Date(latest)) return item.last_synced_at;
    return latest;
  }, null);

  return (
    <div className="topbar panel" role="region" aria-label="Почта и синхронизация">
      <div className="topbar-left">
        {showAccounts ? (
          <>
            <AccountMenu
              variant="topbar"
              accounts={accounts}
              totalUnread={totalUnread}
              accountFilter={accountFilter}
              onAccountFilter={onAccountFilter}
            />
            {realSupported && (
              <button
                type="button"
                className="btn ghost topbar-btn"
                onClick={onConnect}
                title="Подключить ещё один почтовый ящик"
              >
                <Icon name="plus" size={14} />
                <span>Добавить ящик</span>
              </button>
            )}
          </>
        ) : (
          <button
            type="button"
            className="btn accounts-connect-btn topbar-connect"
            onClick={onConnect}
            title={
              realSupported
                ? "Подключить почтовый ящик"
                : (supportNote ?? "На этой платформе подключение пока недоступно")
            }
          >
            <Icon name={realSupported ? "plus" : "shield"} size={14} />
            <span>{realSupported ? "Подключить почту" : "Почему недоступно?"}</span>
          </button>
        )}
      </div>

      {showAccounts && (
        <div className="topbar-right">
          <span className="topbar-stat" title="Непрочитанных писем">
            <Icon name="mail" size={13} />
            <span>{totalUnread}</span>
          </span>
          <span className="topbar-stat topbar-stat-muted" title="Писем в локальном кеше">
            <Icon name="layers" size={13} />
            <span>{cachedTotal}</span>
          </span>
          {outboxCount > 0 && (
            <span className="topbar-stat topbar-stat-warn" title="Письма в очереди отправки">
              <Icon name="send" size={13} />
              <span>{outboxCount} в очереди</span>
            </span>
          )}
          <button
            type="button"
            className="btn ghost topbar-btn topbar-sync"
            onClick={onSync}
            disabled={syncing}
            title={`Синхронизировать все ящики · WBS Mail ${version}`}
          >
            <Icon name="refresh" size={14} className={syncing ? "spin" : undefined} />
            <span>{syncing ? "Синхронизация…" : "Синхронизировать"}</span>
          </button>
          <span className="topbar-updated" title={`WBS Mail ${version}`}>
            Обновлено {formatRelative(lastSynced, now)}
          </span>
        </div>
      )}
    </div>
  );
}

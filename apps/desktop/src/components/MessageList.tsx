import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import {
  NAV_ROLES,
  type AccountOverview,
  type FolderRole,
  type InboxPage,
  type MessageSummary,
} from "../types";
import type { NotificationPermissionState } from "../platform";
import { Icon, type IconName } from "../icons";
import {
  displaySenderName,
  formatListDate,
  plural,
  providerLabel,
  roleLabel,
} from "../format";
import { ProviderLogo } from "./ProviderLogo";

export type ListFilter = "all" | "unread" | "flagged";

/** Actions applied to every selected letter in one go. */
export type BulkMailAction = "read" | "unread" | "archive" | "trash";

const ROLE_ICONS: Record<string, IconName> = {
  inbox: "inbox",
  flagged: "star",
  sent: "send",
  drafts: "draft",
  archive: "archive",
  junk: "spam",
  trash: "trash",
  all: "mail",
  other: "mail",
};

interface MessageListProps {
  role: FolderRole;
  onRoleChange: (role: FolderRole) => void;
  page: InboxPage | null;
  loading: boolean;
  loadingMore: boolean;
  error: string | null;
  selectedId: number | null;
  filter: ListFilter;
  onFilterChange: (filter: ListFilter) => void;
  search: string;
  onSearchChange: (value: string) => void;
  collapseThreads: boolean;
  onToggleCollapse: () => void;
  onSelect: (message: MessageSummary) => void;
  onToggleStar: (message: MessageSummary) => void;
  onBulkAction: (action: BulkMailAction, messages: MessageSummary[]) => void | Promise<void>;
  onLoadMore: () => void;
  accounts: AccountOverview[];
  accountFilter: string | null;
  onAccountFilter: (accountId: string | null) => void;
  /** Provider chips and per-message provider labels appear only once real mailboxes are added. */
  showAccounts: boolean;
  now: Date;
  notifPermission: NotificationPermissionState | "unsupported";
  onFixNotifications: () => void;
}

export function MessageList({
  role,
  onRoleChange,
  page,
  loading,
  loadingMore,
  error,
  selectedId,
  filter,
  onFilterChange,
  search,
  onSearchChange,
  collapseThreads,
  onToggleCollapse,
  onSelect,
  onToggleStar,
  onBulkAction,
  onLoadMore,
  accounts,
  accountFilter,
  onAccountFilter,
  showAccounts,
  now,
  notifPermission,
  onFixNotifications,
}: MessageListProps) {
  const total = page?.total ?? 0;
  const countWord = collapseThreads
    ? plural(total, "беседа", "беседы", "бесед")
    : plural(total, "письмо", "письма", "писем");
  const items = page?.items ?? [];

  // Multi-select mode: pick letters with checkboxes and apply one action to all of them.
  const [selecting, setSelecting] = useState(false);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [bulkBusy, setBulkBusy] = useState(false);
  const pickedMessages = items.filter((message) => picked.has(message.id));
  const allPicked = items.length > 0 && pickedMessages.length === items.length;
  const pageItems = page?.items;

  useEffect(() => {
    setPicked(new Set());
    setSelecting(false);
  }, [role, filter, search, accountFilter]);

  useEffect(() => {
    if (!pageItems) return;
    setPicked((previous) => {
      if (previous.size === 0) return previous;
      const ids = new Set(pageItems.map((message) => message.id));
      const next = new Set([...previous].filter((id) => ids.has(id)));
      return next.size === previous.size ? previous : next;
    });
  }, [pageItems]);

  const togglePick = (id: number) => {
    setPicked((previous) => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };
  const toggleSelectMode = () => {
    setSelecting((value) => !value);
    setPicked(new Set());
  };
  const toggleSelectAll = () => {
    setPicked(allPicked ? new Set() : new Set(items.map((message) => message.id)));
  };
  const runBulk = async (action: BulkMailAction) => {
    if (bulkBusy || pickedMessages.length === 0) return;
    setBulkBusy(true);
    try {
      await onBulkAction(action, pickedMessages);
    } finally {
      setBulkBusy(false);
      setPicked(new Set());
      setSelecting(false);
    }
  };

  // Phones hide the sidebar and the optional rail buttons, so the folder title becomes
  // a folder picker (Sent, Drafts, Spam and Trash would otherwise be unreachable).
  const [folderOpen, setFolderOpen] = useState(false);
  const folderRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setFolderOpen(false);
  }, [role]);

  useEffect(() => {
    if (!folderOpen) return;
    const onPointer = (event: MouseEvent) => {
      if (folderRef.current && !folderRef.current.contains(event.target as Node)) {
        setFolderOpen(false);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setFolderOpen(false);
    };
    const onBack = (event: Event) => {
      event.preventDefault();
      setFolderOpen(false);
    };
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    window.addEventListener("wbs:back", onBack);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("wbs:back", onBack);
    };
  }, [folderOpen]);

  const onRowKey = (event: ReactKeyboardEvent<HTMLDivElement>, message: MessageSummary) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onSelect(message);
    }
  };

  return (
    <main className="panel center" aria-label="Список писем">
      <div className="list-toolbar">
        <div className={`list-title-row${selecting ? " selecting" : ""}`}>
          <div className="list-title">
            <h2>{roleLabel(role)}</h2>
            <div className="folder-picker" ref={folderRef}>
              <button
                type="button"
                className="folder-trigger"
                onClick={() => setFolderOpen((open) => !open)}
                aria-haspopup="menu"
                aria-expanded={folderOpen}
                aria-label={`Папка: ${roleLabel(role)}. Открыть список папок`}
                title="Выбрать папку"
              >
                <Icon name="folder" size={19} />
                <span>{roleLabel(role)}</span>
                <Icon name="chevron-down" size={15} strokeWidth={2.2} />
              </button>
              {folderOpen && (
                <div className="folder-menu panel" role="menu" aria-label="Папки">
                  {NAV_ROLES.map((item) => {
                    const active = role === item;
                    return (
                      <button
                        key={item}
                        type="button"
                        role="menuitemradio"
                        aria-checked={active}
                        className={`folder-item ${active ? "active" : ""}`}
                        onClick={() => {
                          setFolderOpen(false);
                          if (!active) onRoleChange(item);
                        }}
                      >
                        <Icon
                          name={ROLE_ICONS[item] ?? "mail"}
                          size={16}
                          filled={item === "flagged"}
                          strokeWidth={item === "flagged" ? 1.5 : 1.75}
                        />
                        <span>{roleLabel(item)}</span>
                        {active && <Icon name="check" size={14} strokeWidth={2.4} />}
                      </button>
                    );
                  })}
                  {notifPermission !== "granted" && notifPermission !== "unsupported" && (
                    <>
                      <span className="folder-divider" role="separator" />
                      <button
                        type="button"
                        role="menuitem"
                        className="folder-item folder-action"
                        onClick={() => {
                          setFolderOpen(false);
                          onFixNotifications();
                        }}
                      >
                        <Icon name="shield" size={16} />
                        <span>
                          {notifPermission === "prompt"
                            ? "Разрешить уведомления"
                            : "Включить уведомления"}
                        </span>
                      </button>
                    </>
                  )}
                </div>
              )}
            </div>
            <span className="list-count">
              {page ? `${total} ${countWord}` : "загрузка…"}
            </span>
          </div>
          <div className="list-title-actions">
            <button
              type="button"
              className={`chip-toggle ${selecting ? "on" : ""}`}
              onClick={toggleSelectMode}
              aria-pressed={selecting}
              title={selecting ? "Выйти из режима выбора" : "Выбрать несколько писем"}
            >
              <Icon name={selecting ? "x" : "check"} size={14} />
              <span>{selecting ? "Отмена" : "Выбрать"}</span>
            </button>
            <button
              type="button"
              className={`chip-toggle ${collapseThreads ? "on" : ""}`}
              onClick={onToggleCollapse}
              aria-pressed={collapseThreads}
              aria-label="Сворачивать письма в беседы"
              title="Сворачивать письма в беседы"
            >
              <Icon name="layers" size={14} />
              <span className="chip-label">Цепочки</span>
            </button>
          </div>
        </div>

        {showAccounts && accounts.length > 0 && (
          <div className="narrow-accounts" role="group" aria-label="Ящик">
            <button
              type="button"
              className={`acct-pill ${accountFilter === null ? "active" : ""}`}
              onClick={() => onAccountFilter(null)}
            >
              Все ящики
            </button>
            {accounts.map((item) => (
              <button
                key={item.account.id}
                type="button"
                className={`acct-pill ${accountFilter === item.account.id ? "active" : ""}`}
                onClick={() => onAccountFilter(item.account.id)}
              >
                <span
                  className="acct-dot"
                  style={{ background: item.account.color }}
                  aria-hidden="true"
                />
                {providerLabel(item.account.provider)}
              </button>
            ))}
          </div>
        )}

        <label className="search-field">
          <Icon name="search" size={16} />
          <input
            type="search"
            value={search}
            onChange={(event) => onSearchChange(event.target.value)}
            placeholder="Поиск по почте"
            aria-label="Поиск по почте"
            spellCheck={false}
          />
          {search && (
            <button
              type="button"
              className="search-clear"
              onClick={() => onSearchChange("")}
              aria-label="Очистить поиск"
            >
              <Icon name="x" size={14} />
            </button>
          )}
        </label>

        <div className="list-chips">
          <div className="segmented" role="group" aria-label="Фильтр писем">
            <FilterChip
              label="Все"
              active={filter === "all"}
              onClick={() => onFilterChange("all")}
            />
            <FilterChip
              label="Непрочитанные"
              active={filter === "unread"}
              onClick={() => onFilterChange("unread")}
            />
            <FilterChip
              label="С флагом"
              active={filter === "flagged"}
              onClick={() => onFilterChange("flagged")}
            />
          </div>
        </div>

        {selecting && (
          <div className="bulk-bar" role="group" aria-label="Массовые действия">
            <div className="bulk-head">
              <span className="bulk-count">
                Выбрано: {pickedMessages.length} из {items.length}
              </span>
              <button
                type="button"
                className="bulk-link"
                onClick={toggleSelectAll}
                disabled={items.length === 0 || bulkBusy}
              >
                {allPicked ? "Снять все" : `Выбрать все (${items.length})`}
              </button>
            </div>
            <div className="bulk-actions">
              <button
                type="button"
                className="btn sm"
                onClick={() => void runBulk("read")}
                disabled={pickedMessages.length === 0 || bulkBusy}
                title="Отметить выбранные письма прочитанными"
              >
                <Icon name="mail-open" size={13} />
                Прочитано
              </button>
              <button
                type="button"
                className="btn sm"
                onClick={() => void runBulk("unread")}
                disabled={pickedMessages.length === 0 || bulkBusy}
                title="Отметить выбранные письма непрочитанными"
              >
                <Icon name="mail" size={13} />
                Непрочитано
              </button>
              {role !== "archive" && role !== "trash" && (
                <button
                  type="button"
                  className="btn sm"
                  onClick={() => void runBulk("archive")}
                  disabled={pickedMessages.length === 0 || bulkBusy}
                  title="Переместить выбранные письма в архив"
                >
                  <Icon name="archive" size={13} />
                  В архив
                </button>
              )}
              <button
                type="button"
                className={`btn sm${role === "trash" ? " bulk-danger" : ""}`}
                onClick={() => void runBulk("trash")}
                disabled={pickedMessages.length === 0 || bulkBusy}
                title={
                  role === "trash"
                    ? "Удалить выбранные письма навсегда"
                    : "Переместить выбранные письма в корзину"
                }
              >
                <Icon name="trash" size={13} />
                {role === "trash" ? "Удалить навсегда" : "В корзину"}
              </button>
              {bulkBusy && (
                <span className="bulk-busy" role="status">
                  <Icon name="spinner" size={14} className="spin" /> Выполняем…
                </span>
              )}
            </div>
          </div>
        )}
      </div>

      {error && (
        <div className="list-error" role="alert">
          <Icon name="alert" size={16} />
          <span>{error}</span>
        </div>
      )}

      <div
        className="list-scroll"
        role="listbox"
        aria-label={roleLabel(role)}
        aria-multiselectable={selecting || undefined}
      >
        {loading && !page && <ListSkeleton />}

        {!loading && page && items.length === 0 && (
          <div className="list-empty">
            <span className="empty-orb">
              <Icon name={ROLE_ICONS[role] ?? "mail"} size={26} />
            </span>
            <p className="empty-title">
              {search.trim() ? "Ничего не найдено" : "Здесь пока пусто"}
            </p>
            <p className="empty-sub">
              {search.trim()
                ? "Попробуйте изменить запрос или сбросить фильтры."
                : role === "inbox"
                  ? "Новые письма появятся после синхронизации."
                  : "В этой папке нет писем под выбранный фильтр."}
            </p>
          </div>
        )}

        {items.map((message) => {
          const unread = !message.flags.seen;
          const isActive = selectedId === message.id && !selecting;
          const isPicked = picked.has(message.id);
          const outgoing = message.mailbox_role === "sent" || message.mailbox_role === "drafts";
          const counterpart = outgoing && message.to.length > 0 ? message.to[0] : null;
          const senderName = counterpart
            ? `Кому: ${displaySenderName(counterpart)}`
            : displaySenderName(message.from);
          const providerStyle = { "--pcolor": message.account_color } as CSSProperties;
          const activate = () => {
            if (selecting) togglePick(message.id);
            else onSelect(message);
          };
          return (
            <div
              key={message.id}
              className={`msg ${isPicked ? "picked" : isActive ? "active" : ""} ${unread ? "unread" : ""}${selecting ? " selecting" : ""}`}
              role="option"
              aria-selected={selecting ? isPicked : isActive}
              tabIndex={0}
              onClick={activate}
              onKeyDown={(event) => {
                // Enter/Space on a nested button (the star) belongs to that button, not the row.
                if (event.target !== event.currentTarget) return;
                if (selecting && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault();
                  togglePick(message.id);
                } else {
                  onRowKey(event, message);
                }
              }}
            >
              {selecting && (
                <span className={`msg-check${isPicked ? " on" : ""}`} aria-hidden="true">
                  {isPicked && <Icon name="check" size={13} strokeWidth={2.6} />}
                </span>
              )}
              <span className="msg-avatar" style={providerStyle} aria-hidden="true">
                <ProviderLogo provider={message.provider} size={22} />
              </span>
              <div className="msg-main">
                <div className="msg-top">
                  <span className="msg-sender">{senderName}</span>
                  {showAccounts && (
                    <span className="msg-provider" style={{ color: message.account_color }}>
                      {providerLabel(message.provider)}
                    </span>
                  )}
                  <time className="msg-date" dateTime={message.date}>
                    {formatListDate(message.date, now)}
                  </time>
                </div>
                <div className="msg-subject-row">
                  {unread && <span className="msg-dot" aria-label="Непрочитанное" />}
                  <span className="msg-subject">{message.subject || "(без темы)"}</span>
                  {message.thread_count > 1 && (
                    <span
                      className="thread-chip"
                      title={`В беседе ${message.thread_count} ${plural(message.thread_count, "письмо", "письма", "писем")}`}
                    >
                      +{message.thread_count - 1}
                    </span>
                  )}
                </div>
                <div className="msg-bottom">
                  <span className="msg-snippet">{message.snippet || "Без текста"}</span>
                  {message.has_attachments && (
                    <span
                      className="msg-clip"
                      title={`Вложений: ${message.attachment_count}`}
                    >
                      <Icon name="paperclip" size={13} />
                      {message.attachment_count > 0 && <span>{message.attachment_count}</span>}
                    </span>
                  )}
                  <button
                    type="button"
                    className={`star-btn ${message.flags.flagged ? "on" : ""}`}
                    aria-label={message.flags.flagged ? "Снять флаг" : "Поставить флаг"}
                    aria-pressed={message.flags.flagged}
                    title={message.flags.flagged ? "Снять флаг" : "Поставить флаг"}
                    onClick={(event) => {
                      event.stopPropagation();
                      onToggleStar(message);
                    }}
                  >
                    <Icon name="star" size={16} filled={message.flags.flagged} />
                  </button>
                </div>
              </div>
            </div>
          );
        })}

        {page?.next_cursor && (
          <div className="list-more">
            <button
              type="button"
              className="btn ghost"
              onClick={onLoadMore}
              disabled={loadingMore}
            >
              {loadingMore && <Icon name="spinner" size={15} className="spin" />}
              <span>{loadingMore ? "Загружаем…" : "Показать ещё"}</span>
            </button>
          </div>
        )}
      </div>
    </main>
  );
}

function FilterChip({
  label,
  active,
  onClick,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`seg-chip ${active ? "active" : ""}`}
      onClick={onClick}
      aria-pressed={active}
    >
      {label}
    </button>
  );
}

function ListSkeleton() {
  return (
    <div className="skeleton-list" aria-hidden="true">
      {Array.from({ length: 6 }).map((_, index) => (
        <div className="msg-skeleton" key={index}>
          <span className="sk sk-avatar" />
          <div className="sk-lines">
            <span className="sk sk-line" style={{ width: "42%" }} />
            <span className="sk sk-line" style={{ width: "78%" }} />
            <span className="sk sk-line" style={{ width: "92%" }} />
          </div>
        </div>
      ))}
    </div>
  );
}

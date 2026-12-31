import type { Address, FolderRole, ProviderKind } from "./types";

export const ROLE_LABELS: Record<string, string> = {
  inbox: "Входящие",
  flagged: "Помеченные",
  sent: "Отправленные",
  drafts: "Черновики",
  archive: "Архив",
  junk: "Спам",
  trash: "Корзина",
  all: "Вся почта",
  other: "Папка",
};

export function roleLabel(role: FolderRole): string {
  return ROLE_LABELS[role] ?? "Папка";
}

export const PROVIDER_LABELS: Record<ProviderKind, string> = {
  gmail: "Gmail",
  yandex: "Яндекс Почта",
  vk_mail: "VK Mail",
  outlook: "Outlook",
  icloud: "iCloud",
  yahoo: "Yahoo",
  custom: "IMAP / SMTP",
};

export function providerLabel(provider: ProviderKind): string {
  return PROVIDER_LABELS[provider] ?? "Почта";
}

/** Russian plural helper: plural(5, "письмо", "письма", "писем") → "писем". */
export function plural(n: number, one: string, few: string, many: string): string {
  const mod10 = n % 10;
  const mod100 = n % 100;
  if (mod10 === 1 && mod100 !== 11) return one;
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return few;
  return many;
}

const MONTHS_SHORT = [
  "янв",
  "фев",
  "мар",
  "апр",
  "мая",
  "июн",
  "июл",
  "авг",
  "сен",
  "окт",
  "ноя",
  "дек",
];

function parseDate(value: string): Date {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? new Date() : date;
}

function sameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/** Compact timestamp for the message list: "18:57", "вчера", "27 дек", "27.12.25". */
export function formatListDate(value: string, now = new Date()): string {
  const date = parseDate(value);
  if (sameDay(date, now)) {
    return date.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  }
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (sameDay(date, yesterday)) return "вчера";
  if (date.getFullYear() === now.getFullYear()) {
    return `${date.getDate()} ${MONTHS_SHORT[date.getMonth()]}`;
  }
  return date.toLocaleDateString("ru-RU", { day: "2-digit", month: "2-digit", year: "2-digit" });
}

/** Full timestamp for the reading pane: "27 декабря 2026, 18:57". */
const MONTHS_GENITIVE = [
  "января",
  "февраля",
  "марта",
  "апреля",
  "мая",
  "июня",
  "июля",
  "августа",
  "сентября",
  "октября",
  "ноября",
  "декабря",
];

export function formatFullDate(value: string): string {
  const date = parseDate(value);
  const day = date.getDate();
  const month = MONTHS_GENITIVE[date.getMonth()];
  const time = date.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  const year = date.getFullYear();
  return `${day} ${month} ${year}, ${time}`;
}

/** Short timestamp for the phone reader: "28 дек, 13:31"; other years keep the year. */
export function formatCompactDate(value: string, now = new Date()): string {
  const date = parseDate(value);
  const time = date.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  if (date.getFullYear() === now.getFullYear()) {
    return `${date.getDate()} ${MONTHS_SHORT[date.getMonth()]}, ${time}`;
  }
  return `${date.toLocaleDateString("ru-RU", { day: "2-digit", month: "2-digit", year: "2-digit" })}, ${time}`;
}

/** Short relative "только что / 5 мин назад" for the sync status. */
export function formatRelative(value: string | null, now = new Date()): string {
  if (!value) return "ещё не синхронизировался";
  const date = parseDate(value);
  const diffSec = Math.max(0, Math.round((now.getTime() - date.getTime()) / 1000));
  if (diffSec < 45) return "только что";
  const diffMin = Math.round(diffSec / 60);
  if (diffMin < 60) return `${diffMin} ${plural(diffMin, "минуту", "минуты", "минут")} назад`;
  return formatListDate(value, now);
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 Б";
  if (bytes < 1024) return `${bytes} Б`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} КБ`;
  const mb = kb / 1024;
  return `${mb.toFixed(mb < 10 ? 1 : 0)} МБ`;
}

export function addressText(address: Address): string {
  return address.name?.trim() ? `${address.name} <${address.email}>` : address.email;
}

export function addressListText(list: Address[]): string {
  return list.map(addressText).join(", ");
}

/**
 * Parses a comma/semicolon separated recipient field. Accepts `user@example.com` and
 * `Имя <user@example.com>`. Returns addresses plus the list of invalid fragments.
 */
export function parseAddressField(input: string): { addresses: Address[]; invalid: string[] } {
  const addresses: Address[] = [];
  const invalid: string[] = [];
  const parts = input
    .split(/[,;\n]+/)
    .map((part) => part.trim())
    .filter(Boolean);
  const emailRe = /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/;
  for (const part of parts) {
    const angle = part.match(/^(.*?)<([^<>\s]+)>$/);
    if (angle) {
      const name = angle[1].trim().replace(/^"|"$/g, "");
      const email = angle[2].trim();
      if (emailRe.test(email)) {
        addresses.push({ name: name || null, email });
      } else {
        invalid.push(part);
      }
      continue;
    }
    if (emailRe.test(part)) {
      addresses.push({ name: null, email: part });
    } else {
      invalid.push(part);
    }
  }
  return { addresses, invalid };
}

export function displaySenderName(address: Address): string {
  return address.name?.trim() || address.email.split("@")[0] || address.email;
}

/** "сегодня" for dates on the current day, otherwise the short list form. */
export function isToday(value: string, now = new Date()): boolean {
  return sameDay(parseDate(value), now);
}

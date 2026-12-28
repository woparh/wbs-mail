import type { CSSProperties, ReactNode } from "react";
import type { ProviderKind } from "../types";
import { ProviderLogo } from "./ProviderLogo";

/**
 * Sender avatars for the message list and the reader.
 *
 * - Well-known mail services (Gmail, Яндекс, Mail.ru/VK, iCloud, Outlook, Yahoo) keep their
 *   brand mark, matched by the sender's domain — so mail from a Gmail address shows Gmail even
 *   when it arrives in a Yandex mailbox.
 * - Known senders get a brand-coloured tile with their monogram (Ozon, Сбер, Wildberries, …).
 * - Everyone else gets a deterministic coloured tile with initials (no network requests, no
 *   email hashes sent anywhere).
 */

const PALETTE = [
  "#be123c",
  "#c2410c",
  "#b45309",
  "#15803d",
  "#0f766e",
  "#0369a1",
  "#1d4ed8",
  "#4338ca",
  "#6d28d9",
  "#a21caf",
  "#be185d",
  "#475569",
];

type IconName = "telegram" | "youtube" | "avito";

interface Brand {
  bg: string;
  fg?: string;
  label?: string;
  icon?: IconName;
}

/** Mail services whose real logo is drawn by ProviderLogo. */
const MAIL_DOMAINS: Array<[string, ProviderKind]> = [
  ["gmail.com", "gmail"],
  ["googlemail.com", "gmail"],
  ["yandex.ru", "yandex"],
  ["yandex.com", "yandex"],
  ["yandex.by", "yandex"],
  ["yandex.kz", "yandex"],
  ["ya.ru", "yandex"],
  ["mail.ru", "vk_mail"],
  ["bk.ru", "vk_mail"],
  ["inbox.ru", "vk_mail"],
  ["list.ru", "vk_mail"],
  ["vk.com", "vk_mail"],
  ["vk.ru", "vk_mail"],
  ["icloud.com", "icloud"],
  ["me.com", "icloud"],
  ["mac.com", "icloud"],
  ["outlook.com", "outlook"],
  ["hotmail.com", "outlook"],
  ["live.com", "outlook"],
  ["msn.com", "outlook"],
  ["yahoo.com", "yahoo"],
  ["ymail.com", "yahoo"],
  ["yahoo.co.uk", "yahoo"],
];

/** Brand colours are dark enough for white lettering (>= 4.5:1); light tiles use a dark ink. */
const BRANDS: Record<string, Brand> = {
  "wopblockstudio.ru": { bg: "#6d28d9", label: "W" },
  "ozon.ru": { bg: "#005BFF", label: "O" },
  "ozon.com": { bg: "#005BFF", label: "O" },
  "wildberries.ru": { bg: "linear-gradient(135deg, #c2189b, #6d1b9a)", label: "WB" },
  "wb.ru": { bg: "linear-gradient(135deg, #c2189b, #6d1b9a)", label: "WB" },
  "sber.ru": { bg: "#17803a", label: "С" },
  "sberbank.ru": { bg: "#17803a", label: "С" },
  "sberbank.com": { bg: "#17803a", label: "С" },
  "tbank.ru": { bg: "#FFDD2D", fg: "#2e2600", label: "Т" },
  "tinkoff.ru": { bg: "#FFDD2D", fg: "#2e2600", label: "Т" },
  "alfabank.ru": { bg: "#D92D20", label: "А" },
  "vtb.ru": { bg: "#0A2896", label: "В" },
  "gosuslugi.ru": { bg: "#0D4CD3", label: "Г" },
  "pochta.ru": { bg: "#0041A5", label: "П" },
  "russianpost.ru": { bg: "#0041A5", label: "П" },
  "avito.ru": { bg: "#ffffff", icon: "avito" },
  "telegram.org": { bg: "#1F8FCC", icon: "telegram" },
  "t.me": { bg: "#1F8FCC", icon: "telegram" },
  "telegram.me": { bg: "#1F8FCC", icon: "telegram" },
  "github.com": { bg: "#24292F", label: "GH" },
  "gitlab.com": { bg: "#C2410C", label: "GL" },
  "youtube.com": { bg: "#E50914", icon: "youtube" },
  "twitch.tv": { bg: "#7C3AED", label: "T" },
  "discord.com": { bg: "#4752C4", label: "D" },
  "spotify.com": { bg: "#128A3E", label: "S" },
  "netflix.com": { bg: "#E50914", label: "N" },
  "aliexpress.ru": { bg: "#D92D20", label: "A" },
  "aliexpress.com": { bg: "#D92D20", label: "A" },
  "dns-shop.ru": { bg: "#0074B0", label: "Д" },
  "mvideo.ru": { bg: "#D92D20", label: "М" },
  "cdek.ru": { bg: "#008C44", label: "С" },
  "rzd.ru": { bg: "#C81E1E", label: "Р" },
  "mos.ru": { bg: "#0B5FBE", label: "М" },
  "rutube.ru": { bg: "#C81E1E", label: "R" },
  "kinopoisk.ru": { bg: "#C2410C", label: "К" },
  "2gis.ru": { bg: "#128A46", label: "2" },
  "steampowered.com": { bg: "#1B2838", label: "S" },
  "nalog.ru": { bg: "#0A2896", label: "Н" },
  "nalog.gov.ru": { bg: "#0A2896", label: "Н" },
};

function domainOf(email: string): string {
  const at = email.lastIndexOf("@");
  if (at < 0) return "";
  return email
    .slice(at + 1)
    .trim()
    .toLowerCase()
    .replace(/\.+$/, "");
}

function matches(domain: string, key: string): boolean {
  return domain === key || domain.endsWith(`.${key}`);
}

function mailProvider(domain: string): ProviderKind | null {
  for (const [key, provider] of MAIL_DOMAINS) {
    if (matches(domain, key)) return provider;
  }
  return null;
}

function brandFor(domain: string): Brand | null {
  for (const [key, brand] of Object.entries(BRANDS)) {
    if (matches(domain, key)) return brand;
  }
  return null;
}

function letter(value: string): string {
  for (const ch of value) {
    if (/[\p{L}\p{N}]/u.test(ch)) return ch.toUpperCase();
  }
  return "";
}

/** «Иван Петров» → «ИП», «Ozon» → «O», без имени — первая буква адреса. */
export function senderInitials(name: string, email: string): string {
  const words = (name || "")
    .replace(/["'«»„“”()]/g, " ")
    .split(/\s+/)
    .filter((word) => /[\p{L}\p{N}]/u.test(word));
  if (words.length >= 2) {
    const first = letter(words[0]);
    const last = letter(words[words.length - 1]);
    if (first && last) return first + last;
  }
  if (words.length === 1) {
    const first = letter(words[0]);
    if (first) return first;
  }
  return letter((email || "").split("@")[0]) || "?";
}

/** Stable colour from the address: the same sender keeps the same tile on every device. */
export function senderColor(email: string): string {
  let hash = 2_166_136_261;
  for (const ch of (email || "").trim().toLowerCase()) {
    hash ^= ch.codePointAt(0) ?? 0;
    hash = Math.imul(hash, 16_777_619) >>> 0;
  }
  return PALETTE[hash % PALETTE.length];
}

function BrandIcon({ icon }: { icon: IconName }): ReactNode {
  if (icon === "telegram") {
    return (
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" focusable="false">
        <path fill="#fff" d="M20.8 3.6 2.9 10.4c-.9.4-.9 1.6 0 1.9l4.1 1.3 1.6 5c.3.8 1.3 1 1.8.4l2.2-2.3 4.4 3.2c.7.5 1.7.1 1.9-.8l2.8-14.2c.2-1-.8-1.8-1.9-1.3zM9.6 13.4l8.1-6.7-6.4 7.6-.3 3-1.4-3.9z" />
      </svg>
    );
  }
  if (icon === "youtube") {
    return (
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" focusable="false">
        <path fill="#fff" d="M9.4 7.6 16.6 12l-7.2 4.4z" />
      </svg>
    );
  }
  // Avito: four coloured dots on a white tile.
  return (
    <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" focusable="false">
      <circle cx="7.2" cy="7.2" r="3.6" fill="#FF6163" />
      <circle cx="16.8" cy="7.2" r="3.6" fill="#97CFE8" />
      <circle cx="7.2" cy="16.8" r="3.6" fill="#A169F7" />
      <circle cx="16.8" cy="16.8" r="3.6" fill="#5BE38A" />
    </svg>
  );
}

interface SenderAvatarProps {
  email: string;
  name: string;
  size?: number;
  className?: string;
}

/**
 * Renders the contents of an existing `.msg-avatar` / `.sender-avatar` tile: a brand mark for
 * mail services, a coloured monogram for known senders, or coloured initials for everyone else.
 */
export function SenderAvatar({ email, name, size = 22, className }: SenderAvatarProps) {
  const domain = domainOf(email);
  const provider = mailProvider(domain);
  if (provider) {
    return <ProviderLogo provider={provider} size={size} className={className} />;
  }
  const brand = brandFor(domain);
  if (brand) {
    const style: CSSProperties = { background: brand.bg, color: brand.fg ?? "#fff" };
    return (
      <span className={`avatar-mark${brand.label && brand.label.length > 1 ? " is-wide" : ""}${className ? ` ${className}` : ""}`} style={style} aria-hidden="true">
        {brand.icon ? <BrandIcon icon={brand.icon} /> : brand.label}
      </span>
    );
  }
  const label = senderInitials(name, email);
  return (
    <span
      className={`avatar-mark${label.length > 1 ? " is-wide" : ""}${className ? ` ${className}` : ""}`}
      style={{ background: senderColor(email) }}
      aria-hidden="true"
    >
      {label}
    </span>
  );
}

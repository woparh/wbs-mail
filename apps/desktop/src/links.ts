// Link recognition shared by the HTML sanitizer (linkify inside email text nodes) and the
// plain-text/translated reader. Email HTML often carries URLs as plain text (support letters,
// notifications), so they must become clickable links; only http(s) and mailto are recognised.

export interface TextLinkMatch {
  /** Index of the first character of the link in the source text. */
  start: number;
  /** Index right after the last character of the link. */
  end: number;
  /** Absolute URL (`http(s)://…` or `mailto:…`). */
  href: string;
}

const LINK_PATTERN = /(?:https?:\/\/|mailto:)[^\s<>"']+/gi;
const MAX_LINK_LENGTH = 2048;

/**
 * Drops sentence punctuation and unbalanced closing brackets that follow a URL. One linear pass:
 * a closing bracket belongs to the link only when the link has an opening bracket to pair with,
 * so a hostile "http://…" followed by thousands of ")" cannot freeze the reader.
 */
function trimLinkTail(url: string): string {
  let openParen = 0;
  let openSquare = 0;
  let openBrace = 0;
  let closeParen = 0;
  let closeSquare = 0;
  let closeBrace = 0;
  for (let i = 0; i < url.length; i += 1) {
    const ch = url[i];
    if (ch === "(") openParen += 1;
    else if (ch === ")") closeParen += 1;
    else if (ch === "[") openSquare += 1;
    else if (ch === "]") closeSquare += 1;
    else if (ch === "{") openBrace += 1;
    else if (ch === "}") closeBrace += 1;
  }
  let end = url.length;
  while (end > 0) {
    const ch = url[end - 1];
    if (ch === "." || ch === "," || ch === ";" || ch === ":" || ch === "!" || ch === "?") {
      end -= 1;
      continue;
    }
    if (ch === ")") {
      if (closeParen > openParen) {
        closeParen -= 1;
        end -= 1;
        continue;
      }
      break;
    }
    if (ch === "]") {
      if (closeSquare > openSquare) {
        closeSquare -= 1;
        end -= 1;
        continue;
      }
      break;
    }
    if (ch === "}") {
      if (closeBrace > openBrace) {
        closeBrace -= 1;
        end -= 1;
        continue;
      }
      break;
    }
    break;
  }
  return url.slice(0, end);
}

/** Finds clickable links in plain text. `mailtoLinks` can be turned off for HTML letters. */
export function findTextLinks(text: string, options?: { mailto?: boolean }): TextLinkMatch[] {
  const allowMailto = options?.mailto ?? true;
  const out: TextLinkMatch[] = [];
  LINK_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = LINK_PATTERN.exec(text)) !== null) {
    const raw = match[0];
    const isMailto = /^mailto:/i.test(raw);
    if (isMailto && !allowMailto) continue;
    const href = trimLinkTail(raw);
    if (href.length > MAX_LINK_LENGTH) continue;
    if (isMailto) {
      if (!/^mailto:[^\s]+/i.test(href)) continue;
    } else if (!/^https?:\/\/[^/\s]+/i.test(href)) {
      continue;
    }
    out.push({ start: match.index, end: match.index + href.length, href });
  }
  return out;
}

export interface TextPart {
  text: string;
  /** Present when the part is a clickable link. */
  href?: string;
}

/** Splits plain text into text and link parts for rendering as React nodes. */
export function splitTextLinks(text: string, options?: { mailto?: boolean }): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  for (const link of findTextLinks(text, options)) {
    if (link.start > last) parts.push({ text: text.slice(last, link.start) });
    parts.push({ text: text.slice(link.start, link.end), href: link.href });
    last = link.end;
  }
  if (last < text.length) parts.push({ text: text.slice(last) });
  return parts;
}

export interface MailtoDraft {
  to: string;
  cc: string;
  subject: string;
  body: string;
}

function decodePart(value: string): string {
  try {
    // RFC 6068: `+` is a literal plus in mailto fields, not a space.
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

/**
 * Parses `mailto:addr1,addr2?subject=…&cc=…&body=…` into compose fields. Returns `null` when the
 * address part is empty or the link is unreasonably long. Header injection characters are
 * stripped from the single-line fields; the body keeps its text.
 */
export function parseMailto(href: string): MailtoDraft | null {
  const raw = href.trim();
  if (!/^mailto:/i.test(raw) || raw.length > 8000) return null;
  const rest = raw.slice(raw.indexOf(":") + 1);
  const queryAt = rest.indexOf("?");
  const addressPart = queryAt === -1 ? rest : rest.slice(0, queryAt);
  const query = queryAt === -1 ? "" : rest.slice(queryAt + 1);
  const cleanLine = (value: string) => value.replace(/[\r\n]+/g, " ").trim();
  const to = addressPart
    .split(",")
    .map((part) => cleanLine(decodePart(part)))
    .filter(Boolean)
    .join(", ");
  if (!to) return null;
  const params = new Map<string, string>();
  for (const pair of query.split("&")) {
    if (!pair) continue;
    const eq = pair.indexOf("=");
    const key = decodePart(eq === -1 ? pair : pair.slice(0, eq)).toLowerCase();
    const value = eq === -1 ? "" : decodePart(pair.slice(eq + 1));
    if (["subject", "body", "cc"].includes(key) && !params.has(key)) {
      params.set(key, value.slice(0, 4000));
    }
  }
  const cc = (params.get("cc") ?? "")
    .split(",")
    .map((part) => cleanLine(part))
    .filter(Boolean)
    .join(", ");
  return {
    to: to.slice(0, 1000),
    cc: cc.slice(0, 1000),
    subject: cleanLine(params.get("subject") ?? "").slice(0, 500),
    body: (params.get("body") ?? "").slice(0, 4000),
  };
}

// Email HTML is hostile input. Messages are rendered inside a sandboxed iframe
// (`sandbox="allow-same-origin"`, no scripts/forms/popups/navigation) and the HTML is
// additionally rebuilt from an allow-list before it ever reaches the iframe document.
//
// Layout and colours matter for readability: a stripped `<style>` block or a dropped `<body>`
// background made white-on-white and black-on-dark letters unreadable. Safe CSS is therefore kept
// (with `url()` limited to http(s)/cid/data images), body background/colour attributes survive and
// HTML letters keep their own light "paper" instead of taking the colour of the app theme. Remote
// and `cid:` pictures are resolved asynchronously to `data:` URLs by `resolveEmail`; until they
// arrive (or when they cannot be loaded) a compact placeholder of the same size keeps the table
// layout intact.

import { findTextLinks } from "./links";

const ALLOWED_TAGS = new Set([
  "a",
  "abbr",
  "address",
  "article",
  "aside",
  "b",
  "blockquote",
  "br",
  "caption",
  "center",
  "cite",
  "code",
  "col",
  "colgroup",
  "dd",
  "del",
  "div",
  "dl",
  "dt",
  "em",
  "figcaption",
  "figure",
  "font",
  "footer",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "header",
  "hr",
  "i",
  "img",
  "ins",
  "kbd",
  "li",
  "main",
  "mark",
  "ol",
  "p",
  "pre",
  "q",
  "s",
  "section",
  "small",
  "span",
  "strike",
  "strong",
  "sub",
  "sup",
  "table",
  "tbody",
  "td",
  "tfoot",
  "th",
  "thead",
  "tr",
  "u",
  "ul",
  "wbr",
]);

/** Elements removed together with their content. `<style>` is handled separately (see sanitizeCss). */
const DROP_TAGS =
  "script, iframe, frame, frameset, object, embed, applet, link, meta, base, form, input, button, textarea, select, option, optgroup, svg, math, video, audio, source, track, canvas, noscript, template, dialog, portal";

/** Attributes that are safe to keep (everything else, including every `on*`, is dropped). */
const ALLOWED_ATTRS = new Set([
  "style",
  "class",
  "id",
  "title",
  "dir",
  "lang",
  "role",
  "align",
  "valign",
  "width",
  "height",
  "bgcolor",
  "background",
  "color",
  "face",
  "size",
  "cellpadding",
  "cellspacing",
  "border",
  "colspan",
  "rowspan",
  "nowrap",
  "alt",
  "href",
  "src",
  "start",
  "type",
  "value",
  "span",
]);

const SAFE_HREF = /^(https?:\/\/|mailto:|tel:)/i;
const SAFE_DATA_IMAGE = /^data:image\/(png|jpe?g|gif|webp|bmp|avif);base64,[a-z0-9+/=\s]+$/i;
const SAFE_HTTP_IMAGE = /^https?:\/\/\S+$/i;
const DANGEROUS_CSS =
  /expression\s*\(|javascript\s*:|vbscript\s*:|@import|behavior\s*:|-moz-binding|position\s*:\s*(?:fixed|sticky)/i;
const MAX_EMAIL_CSS = 400_000;
const MAX_STYLE_LENGTH = 20_000;
const MAX_DECLARATION_LENGTH = 4_000;

/**
 * Linear-time `url(...)` rewriter. A lazy regex over repeated `url(url(...` without a closing
 * bracket is quadratic and could freeze the UI on a hostile letter, so urls are scanned by hand.
 * `replace` receives the raw URL text; quoted urls must be followed by their quote and `)`.
 */
function rewriteCssUrls(text: string, replace: (url: string) => string): string {
  if (!/url\(/i.test(text)) return text;
  const lower = text.toLowerCase();
  let out = "";
  let i = 0;
  while (i < text.length) {
    const start = lower.indexOf("url(", i);
    if (start === -1) {
      out += text.slice(i);
      break;
    }
    // `myurl(` is a different function name, not a url() token.
    if (start > 0 && /[a-z0-9_-]/.test(text[start - 1])) {
      out += text.slice(i, start + 4);
      i = start + 4;
      continue;
    }
    out += text.slice(i, start);
    let j = start + 4;
    while (j < text.length && /\s/.test(text[j])) j += 1;
    const quote = text[j] === '"' || text[j] === "'" ? text[j] : null;
    if (quote) {
      const endQuote = text.indexOf(quote, j + 1);
      if (endQuote === -1) {
        out += "none";
        i = start + 4;
        continue;
      }
      let k = endQuote + 1;
      while (k < text.length && /\s/.test(text[k])) k += 1;
      if (text[k] !== ")") {
        out += "none";
        i = start + 4;
        continue;
      }
      out += replace(text.slice(j + 1, endQuote).trim());
      i = k + 1;
    } else {
      const end = text.indexOf(")", j);
      if (end === -1) {
        out += "none";
        i = start + 4;
        continue;
      }
      out += replace(text.slice(j, end).trim());
      i = end + 1;
    }
  }
  return out;
}

const BODY_STYLE_ATTR_RE = /\bstyle="([^"]*)"/i;
const BLANK_PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

export interface SanitizedEmail {
  html: string;
  css: string;
  bodyAttrs: string;
}

/** Maps an image URL (`https://…`, `cid:…`) to a `data:` URL, or `null` while/if unavailable. */
export type ImageResolver = (src: string) => string | null;

/** True for image sources the message is allowed to reference. */
export function isSafeImageSrc(raw: string): boolean {
  const value = raw.trim();
  if (!value || value.length > 8192) return false;
  if (/^data:/i.test(value)) return SAFE_DATA_IMAGE.test(value);
  if (/^cid:/i.test(value)) return value.length > 4;
  if (/^https?:\/\//i.test(value)) return SAFE_HTTP_IMAGE.test(value);
  return false;
}

/** Splits a declaration list on `;` outside parentheses and quotes. */
function splitDeclarations(text: string): string[] {
  const parts: string[] = [];
  let current = "";
  let depth = 0;
  let quote: string | null = null;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (quote) {
      current += ch;
      if (ch === "\\" && i + 1 < text.length) {
        current += text[i + 1];
        i += 1;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      current += ch;
      continue;
    }
    if (ch === "(") depth += 1;
    if (ch === ")") depth = Math.max(0, depth - 1);
    if (ch === ";" && depth === 0) {
      parts.push(current);
      current = "";
    } else {
      current += ch;
    }
  }
  if (current.trim()) parts.push(current);
  return parts;
}

/** Replaces every `url(...)` that is not a safe image source with `none`. */
function sanitizeCssUrls(value: string): string {
  return rewriteCssUrls(value, (url) =>
    isSafeImageSrc(url) ? `url("${url.replace(/"/g, "%22")}")` : "none",
  );
}

function sanitizeStyle(style: string): string {
  const kept: string[] = [];
  for (const declaration of splitDeclarations(style.slice(0, MAX_STYLE_LENGTH))) {
    const trimmed = declaration.trim();
    if (!trimmed || !trimmed.includes(":") || trimmed.length > MAX_DECLARATION_LENGTH) continue;
    if (DANGEROUS_CSS.test(trimmed)) continue;
    if (/\\/.test(trimmed)) continue; // CSS escape tricks
    kept.push(sanitizeCssUrls(trimmed));
  }
  return kept.join("; ");
}

function sanitizeDeclarations(body: string): string {
  const kept: string[] = [];
  for (const declaration of splitDeclarations(body)) {
    const trimmed = declaration.trim();
    if (!trimmed || !trimmed.includes(":") || trimmed.length > MAX_DECLARATION_LENGTH) continue;
    if (DANGEROUS_CSS.test(trimmed)) continue;
    if (/\\/.test(trimmed)) continue;
    kept.push(sanitizeCssUrls(trimmed));
  }
  return kept.join(";");
}

/**
 * Cleans one CSS block (a `<style>` sheet or the inside of an at-rule). Keeps normal rules and
 * media/supports/container/layer blocks with sanitized declarations; drops `@import`, `@font-face`,
 * `@keyframes`, `@page` and any unknown at-rule. `url()` is limited to safe image sources.
 */
function sanitizeCssBlock(css: string, depth: number): string {
  let out = "";
  let i = 0;
  const n = css.length;
  while (i < n) {
    let quote: string | null = null;
    let j = i;
    while (j < n) {
      const ch = css[j];
      if (quote) {
        if (ch === "\\") {
          j += 2;
          continue;
        }
        if (ch === quote) quote = null;
      } else if (ch === '"' || ch === "'") quote = ch;
      else if (ch === "{" || ch === ";") break;
      j += 1;
    }
    if (j >= n) break;
    const prelude = css.slice(i, j).trim();
    if (css[j] === ";") {
      // Statement at-rule without a block (@import, @charset, @namespace): always dropped.
      i = j + 1;
      continue;
    }
    const bodyStart = j + 1;
    let level = 1;
    let k = bodyStart;
    quote = null;
    while (k < n && level > 0) {
      const ch = css[k];
      if (quote) {
        if (ch === "\\") {
          k += 2;
          continue;
        }
        if (ch === quote) quote = null;
      } else if (ch === '"' || ch === "'") quote = ch;
      else if (ch === "{") level += 1;
      else if (ch === "}") level -= 1;
      k += 1;
    }
    const body = css.slice(bodyStart, level === 0 ? k - 1 : k).trim();
    i = k;
    if (!prelude) continue;
    if (prelude.startsWith("@")) {
      const name = (prelude.match(/^@([a-z-]+)/i)?.[1] ?? "").toLowerCase();
      if (["media", "supports", "container", "layer"].includes(name) && depth < 4) {
        const inner = sanitizeCssBlock(body, depth + 1);
        if (inner) out += `${prelude}{${inner}}`;
      }
      continue;
    }
    const declarations = sanitizeDeclarations(body);
    if (declarations) out += `${prelude}{${declarations}}`;
  }
  return out;
}

/** Drops active/remote constructs from a `<style>` sheet but keeps layout and colour rules. */
export function sanitizeCss(raw: string): string {
  if (!raw.trim()) return "";
  const css = raw.slice(0, MAX_EMAIL_CSS).replace(/\/\*[\s\S]*?\*\//g, "");
  // Never allow the sanitized sheet to close its own <style> element.
  return sanitizeCssBlock(css, 0)
    .trim()
    .replace(/<\/(style)/gi, "<\\/$1");
}

function limitedClass(value: string, max: number): string {
  return value.replace(/[^a-zA-Z0-9_\-\s]/g, "").slice(0, max).trim();
}

function validColor(value: string): boolean {
  const v = value.trim();
  return /^#[0-9a-f]{3,8}$/i.test(v) || /^[a-z]{3,20}$/i.test(v);
}

/** Keeps the background/colour attributes of `<body>` (they used to be lost with body.innerHTML). */
function collectBodyAttrs(body: HTMLElement): string {
  const styles: string[] = [];
  const inline = body.getAttribute("style");
  if (inline) {
    const cleaned = sanitizeStyle(inline);
    if (cleaned) styles.push(cleaned);
  }
  const bg = (body.getAttribute("bgcolor") ?? "").trim();
  if (validColor(bg)) styles.push(`background-color:${bg}`);
  const text = (body.getAttribute("text") ?? "").trim();
  if (validColor(text)) styles.push(`color:${text}`);
  const background = (body.getAttribute("background") ?? "").trim();
  if (isSafeImageSrc(background)) {
    styles.push(`background-image:url("${background.replace(/"/g, "%22")}")`);
  }
  const attrs: string[] = [];
  const cls = limitedClass(body.getAttribute("class") ?? "", 120);
  if (cls) attrs.push(`class="${cls}"`);
  const id = limitedClass(body.getAttribute("id") ?? "", 80).replace(/\s+/g, "");
  if (id) attrs.push(`id="${id}"`);
  if (styles.length) {
    attrs.push(`style="${styles.join("; ").replace(/"/g, "&quot;")}"`);
  }
  return attrs.join(" ");
}

/** Compact placeholder for a picture that can never be shown (SVG, file:, relative path, …). */
function createImagePlaceholder(doc: Document, original: Element, reason: string): HTMLElement {
  const placeholder = doc.createElement("span");
  placeholder.className = "wbs-img-blocked";
  placeholder.setAttribute("title", reason);
  const style = original.getAttribute("style");
  const parts: string[] = [];
  const width = (original.getAttribute("width") ?? "").trim();
  const height = (original.getAttribute("height") ?? "").trim();
  if (/^\d{1,4}$/.test(width)) parts.push(`width:${width}px`);
  if (/^\d{1,4}$/.test(height)) parts.push(`height:${height}px`);
  if (style) {
    const cleaned = sanitizeStyle(style);
    if (cleaned) parts.push(cleaned);
  }
  if (parts.length) placeholder.setAttribute("style", parts.join("; "));
  return placeholder;
}

function cleanDocument(doc: Document): SanitizedEmail {
  const cssParts: string[] = [];
  doc.querySelectorAll("style").forEach((el) => {
    if (cssParts.length < 20) cssParts.push(el.textContent ?? "");
    el.remove();
  });
  doc.querySelectorAll(DROP_TAGS).forEach((el) => el.remove());

  const body = doc.body;
  const bodyAttrs = collectBodyAttrs(body);
  const elements = Array.from(body.querySelectorAll("*"));
  for (const element of elements) {
    const tag = element.tagName.toLowerCase();
    if (!ALLOWED_TAGS.has(tag)) {
      // Unknown but harmless markup (e.g. <o:p> from Word): keep its text, drop the wrapper.
      element.replaceWith(...Array.from(element.childNodes));
      continue;
    }
    if (tag === "img") {
      const rawSrc = (element.getAttribute("src") ?? "").trim();
      if (!isSafeImageSrc(rawSrc)) {
        const reason = /^cid:/i.test(rawSrc)
          ? "встроенное изображение недоступно"
          : "внешнее изображение заблокировано";
        element.replaceWith(createImagePlaceholder(doc, element, reason));
        continue;
      }
    }
    for (const attr of Array.from(element.attributes)) {
      const name = attr.name.toLowerCase();
      if (!ALLOWED_ATTRS.has(name)) {
        element.removeAttribute(attr.name);
        continue;
      }
      if (name === "style") {
        const cleaned = sanitizeStyle(attr.value);
        if (cleaned) element.setAttribute("style", cleaned);
        else element.removeAttribute("style");
      } else if (name === "href") {
        if (tag !== "a" || !SAFE_HREF.test(attr.value.trim())) {
          element.removeAttribute("href");
        } else {
          element.setAttribute("href", attr.value.trim());
        }
      } else if (name === "src") {
        if (tag !== "img") element.removeAttribute("src");
      } else if (name === "background") {
        const url = attr.value.trim();
        if (isSafeImageSrc(url)) element.setAttribute("background", url);
        else element.removeAttribute("background");
      } else if (name === "class" || name === "id") {
        const cleaned = limitedClass(attr.value, name === "class" ? 120 : 80);
        if (cleaned) element.setAttribute(name, cleaned);
        else element.removeAttribute(name);
      } else if (
        (name === "width" ||
          name === "height" ||
          name === "colspan" ||
          name === "rowspan" ||
          name === "border" ||
          name === "cellpadding" ||
          name === "cellspacing" ||
          name === "size" ||
          name === "span") &&
        !/^\d{1,4}%?$/.test(attr.value.trim())
      ) {
        element.removeAttribute(attr.name);
      }
    }
    if (tag === "a" && element.hasAttribute("href")) {
      element.setAttribute("target", "_blank");
      element.setAttribute("rel", "noopener noreferrer nofollow");
    }
  }
  linkifyTextNodes(doc);
  return {
    html: body.innerHTML,
    css: cssParts.length ? sanitizeCss(cssParts.join("\n")) : "",
    bodyAttrs,
  };
}

/**
 * Turns bare `http(s)://…` URLs in the letter text into links (support letters and notifications
 * often send the address as plain text). Text inside existing links is left untouched; URLs that
 * are already inside `<a>` keep their original href.
 */
function linkifyTextNodes(doc: Document): void {
  const body = doc.body;
  if (!body) return;
  const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  while (walker.nextNode()) nodes.push(walker.currentNode as Text);
  for (const node of nodes) {
    const parent = node.parentElement;
    if (!parent || parent.closest("a")) continue;
    const text = node.nodeValue ?? "";
    const links = findTextLinks(text, { mailto: false });
    if (links.length === 0) continue;
    const fragment = doc.createDocumentFragment();
    let last = 0;
    for (const link of links) {
      if (link.start > last) fragment.append(doc.createTextNode(text.slice(last, link.start)));
      const anchor = doc.createElement("a");
      anchor.setAttribute("href", link.href);
      anchor.setAttribute("target", "_blank");
      anchor.setAttribute("rel", "noopener noreferrer nofollow");
      anchor.textContent = text.slice(link.start, link.end);
      fragment.append(anchor);
      last = link.end;
    }
    if (last < text.length) fragment.append(doc.createTextNode(text.slice(last)));
    node.replaceWith(fragment);
  }
}

/** Parses and sanitizes a message body: inner HTML, safe CSS and the body attributes. */
export function sanitizeEmail(raw: string): SanitizedEmail {
  if (!raw) return { html: "", css: "", bodyAttrs: "" };
  const doc = new DOMParser().parseFromString(raw, "text/html");
  if (!doc.body) return { html: "", css: "", bodyAttrs: "" };
  return cleanDocument(doc);
}

/** Returns sanitized inner HTML for the message body. */
export function sanitizeEmailHtml(raw: string): string {
  return sanitizeEmail(raw).html;
}

function extractUrls(text: string): string[] {
  const out: string[] = [];
  rewriteCssUrls(text, (url) => {
    if (url && isSafeImageSrc(url) && !/^data:/i.test(url) && !out.includes(url)) out.push(url);
    return "";
  });
  return out;
}

/** `bodyAttrs` is an HTML attribute string, so quotes inside its `style` are `&quot;`-escaped. */
function decodeBodyStyleValue(value: string): string {
  return value.replace(/&quot;|&#34;/g, '"').replace(/&amp;/g, "&");
}

function collectBodyImageSources(bodyAttrs: string): string[] {
  const match = bodyAttrs.match(BODY_STYLE_ATTR_RE);
  return match ? extractUrls(decodeBodyStyleValue(match[1])) : [];
}

/** Resolves `url()` inside the `<body style="…">` attribute and re-escapes the HTML entities. */
function resolveBodyAttrs(bodyAttrs: string, resolve: ImageResolver): string {
  return bodyAttrs.replace(BODY_STYLE_ATTR_RE, (_match, value: string) => {
    const resolved = resolveCssUrls(decodeBodyStyleValue(value), resolve)
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;");
    return `style="${resolved}"`;
  });
}

/** All non-data image sources (`https://…`, `cid:…`) an email references. */
export function collectImageSources(email: SanitizedEmail): string[] {
  const found: string[] = [];
  const add = (raw: string | null | undefined) => {
    const src = (raw ?? "").trim();
    if (!src || /^data:/i.test(src) || !isSafeImageSrc(src)) return;
    if (!found.includes(src)) found.push(src);
  };
  if (email.html) {
    const doc = new DOMParser().parseFromString(email.html, "text/html");
    doc.body?.querySelectorAll("img[src]").forEach((img) => add(img.getAttribute("src")));
    doc.body?.querySelectorAll("[background]").forEach((el) => add(el.getAttribute("background")));
    doc.body?.querySelectorAll("[style]").forEach((el) => {
      extractUrls(el.getAttribute("style") ?? "").forEach(add);
    });
  }
  extractUrls(email.css).forEach(add);
  collectBodyImageSources(email.bodyAttrs).forEach(add);
  return found;
}

function resolveCssUrls(css: string, resolve: ImageResolver): string {
  return rewriteCssUrls(css, (url) => {
    if (/^data:/i.test(url)) return `url("${url}")`;
    const data = resolve(url);
    return data ? `url("${data}")` : "none";
  });
}

/**
 * Produces the final document parts: every `img`/`background`/`url()` source is replaced by the
 * resolved `data:` URL, or by an empty same-size placeholder when it cannot be loaded. The outer
 * `<img>` stays in place so table layouts keep their columns instead of collapsing.
 */
export function resolveEmail(email: SanitizedEmail, resolve: ImageResolver): SanitizedEmail {
  const bodyAttrs = email.bodyAttrs ? resolveBodyAttrs(email.bodyAttrs, resolve) : "";
  const css = resolveCssUrls(email.css, resolve);
  if (!email.html) return { html: "", css, bodyAttrs };
  const doc = new DOMParser().parseFromString(email.html, "text/html");
  const body = doc.body;
  if (!body) return { html: email.html, css, bodyAttrs };
  body.querySelectorAll("img[src]").forEach((img) => {
    const raw = (img.getAttribute("src") ?? "").trim();
    if (/^data:/i.test(raw)) return;
    const data = resolve(raw);
    if (data) {
      img.setAttribute("src", data);
    } else {
      img.setAttribute("src", BLANK_PIXEL);
      img.classList.add("wbs-img-blocked");
      img.setAttribute("alt", "");
      img.setAttribute("title", "Изображение не загрузилось");
      // Keep the failed picture in its own compact box: the 1×1 blank pixel is square, so
      // `height:auto` would turn a wide `width="600" height="200"` image into a 600px square.
      const existing = img.getAttribute("style") ?? "";
      const extra: string[] = [];
      const attrW = (img.getAttribute("width") ?? "").trim();
      const attrH = (img.getAttribute("height") ?? "").trim();
      const hasW = /(?:^|;)\s*width\s*:/i.test(existing);
      const hasH = /(?:^|;)\s*height\s*:/i.test(existing);
      if (!hasW && /^\d{1,4}%?$/.test(attrW)) {
        extra.push(`width:${attrW.endsWith("%") ? attrW : `${attrW}px`}`);
      }
      if (!hasH && /^\d{1,4}%?$/.test(attrH)) {
        extra.push(`height:${attrH.endsWith("%") ? attrH : `${attrH}px`}`);
      }
      if (extra.length) {
        img.setAttribute("style", existing ? `${existing}; ${extra.join("; ")}` : extra.join("; "));
      }
    }
  });
  body.querySelectorAll("[background]").forEach((el) => {
    const raw = (el.getAttribute("background") ?? "").trim();
    const data = /^data:/i.test(raw) ? raw : resolve(raw);
    if (data) el.setAttribute("background", data);
    else el.removeAttribute("background");
  });
  body.querySelectorAll("[style]").forEach((el) => {
    const style = el.getAttribute("style") ?? "";
    if (!/url\(/i.test(style)) return;
    el.setAttribute("style", resolveCssUrls(style, resolve));
  });
  return { html: body.innerHTML, css, bodyAttrs };
}

const BASE_EMAIL_CSS = `
:root{color-scheme:light}
html,body{margin:0;padding:0;background:#ffffff}
body{font:14px/1.62 "Segoe UI Variable Text","Segoe UI",system-ui,-apple-system,sans-serif;color:#1b2036;background:#ffffff;word-break:break-word;overflow-wrap:anywhere;-webkit-text-size-adjust:100%;color-scheme:light}
img{max-width:100%;height:auto}
img.wbs-img-blocked{background:rgba(20,28,60,.06);border:1px dashed rgba(20,28,60,.3);border-radius:6px;min-width:16px;min-height:12px;max-width:100%}
a{color:#6a45d6}
table{max-width:100%;border-collapse:collapse}
blockquote{margin:10px 0;padding:6px 0 6px 14px;border-left:2px solid rgba(106,69,214,.5);color:#5c6684}
pre,code{font-family:"Cascadia Mono",Consolas,monospace;font-size:12.5px}
pre{white-space:pre-wrap;background:rgba(20,28,60,.06);padding:10px 12px;border-radius:10px}
hr{border:0;border-top:1px solid rgba(20,28,60,.12);margin:14px 0}
h1,h2,h3{line-height:1.3}
span.wbs-img-blocked{display:inline-block;vertical-align:middle;padding:0;border:1px dashed rgba(20,28,60,.3);border-radius:6px;color:transparent;font-size:0}
`;

/**
 * Complete srcdoc for the sandboxed iframe with its own restrictive CSP. HTML letters are always
 * rendered on a light paper, like a standalone document, so the app theme cannot make the author's
 * colours unreadable; safe author CSS follows the base rules and wins over them.
 */
export function buildEmailDocument(email: SanitizedEmail): string {
  const bodyAttrs = email.bodyAttrs ? ` ${email.bodyAttrs}` : "";
  const css = email.css.replace(/<\/(style)/gi, "<\\/$1");
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:"><meta name="color-scheme" content="light"><style>${BASE_EMAIL_CSS}</style>${css ? `<style>${css}</style>` : ""}</head><body${bodyAttrs}>${email.html}</body></html>`;
}

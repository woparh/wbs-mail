// Email HTML is hostile input. Messages are rendered inside a sandboxed iframe
// (`sandbox="allow-same-origin"`, no scripts/forms/popups/navigation) and the HTML is
// additionally rebuilt from an allow-list before it ever reaches the iframe document.
// Remote images and `cid:` images are replaced by a text placeholder; only inline
// `data:image/*` bitmaps survive. Inline event handlers and active CSS are dropped.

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

/** Elements removed together with their content. */
const DROP_TAGS =
  "script, style, iframe, frame, frameset, object, embed, applet, link, meta, base, form, input, button, textarea, select, option, optgroup, svg, math, video, audio, source, track, canvas, noscript, template, dialog, portal";

/** Attributes that are safe to keep (everything else, including every `on*`, is dropped). */
const ALLOWED_ATTRS = new Set([
  "style",
  "title",
  "dir",
  "lang",
  "role",
  "align",
  "valign",
  "width",
  "height",
  "bgcolor",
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
const SAFE_DATA_IMAGE = /^data:image\/(png|jpe?g|gif|webp);base64,[a-z0-9+/=\s]+$/i;
const DANGEROUS_CSS =
  /url\s*\(|expression\s*\(|javascript\s*:|vbscript\s*:|@import|behavior\s*:|-moz-binding|position\s*:\s*(fixed|sticky)/i;

function sanitizeStyle(style: string): string {
  const kept: string[] = [];
  let depth = 0;
  let current = "";
  const declarations: string[] = [];
  // Split on `;` that is not inside parentheses or quotes.
  for (const ch of style) {
    if (ch === "(") depth += 1;
    if (ch === ")") depth = Math.max(0, depth - 1);
    if (ch === ";" && depth === 0) {
      declarations.push(current);
      current = "";
    } else {
      current += ch;
    }
  }
  if (current.trim()) declarations.push(current);
  for (const declaration of declarations) {
    const trimmed = declaration.trim();
    if (!trimmed || !trimmed.includes(":")) continue;
    if (DANGEROUS_CSS.test(trimmed)) continue;
    if (/\\/.test(trimmed)) continue; // CSS escape tricks
    kept.push(trimmed);
  }
  return kept.join("; ");
}

function cleanDocument(doc: Document): void {
  doc.querySelectorAll(DROP_TAGS).forEach((el) => el.remove());

  const elements = Array.from(doc.body.querySelectorAll("*"));
  for (const element of elements) {
    const tag = element.tagName.toLowerCase();
    if (!ALLOWED_TAGS.has(tag)) {
      // Unknown but harmless markup (e.g. <o:p> from Word): keep its text, drop the wrapper.
      element.replaceWith(...Array.from(element.childNodes));
      continue;
    }
    if (tag === "img") {
      const alt = (element.getAttribute("alt") ?? "").trim();
      const rawSrc = (element.getAttribute("src") ?? "").trim();
      const inlineData = SAFE_DATA_IMAGE.test(rawSrc) ? rawSrc : null;
      if (!inlineData) {
        const placeholder = doc.createElement("span");
        placeholder.className = "wbs-img-blocked";
        const reason = /^cid:/i.test(rawSrc) ? "встроенное изображение" : "внешнее изображение";
        placeholder.textContent = alt
          ? `${alt} · ${reason} заблокировано`
          : `${reason[0].toUpperCase()}${reason.slice(1)} заблокировано`;
        element.replaceWith(placeholder);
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
      } else if ((name === "width" || name === "height" || name === "colspan" || name === "rowspan" || name === "border" || name === "cellpadding" || name === "cellspacing" || name === "size" || name === "span") && !/^\d{1,4}%?$/.test(attr.value.trim())) {
        element.removeAttribute(attr.name);
      }
    }
    if (tag === "a" && element.hasAttribute("href")) {
      element.setAttribute("target", "_blank");
      element.setAttribute("rel", "noopener noreferrer nofollow");
    }
  }
}

/** Returns sanitized inner HTML for the message body. */
export function sanitizeEmailHtml(raw: string): string {
  if (!raw) return "";
  const doc = new DOMParser().parseFromString(raw, "text/html");
  if (!doc.body) return "";
  cleanDocument(doc);
  return doc.body.innerHTML;
}

export interface EmailPalette {
  bg: string;
  text: string;
  muted: string;
  link: string;
  quote: string;
  code: string;
  rule: string;
}

const DARK_PALETTE: EmailPalette = {
  bg: "#0b1025",
  text: "#e8ecfb",
  muted: "#98a3c8",
  link: "#c9b3ff",
  quote: "rgba(196,169,255,.55)",
  code: "rgba(255,255,255,.07)",
  rule: "rgba(255,255,255,.12)",
};

const LIGHT_PALETTE: EmailPalette = {
  bg: "#ffffff",
  text: "#1b2036",
  muted: "#5c6684",
  link: "#6a45d6",
  quote: "rgba(106,69,214,.5)",
  code: "rgba(20,28,60,.06)",
  rule: "rgba(20,28,60,.12)",
};

/** Complete srcdoc for the sandboxed iframe with its own restrictive CSP. */
export function buildEmailDocument(sanitizedHtml: string, dark: boolean): string {
  const c = dark ? DARK_PALETTE : LIGHT_PALETTE;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:"><style>
html,body{margin:0;padding:0;background:${c.bg}}
body{font:14px/1.62 "Segoe UI Variable Text","Segoe UI",system-ui,-apple-system,sans-serif;color:${c.text};background:${c.bg};word-break:break-word;overflow-wrap:anywhere;-webkit-text-size-adjust:100%}
img{max-width:100%;height:auto}
a{color:${c.link}}
table{max-width:100%;border-collapse:collapse}
blockquote{margin:10px 0;padding:6px 0 6px 14px;border-left:2px solid ${c.quote};color:${c.muted}}
pre,code{font-family:"Cascadia Mono",Consolas,monospace;font-size:12.5px}
pre{white-space:pre-wrap;background:${c.code};padding:10px 12px;border-radius:10px}
hr{border:0;border-top:1px solid ${c.rule};margin:14px 0}
h1,h2,h3{line-height:1.3}
.wbs-img-blocked{display:inline-block;padding:5px 10px;border:1px dashed ${c.quote};border-radius:8px;color:${c.muted};font-size:12px}
</style></head><body>${sanitizedHtml}</body></html>`;
}

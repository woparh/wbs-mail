import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import {
  buildEmailDocument,
  collectImageSources,
  resolveEmail,
  sanitizeEmail,
  type ImageResolver,
} from "../sanitize";

interface EmailFrameProps {
  html: string;
  messageId: number;
  onExternalLink: (href: string) => void;
}

/** Session caches: the same logo/icon URL appears in many letters, so each one is fetched once. */
const remoteImages = new Map<string, string>(); // url -> data URL or "" when unavailable
let remoteImageChars = 0;
/** Upper bound for the session cache of loaded pictures (a few large letters, not hundreds of MB). */
const REMOTE_CACHE_MAX_CHARS = 32 * 1024 * 1024;
const remotePending = new Map<string, Promise<string>>();
const inlineImages = new Map<number, Promise<Map<string, string>>>();
const INLINE_CACHE_MAX_MESSAGES = 12;

function normalizeCid(src: string): string {
  let value = src.trim();
  if (/^cid:/i.test(value)) value = value.slice(4);
  try {
    value = decodeURIComponent(value);
  } catch {
    /* keep the raw value when it is not percent-encoded */
  }
  return value.trim().replace(/^<|>$/g, "").toLowerCase();
}

function loadInlineImages(messageId: number): Promise<Map<string, string>> {
  const cached = inlineImages.get(messageId);
  if (cached) return cached;
  const task = api
    .loadInlineImages(messageId)
    .then((items) => {
      const map = new Map<string, string>();
      for (const item of items) {
        if (!item.content_id || !item.data_url) continue;
        map.set(item.content_id.trim().replace(/^<|>$/g, "").toLowerCase(), item.data_url);
      }
      return map;
    })
    .catch(() => {
      // Retry on the next open: a transient IPC error must not poison the cache forever.
      inlineImages.delete(messageId);
      return new Map<string, string>();
    });
  while (inlineImages.size >= INLINE_CACHE_MAX_MESSAGES) {
    const oldest = inlineImages.keys().next().value;
    if (oldest === undefined) break;
    inlineImages.delete(oldest);
  }
  inlineImages.set(messageId, task);
  return task;
}

function loadRemoteImage(url: string): Promise<string> {
  const cached = remoteImages.get(url);
  if (cached !== undefined) return Promise.resolve(cached);
  const pending = remotePending.get(url);
  if (pending) return pending;
  const task = api
    .fetchRemoteImage(url)
    .then((data) => {
      if (data) {
        if (remoteImageChars + data.length > REMOTE_CACHE_MAX_CHARS) {
          remoteImages.clear();
          remoteImageChars = 0;
        }
        remoteImages.set(url, data);
        remoteImageChars += data.length;
      } else {
        remoteImages.set(url, "");
      }
      return data;
    })
    .catch(() => {
      remoteImages.set(url, "");
      return "";
    })
    .finally(() => {
      remotePending.delete(url);
    });
  remotePending.set(url, task);
  return task;
}

/**
 * Renders sanitized email HTML inside a sandboxed iframe (no scripts, forms or popups).
 * `allow-same-origin` is required only so the parent can auto-size the frame and intercept
 * link clicks; scripts inside the message stay disabled by the sandbox.
 *
 * Pictures referenced as `cid:` are resolved from the message's inline attachments and remote
 * `http(s)` pictures are fetched through the native side; both become `data:` URLs before they
 * reach the frame (the iframe CSP only allows `img-src data:`).
 */
export function EmailFrame({ html, messageId, onExternalLink }: EmailFrameProps) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(120);
  const baseline = useMemo(() => sanitizeEmail(html), [html]);
  const sources = useMemo(() => collectImageSources(baseline), [baseline]);
  const [resolved, setResolved] = useState<Record<string, string>>({});
  const linkHandler = useRef(onExternalLink);
  linkHandler.current = onExternalLink;

  useEffect(() => {
    setResolved({});
    if (sources.length === 0) return;
    let cancelled = false;
    let flushTimer: number | undefined;
    let pending: Record<string, string> = {};

    // Every state change rebuilds the iframe document, so pictures that arrive together are
    // merged into one update instead of reloading the frame once per image.
    const flush = () => {
      flushTimer = undefined;
      if (cancelled) return;
      const patch = pending;
      pending = {};
      if (Object.keys(patch).length > 0) setResolved((prev) => ({ ...prev, ...patch }));
    };
    const queue = (patch: Record<string, string>) => {
      if (cancelled || Object.keys(patch).length === 0) return;
      Object.assign(pending, patch);
      if (flushTimer === undefined) flushTimer = window.setTimeout(flush, 90);
    };

    const cidSources = sources.filter((src) => /^cid:/i.test(src));
    const remoteSources = sources.filter((src) => /^https?:\/\//i.test(src));

    const collectInline = async (): Promise<Record<string, string>> => {
      const found: Record<string, string> = {};
      if (cidSources.length === 0) return found;
      const map = await loadInlineImages(messageId);
      for (const src of cidSources) {
        const data = map.get(normalizeCid(src));
        if (data) found[src] = data;
      }
      return found;
    };

    (async () => {
      const inline = await collectInline();
      if (cancelled) return;
      queue(inline);
      // A few parallel requests are enough: most letters reuse one or two image hosts.
      const queueUrls = [...remoteSources];
      const workers = Array.from({ length: Math.min(6, queueUrls.length) }, async () => {
        while (queueUrls.length > 0 && !cancelled) {
          const url = queueUrls.shift();
          if (!url) break;
          const data = await loadRemoteImage(url);
          if (data && !cancelled) queue({ [url]: data });
        }
      });
      await Promise.all(workers);
      if (!cancelled && flushTimer !== undefined) {
        window.clearTimeout(flushTimer);
        flushTimer = undefined;
        flush();
      }
    })().catch(() => {
      /* image loading must never break the letter */
    });

    return () => {
      cancelled = true;
      if (flushTimer !== undefined) window.clearTimeout(flushTimer);
    };
  }, [sources, messageId]);

  const email = useMemo(() => {
    const resolve: ImageResolver = (src) => resolved[src] ?? null;
    return resolveEmail(baseline, resolve);
  }, [baseline, resolved]);
  const doc = useMemo(() => buildEmailDocument(email), [email]);

  const measure = useCallback(() => {
    const frame = frameRef.current;
    if (!frame) return;
    try {
      const docEl = frame.contentDocument?.documentElement;
      const body = frame.contentDocument?.body;
      if (!docEl || !body) return;
      const next = Math.max(48, Math.ceil(Math.max(docEl.scrollHeight, body.scrollHeight)));
      setHeight((prev) => (Math.abs(prev - next) > 1 ? next : prev));
    } catch {
      /* frame not ready yet */
    }
  }, []);

  useEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    let observer: ResizeObserver | null = null;
    let timer: number | undefined;
    let onClick: ((event: MouseEvent) => void) | null = null;
    let onFrameLoad: (() => void) | null = null;

    const attach = () => {
      const inner = frame.contentDocument;
      if (!inner) return;
      onClick = (event: MouseEvent) => {
        const target = event.target as HTMLElement | null;
        const anchor = target?.closest?.("a");
        if (!anchor) return;
        event.preventDefault();
        const href = anchor.getAttribute("href");
        if (href) linkHandler.current(href);
      };
      inner.addEventListener("click", onClick);
      observer = new ResizeObserver(() => measure());
      if (inner.body) observer.observe(inner.body);
      measure();
      timer = window.setTimeout(measure, 120);
    };

    onFrameLoad = () => {
      observer?.disconnect();
      attach();
    };

    frame.addEventListener("load", onFrameLoad);
    // If the document was already loaded before this effect ran.
    if (frame.contentDocument?.readyState === "complete") attach();

    return () => {
      if (onFrameLoad) frame.removeEventListener("load", onFrameLoad);
      observer?.disconnect();
      if (timer) window.clearTimeout(timer);
      if (onClick) {
        try {
          frame.contentDocument?.removeEventListener("click", onClick);
        } catch {
          /* ignore */
        }
      }
    };
  }, [doc, measure]);

  // HTML letters always sit on their own light "paper": declaring the light scheme on the frame
  // element keeps `prefers-color-scheme: dark` author rules from firing inside it, even when the
  // app (or Windows) is in dark mode.
  return (
    <iframe
      ref={frameRef}
      className="email-frame"
      title="Содержимое письма"
      sandbox="allow-same-origin"
      referrerPolicy="no-referrer"
      srcDoc={doc}
      style={{ height: `${height}px`, colorScheme: "light" }}
    />
  );
}

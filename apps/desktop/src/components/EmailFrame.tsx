import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { buildEmailDocument, sanitizeEmailHtml } from "../sanitize";

interface EmailFrameProps {
  html: string;
  dark: boolean;
  onExternalLink: (href: string) => void;
}

/**
 * Renders sanitized email HTML inside a sandboxed iframe (no scripts, forms or popups).
 * `allow-same-origin` is required only so the parent can auto-size the frame and intercept
 * link clicks; scripts inside the message stay disabled by the sandbox.
 */
export function EmailFrame({ html, dark, onExternalLink }: EmailFrameProps) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(120);
  const safeHtml = useMemo(() => sanitizeEmailHtml(html), [html]);
  const doc = useMemo(() => buildEmailDocument(safeHtml, dark), [safeHtml, dark]);
  const linkHandler = useRef(onExternalLink);
  linkHandler.current = onExternalLink;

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

    const onLoad = () => {
      observer?.disconnect();
      attach();
    };

    frame.addEventListener("load", onLoad);
    // If the document was already loaded before this effect ran.
    if (frame.contentDocument?.readyState === "complete") attach();

    return () => {
      frame.removeEventListener("load", onLoad);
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

  return (
    <iframe
      ref={frameRef}
      className="email-frame"
      title="Содержимое письма"
      sandbox="allow-same-origin"
      referrerPolicy="no-referrer"
      srcDoc={doc}
      style={{ height: `${height}px` }}
    />
  );
}

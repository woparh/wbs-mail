import { Fragment, useMemo } from "react";
import { splitTextLinks } from "../links";

interface LinkifiedTextProps {
  text: string;
  /** Click handler for a link (`http(s)://…` or `mailto:…`). */
  onLink: (href: string) => void;
}

/**
 * Plain-text letter body (and its translation) with clickable http(s)/mailto links. The URLs stay
 * visible as sent; clicks are routed through the same handler as links in HTML letters, so the
 * system browser opens http(s) and a mailto link pre-fills a new letter.
 */
export function LinkifiedText({ text, onLink }: LinkifiedTextProps) {
  const parts = useMemo(() => splitTextLinks(text), [text]);
  return (
    <>
      {parts.map((part, index) =>
        part.href ? (
          <a
            key={index}
            className="mail-link"
            href={part.href}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(event) => {
              event.preventDefault();
              if (part.href) onLink(part.href);
            }}
          >
            {part.text}
          </a>
        ) : (
          <Fragment key={index}>{part.text}</Fragment>
        ),
      )}
    </>
  );
}

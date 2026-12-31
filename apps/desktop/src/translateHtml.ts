import type { TranslateResult } from "./types";

/**
 * Translates an HTML letter in place: every visible text node of the message body is sent to
 * the translator and replaced by its translation, while the document head (author styles),
 * body attributes, tags, links and pictures stay exactly where they were. The result is fed to
 * EmailFrame as usual, so the Translated view keeps the original layout and images instead of
 * turning the letter into plain text.
 *
 * A letter may have dozens of small text nodes, so requests run through a small worker pool;
 * nodes without letters (spaces, numbers, punctuation) and nodes inside style/script are
 * skipped. At most `maxNodes` nodes are translated — the rest keep the original language.
 */

export type NodeTranslator = (text: string) => Promise<TranslateResult>;

export interface HtmlTranslation {
  /** HTML with translated text nodes; identical to the input when nothing changed. */
  html: string;
  /** True when at least one text node actually changed. */
  changed: boolean;
  /** Provider and detected language reported by the translator (first answer). */
  provider: string | null;
  detected: string | null;
  /** Number of text nodes that were sent to the translator. */
  nodes: number;
}

const MAX_HTML_NODES = 300;
const TRANSLATE_CONCURRENCY = 6;
const LETTER_RE = /\p{L}/u;
const SKIP_PARENTS = new Set([
  "STYLE",
  "SCRIPT",
  "NOSCRIPT",
  "TITLE",
  "HEAD",
  "TEMPLATE",
  "TEXTAREA",
  "OPTION",
]);

interface TextJob {
  node: Text;
  /** Trimmed source text that goes to the translator. */
  text: string;
  /** Leading and trailing whitespace kept around the translated text. */
  lead: string;
  trail: string;
}

function insideSkipped(node: Node | null): boolean {
  let current = node;
  while (current) {
    if (
      current.nodeType === Node.ELEMENT_NODE &&
      SKIP_PARENTS.has((current as Element).tagName.toUpperCase())
    ) {
      return true;
    }
    current = current.parentNode;
  }
  return false;
}

function collectJobs(root: HTMLElement, maxNodes: number): TextJob[] {
  const jobs: TextJob[] = [];
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    const raw = (node as Text).nodeValue ?? "";
    if (LETTER_RE.test(raw) && !insideSkipped(node.parentNode)) {
      const trimmed = raw.trim();
      if (trimmed) {
        if (jobs.length >= maxNodes) break;
        const start = raw.indexOf(trimmed);
        jobs.push({
          node: node as Text,
          text: trimmed,
          lead: raw.slice(0, start),
          trail: raw.slice(start + trimmed.length),
        });
      }
    }
    node = walker.nextNode();
  }
  return jobs;
}

export interface HtmlTranslateOptions {
  maxNodes?: number;
  /** Stops sending new nodes when the letter is closed or another one is opened. */
  signal?: AbortSignal;
}

export async function translateHtml(
  html: string,
  translate: NodeTranslator,
  options: HtmlTranslateOptions = {},
): Promise<HtmlTranslation> {
  const maxNodes = options.maxNodes ?? MAX_HTML_NODES;
  const signal = options.signal;
  // DOMParser builds an inert document: scripts do not run and resources are not fetched.
  const doc = new DOMParser().parseFromString(html, "text/html");
  const jobs = collectJobs(doc.body, maxNodes);
  if (jobs.length === 0) {
    return { html, changed: false, provider: null, detected: null, nodes: 0 };
  }

  let cursor = 0;
  let changed = false;
  let answered = 0;
  let provider: string | null = null;
  let detected: string | null = null;
  // A letter may mix Russian nodes (reported as `ru`) and English ones (reported as `en`).
  // The bar should describe the language that was actually translated, so the first node that
  // really changed wins; the first answer is only a fallback for "already Russian" letters.
  let answerProvider: string | null = null;
  let answerDetected: string | null = null;
  let firstError: unknown = null;

  const worker = async () => {
    while (cursor < jobs.length && !signal?.aborted) {
      const job = jobs[cursor];
      cursor += 1;
      try {
        const result = await translate(job.text);
        if (signal?.aborted) return;
        answered += 1;
        if (result.provider && !answerProvider) {
          answerProvider = result.provider;
          answerDetected = result.detected ?? null;
        }
        if (result.already_target) continue;
        const value = (result.translated ?? "").trim();
        if (!value || value === job.text) continue;
        job.node.nodeValue = job.lead + value + job.trail;
        changed = true;
        if (!provider && result.provider) {
          provider = result.provider;
          detected = result.detected ?? null;
        }
      } catch (err) {
        if (signal?.aborted) return;
        if (firstError === null) firstError = err;
      }
    }
  };

  await Promise.all(
    Array.from({ length: Math.min(TRANSLATE_CONCURRENCY, jobs.length) }, () => worker()),
  );

  // Only a complete failure (every node errored, nothing answered "already Russian") is an
  // error: a letter that is already Russian stays "already Russian" even when one node had a
  // transient failure, and a partial translation keeps what was translated.
  if (!changed && answered === 0 && firstError !== null) throw firstError;
  return {
    html: changed ? `<!doctype html>\n${doc.documentElement.outerHTML}` : html,
    changed,
    provider: provider ?? answerProvider,
    detected: provider ? detected : answerDetected,
    nodes: jobs.length,
  };
}

import { useId, type CSSProperties, type ReactNode } from "react";
import { normalizeLogo, type LogoVariant } from "./logo";

export type IconName =
  | "inbox"
  | "star"
  | "send"
  | "draft"
  | "archive"
  | "trash"
  | "spam"
  | "mail"
  | "mail-open"
  | "paperclip"
  | "search"
  | "x"
  | "plus"
  | "refresh"
  | "reply"
  | "chevron-left"
  | "chevron-right"
  | "chevron-down"
  | "sun"
  | "moon"
  | "palette"
  | "check"
  | "users"
  | "alert"
  | "clock"
  | "shield"
  | "bell"
  | "minimize"
  | "maximize"
  | "restore"
  | "close"
  | "layers"
  | "folder"
  | "download"
  | "external-link"
  | "zap"
  | "settings"
  | "rocket"
  | "sparkles"
  | "info"
  | "file"
  | "github"
  | "translate"
  | "more"
  | "spinner";

const PATHS: Record<IconName, ReactNode> = {
  inbox: (
    <>
      <path d="M22 12h-6l-2 3h-4l-2-3H2" />
      <path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" />
    </>
  ),
  folder: (
    <path d="M3 7a2 2 0 0 1 2-2h4.2l2 2H19a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />
  ),
  star: <path d="M12 2.6l2.92 5.92 6.53.95-4.72 4.6 1.11 6.5L12 17.5l-5.84 3.07 1.11-6.5-4.72-4.6 6.53-.95L12 2.6z" />,
  send: (
    <>
      <path d="M22 2 11 13" />
      <path d="M22 2 15 22l-4-9-9-4 20-7z" />
    </>
  ),
  draft: (
    <>
      <path d="M12 20h9" />
      <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" />
    </>
  ),
  archive: (
    <>
      <rect x="2" y="3" width="20" height="5" rx="1" />
      <path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" />
      <path d="M10 12h4" />
    </>
  ),
  trash: (
    <>
      <path d="M3 6h18" />
      <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
      <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
      <path d="M10 11v6" />
      <path d="M14 11v6" />
    </>
  ),
  spam: (
    <>
      <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
      <path d="M12 9v4" />
      <path d="M12 17h.01" />
    </>
  ),
  mail: (
    <>
      <rect x="2" y="4" width="20" height="16" rx="2" />
      <path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7" />
    </>
  ),
  "mail-open": (
    <>
      <path d="M21.2 8.4c.5.38.8.97.8 1.6v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V10a2 2 0 0 1 .8-1.6l8-6a2 2 0 0 1 2.4 0l8 6Z" />
      <path d="m22 10-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 10" />
    </>
  ),
  paperclip: (
    <path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
  ),
  search: (
    <>
      <circle cx="11" cy="11" r="7.5" />
      <path d="m21 21-4.3-4.3" />
    </>
  ),
  x: (
    <>
      <path d="M18 6 6 18" />
      <path d="m6 6 12 12" />
    </>
  ),
  plus: (
    <>
      <path d="M5 12h14" />
      <path d="M12 5v14" />
    </>
  ),
  refresh: (
    <>
      <path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" />
      <path d="M21 3v5h-5" />
      <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" />
      <path d="M8 16H3v5" />
    </>
  ),
  reply: (
    <>
      <path d="m9 17-5-5 5-5" />
      <path d="M20 18v-2a4 4 0 0 0-4-4H4" />
    </>
  ),
  "chevron-left": <path d="m15 18-6-6 6-6" />,
  "chevron-right": <path d="m9 18 6-6-6-6" />,
  "chevron-down": <path d="m6 9 6 6 6-6" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2" />
      <path d="M12 20v2" />
      <path d="m4.93 4.93 1.41 1.41" />
      <path d="m17.66 17.66 1.41 1.41" />
      <path d="M2 12h2" />
      <path d="M20 12h2" />
      <path d="m6.34 17.66-1.41 1.41" />
      <path d="m19.07 4.93-1.41 1.41" />
    </>
  ),
  moon: <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />,
  palette: (
    <>
      <path d="M12 22a10 10 0 1 1 10-10c0 2.2-1.8 4-4 4h-1.4a2 2 0 0 0-1.5 3.3c.55.66.08 1.7-.8 1.7H12Z" />
      <circle cx="7.5" cy="11" r="1" fill="currentColor" />
      <circle cx="10.5" cy="7.2" r="1" fill="currentColor" />
      <circle cx="15" cy="7.4" r="1" fill="currentColor" />
    </>
  ),
  check: <path d="M20 6 9 17l-5-5" />,
  users: (
    <>
      <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" />
      <circle cx="9" cy="7" r="4" />
      <path d="M22 21v-2a4 4 0 0 0-3-3.87" />
      <path d="M16 3.13a4 4 0 0 1 0 7.75" />
    </>
  ),
  alert: (
    <>
      <circle cx="12" cy="12" r="9.5" />
      <path d="M12 8v4.5" />
      <path d="M12 16h.01" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="9.5" />
      <path d="M12 6.5V12l3.6 2" />
    </>
  ),
  shield: <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />,
  bell: (
    <>
      <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9" />
      <path d="M13.73 21a2 2 0 0 1-3.46 0" />
    </>
  ),
  minimize: <path d="M5 12h14" />,
  maximize: <rect x="5" y="5" width="14" height="14" rx="1.5" />,
  restore: (
    <>
      <rect x="8" y="8" width="11" height="11" rx="1.5" />
      <path d="M5 16V5h11" />
    </>
  ),
  close: (
    <>
      <path d="M6 6l12 12" />
      <path d="M18 6 6 18" />
    </>
  ),
  layers: (
    <>
      <path d="m12 2 9 5-9 5-9-5 9-5z" />
      <path d="m3 12 9 5 9-5" />
      <path d="m3 17 9 5 9-5" />
    </>
  ),
  download: (
    <>
      <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
      <path d="m7 10 5 5 5-5" />
      <path d="M12 15V3" />
    </>
  ),
  "external-link": (
    <>
      <path d="M15 3h6v6" />
      <path d="M10 14 21 3" />
      <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
    </>
  ),
  zap: (
    <path d="M13 2 3 14h8l-1 8 11-13h-8l1-7z" />
  ),
  settings: (
    <>
      <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  rocket: (
    <>
      <path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z" />
      <path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z" />
      <path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0" />
      <path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5" />
    </>
  ),
  sparkles: (
    <>
      <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
      <path d="M20 3v4" />
      <path d="M22 5h-4" />
    </>
  ),
  info: (
    <>
      <circle cx="12" cy="12" r="9.5" />
      <path d="M12 11v5" />
      <path d="M12 7.5h.01" />
    </>
  ),
  file: (
    <>
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <path d="M14 2v6h6" />
    </>
  ),
  github: (
    <path
      fill="currentColor"
      stroke="none"
      d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12Z"
    />
  ),
  translate: (
    <>
      <circle cx="12" cy="12" r="9.5" />
      <path d="M3 12h18" />
      <path d="M12 2.5c2.7 2.6 4 6 4 9.5s-1.3 6.9-4 9.5c-2.7-2.6-4-6-4-9.5s1.3-6.9 4-9.5z" />
    </>
  ),
  more: (
    <>
      <circle cx="5" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1" fill="currentColor" stroke="none" />
      <circle cx="19" cy="12" r="1" fill="currentColor" stroke="none" />
    </>
  ),
  spinner: <path d="M21 12a9 9 0 1 1-6.22-8.56" />,
};

interface IconProps {
  name: IconName;
  size?: number;
  className?: string;
  filled?: boolean;
  strokeWidth?: number;
  style?: CSSProperties;
}

export function Icon({
  name,
  size = 18,
  className,
  filled,
  strokeWidth = 1.75,
  style,
}: IconProps) {
  const isStar = name === "star";
  return (
    <svg
      className={className}
      style={style}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={filled || (isStar && filled) ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[name]}
    </svg>
  );
}

/** WBS wordmark: soft-white "WB", violet "S", soft-white tail (WBS canon). */
export function Wordmark({ tail = " Mail" }: { tail?: string }) {
  return (
    <>
      <span className="brand-soft">WB</span>
      <span className="brand-violet">S</span>
      <span className="brand-soft">{tail}</span>
    </>
  );
}

type LogoPalette = {
  tile: [string, string, string];
  w: string;
  s: string;
  shadow: string;
  envFill: string;
  envStroke: string;
  rim: string;
  glow: string;
  glowOpacity: number;
  highlightOpacity: number;
  stars?: boolean;
};

const LOGO_PALETTES: Record<LogoVariant, LogoPalette> = {
  coral: {
    tile: ["#ffc2b4", "#ff6b5b", "#d83252"],
    w: "#fffaf7",
    s: "#c9a9ff",
    shadow: "#5e1422",
    envFill: "rgba(255,255,255,0.10)",
    envStroke: "rgba(255,255,255,0.42)",
    rim: "rgba(255,255,255,0.62)",
    glow: "#ffd7c9",
    glowOpacity: 0.28,
    highlightOpacity: 0.24,
  },
  ink: {
    tile: ["#4a5263", "#1d222d", "#05070c"],
    w: "#ffffff",
    s: "#b794ff",
    shadow: "#000000",
    envFill: "rgba(255,255,255,0.07)",
    envStroke: "rgba(255,255,255,0.34)",
    rim: "rgba(255,255,255,0.48)",
    glow: "#8899bb",
    glowOpacity: 0.22,
    highlightOpacity: 0.18,
  },
  white: {
    tile: ["#ffffff", "#f3f6fc", "#d9e1ef"],
    w: "#182035",
    s: "#7c3aed",
    shadow: "rgba(255,255,255,0.7)",
    envFill: "rgba(24,32,53,0.055)",
    envStroke: "rgba(24,32,53,0.34)",
    rim: "rgba(255,255,255,0.95)",
    glow: "#b7c6e4",
    glowOpacity: 0.24,
    highlightOpacity: 0.5,
  },
  blue: {
    tile: ["#93dcff", "#3b82f6", "#172f83"],
    w: "#f8fbff",
    s: "#cbb4ff",
    shadow: "#081a4a",
    envFill: "rgba(255,255,255,0.11)",
    envStroke: "rgba(255,255,255,0.44)",
    rim: "rgba(255,255,255,0.60)",
    glow: "#bae6fd",
    glowOpacity: 0.26,
    highlightOpacity: 0.25,
  },
  space: {
    tile: ["#31276f", "#1a1748", "#060817"],
    w: "#f8f5ff",
    s: "#c4a3ff",
    shadow: "#02030c",
    envFill: "rgba(167,139,250,0.12)",
    envStroke: "rgba(203,213,255,0.46)",
    rim: "rgba(196,181,253,0.58)",
    glow: "#22d3ee",
    glowOpacity: 0.34,
    highlightOpacity: 0.18,
    stars: true,
  },
  amethyst: {
    tile: ["#dfd1ff", "#8b5cf6", "#1d4ed8"],
    w: "#ffffff",
    s: "#ecd9ff",
    shadow: "#240b56",
    envFill: "rgba(255,255,255,0.10)",
    envStroke: "rgba(255,255,255,0.42)",
    rim: "rgba(255,255,255,0.62)",
    glow: "#67e8f9",
    glowOpacity: 0.30,
    highlightOpacity: 0.24,
  },
};

// Clean, symmetric mark: a rounded mail tile with a centered envelope and bold «WBS» letters.
// Everything is laid out around (32, 32) so the mark sits straight in every container.

// Four envelope strokes that fly in and assemble like WBS Kit's BrandLogo: the flap halves
// (bl-s1/bl-s2) and the lower creases (bl-s3/bl-s4), followed by the tile snap, the WBS letters,
// a pulse and a sheen sweep (4.8 s loop, static when `animated={false}` or reduced motion).
const LOGO_SEGS = [
  { x1: 5.6, y1: 18.4, x2: 32, y2: 34.6, width: 1.6, opacity: 0.46 },
  { x1: 58.4, y1: 18.4, x2: 32, y2: 34.6, width: 1.6, opacity: 0.46 },
  { x1: 6.2, y1: 46.5, x2: 21.8, y2: 35.6, width: 1.2, opacity: 0.2 },
  { x1: 57.8, y1: 46.5, x2: 42.2, y2: 35.6, width: 1.2, opacity: 0.2 },
] as const;

export function LogoMark({
  size = 38,
  variant = "coral",
  animated = true,
  delay = 0,
}: {
  size?: number;
  variant?: LogoVariant;
  /** Assembly choreography from WBS Kit; off renders the same mark in its assembled state. */
  animated?: boolean;
  /** Loop offset in seconds (ignored when `animated` is false). */
  delay?: number;
}) {
  // SVG paint servers are referenced by id. Several LogoMark instances can be mounted at once
  // and hidden leaves can make duplicate ids resolve to the wrong element. Unique per-instance
  // ids keep every mark self-contained on desktop and Android.
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const logo = normalizeLogo(variant);
  const palette = LOGO_PALETTES[logo];
  const bgId = `wbs-mail-logo-bg-${uid}`;
  const clipId = `wbs-mail-logo-clip-${uid}`;
  return (
    <span
      className="logo-mark"
      data-variant={logo}
      style={{ width: size, height: size }}
      aria-hidden="true"
    >
      <svg
        className={`bl-logo${animated ? " bl-anim" : ""}`}
        viewBox="0 0 64 64"
        width={size}
        height={size}
        style={delay ? ({ "--bl-delay": `${delay}s` } as CSSProperties) : undefined}
      >
        <defs>
          <linearGradient id={bgId} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor={palette.tile[0]} />
            <stop offset="0.5" stopColor={palette.tile[1]} />
            <stop offset="1" stopColor={palette.tile[2]} />
          </linearGradient>
          <clipPath id={clipId}>
            <rect x="2" y="11" width="60" height="42" rx="11" />
          </clipPath>
        </defs>
        <g className="bl-assembly">
          <g className="bl-tileg">
            <g clipPath={`url(#${clipId})`}>
              <rect x="2" y="11" width="60" height="42" fill={`url(#${bgId})`} />
              <ellipse cx="18" cy="13" rx="28" ry="12" fill="#ffffff" opacity={palette.highlightOpacity} />
              <ellipse cx="53" cy="51" rx="23" ry="11" fill={palette.glow} opacity={palette.glowOpacity} />
              {logo === "space" && (
                <>
                  <ellipse cx="47" cy="21" rx="15" ry="8" fill="#8b5cf6" opacity="0.34" />
                  <ellipse cx="17" cy="46" rx="13" ry="6" fill="#22d3ee" opacity="0.24" />
                  <circle cx="13.5" cy="19" r="0.85" fill="#ffffff" opacity="0.9" />
                  <circle cx="22" cy="15.5" r="0.5" fill="#ffffff" opacity="0.72" />
                  <circle cx="49" cy="16" r="0.75" fill="#ffffff" opacity="0.88" />
                  <circle cx="55" cy="25" r="0.55" fill="#ffffff" opacity="0.68" />
                  <circle cx="9.5" cy="31" r="0.5" fill="#ffffff" opacity="0.6" />
                  <circle cx="53" cy="45" r="0.65" fill="#ffffff" opacity="0.78" />
                  <circle cx="20" cy="49" r="0.5" fill="#ffffff" opacity="0.62" />
                  <circle cx="42" cy="50" r="0.45" fill="#ffffff" opacity="0.55" />
                </>
              )}
              <g transform="rotate(24 32 32)">
                <rect
                  className="bl-sheen"
                  x="0"
                  y="-16"
                  width="14"
                  height="96"
                  rx="4"
                  fill="#ffffff"
                  opacity="0.4"
                />
              </g>
            </g>
            <rect
              x="2.7"
              y="11.7"
              width="58.6"
              height="40.6"
              rx="10.5"
              fill="none"
              stroke={palette.rim}
              strokeWidth="1.1"
            />
            <g className="bl-letters">
              <text
                x="32.4"
                y="39.9"
                textAnchor="middle"
                fontFamily="ANS, 'Segoe UI', Arial, sans-serif"
                fontSize="10.6"
                fontWeight="700"
                fill={palette.shadow}
                fillOpacity={logo === "white" ? 0.18 : 0.42}
              >
                WB<tspan fill={palette.s}>S</tspan>
              </text>
              <text
                x="32.4"
                y="38.7"
                textAnchor="middle"
                fontFamily="ANS, 'Segoe UI', Arial, sans-serif"
                fontSize="10.6"
                fontWeight="700"
                fill={palette.w}
              >
                WB<tspan fill={palette.s}>S</tspan>
              </text>
            </g>
          </g>
          {LOGO_SEGS.map((seg, index) => (
            <line
              key={`shadow-${index}`}
              x1={seg.x1}
              y1={seg.y1 + 0.9}
              x2={seg.x2}
              y2={seg.y2 + 0.9}
              className={`bl-seg bl-s${index + 1}`}
              stroke={palette.shadow}
              strokeOpacity="0.32"
              strokeWidth={seg.width}
              strokeLinecap="round"
            />
          ))}
          {LOGO_SEGS.map((seg, index) => (
            <line
              key={`stroke-${index}`}
              x1={seg.x1}
              y1={seg.y1}
              x2={seg.x2}
              y2={seg.y2}
              className={`bl-seg bl-s${index + 1}`}
              stroke={palette.envStroke}
              strokeOpacity={seg.opacity}
              strokeWidth={seg.width}
              strokeLinecap="round"
            />
          ))}
        </g>
      </svg>
    </span>
  );
}

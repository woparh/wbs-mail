import type { ProviderKind } from "../types";

interface ProviderLogoProps {
  provider: ProviderKind;
  size?: number;
  className?: string;
}

/**
 * Brand marks of mail services used instead of letter avatars.
 * Colour marks stay readable on both dark and light tinted plates.
 */
export function ProviderLogo({ provider, size = 22, className }: ProviderLogoProps) {
  const cls = className ? `provider-logo ${className}` : "provider-logo";
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    className: cls,
    "aria-hidden": true,
    focusable: "false",
  } as const;

  switch (provider) {
    case "gmail":
      return (
        <svg {...common}>
          <path fill="#4285F4" d="M2 8.1v9.4c0 .8.7 1.5 1.5 1.5h1.9V10.6L2 8.1z" />
          <path fill="#34A853" d="M18.6 10.6v8.4h1.9c.8 0 1.5-.7 1.5-1.5V8.1l-3.4 2.5z" />
          <path
            fill="#EA4335"
            d="M2 8.1l3.4 2.5L12 15.5l6.6-4.9L22 8.1V7c0-1.5-1.7-2.3-2.9-1.3L12 10.9 4.9 5.7C3.7 4.7 2 5.5 2 7v1.1z"
          />
          <path
            fill="#FBBC04"
            d="M5.4 16.2h13.2v1.3c0 .8-.7 1.5-1.5 1.5H6.9c-.8 0-1.5-.7-1.5-1.5v-1.3z"
          />
        </svg>
      );
    case "yandex":
      return (
        <svg {...common}>
          <rect x="2" y="5" width="20" height="14" rx="4" fill="#FFD21F" />
          <path
            fill="#FC3F1D"
            fillRule="evenodd"
            d="M14.6 16.6h1.7V7.6h-2.9c-1.8 0-3 1.1-3 2.7 0 1.2.6 2 1.7 2.4l-2.2 3.9h1.9l1.9-3.6h.9v3.6zm-1.7-5.1c-.8 0-1.3-.4-1.3-1.2s.5-1.2 1.3-1.2h.8v2.4h-.8z"
          />
        </svg>
      );
    case "vk_mail":
      return (
        <svg {...common}>
          <rect x="2" y="5" width="20" height="14" rx="4.5" fill="#0077FF" />
          <path
            d="M5.8 8.6 12 13l6.2-4.4"
            fill="none"
            stroke="#fff"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "outlook":
      return (
        <svg {...common}>
          <rect x="8" y="6" width="14" height="12" rx="2.5" fill="#28A8EA" />
          <path
            d="M9.6 8.2 15 12l5.4-3.8"
            fill="none"
            stroke="#fff"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            opacity=".9"
          />
          <rect x="2" y="4.5" width="11.5" height="15" rx="3" fill="#0F6CBD" />
          <ellipse cx="7.75" cy="12" rx="2.9" ry="3.8" fill="none" stroke="#fff" strokeWidth="1.9" />
        </svg>
      );
    case "icloud":
      return (
        <svg {...common}>
          <path
            fill="#3693F3"
            d="M7.4 18.5h9.8c2.3 0 4.2-1.7 4.2-3.9 0-2-1.6-3.6-3.6-3.8-.7-2.4-3-4.3-5.7-4.3-2.6 0-4.8 1.6-5.5 3.9-2 .2-3.6 1.9-3.6 3.9 0 2.1 1.7 4.2 4.4 4.2z"
          />
        </svg>
      );
    case "yahoo":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="10" fill="#720E9E" />
          <path
            d="M7.4 8.4 12 12.5l4.6-4.1M12 12.5v4.4"
            fill="none"
            stroke="#fff"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="17.8" cy="8.6" r="1.1" fill="#fff" />
        </svg>
      );
    default:
      return (
        <svg {...common}>
          <rect x="2" y="5" width="20" height="14" rx="4.5" fill="#FF6B5B" />
          <path
            d="M5.8 8.6 12 13l6.2-4.4"
            fill="none"
            stroke="#fff"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="17.3" cy="14.8" r="1.3" fill="#8B5CF6" />
        </svg>
      );
  }
}

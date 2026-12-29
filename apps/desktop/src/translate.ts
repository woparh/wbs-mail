import type { TranslateProviderId } from "./types";

/** Translation services shown in Settings → Почта → Перевод писем (same order as in Rust). */
export const TRANSLATE_PROVIDERS: Array<{
  id: TranslateProviderId;
  label: string;
  short: string;
  needsKey: boolean;
  needsFolder?: boolean;
}> = [
  // «label» is what the native <select> shows: keep it short enough to fit the field on a
  // 360 px phone (the old «Google Перевод — бесплатно, без ключа» was clipped mid-word).
  {
    id: "google_free",
    label: "Google Перевод (бесплатно)",
    short: "Google (бесплатно)",
    needsKey: false,
  },
  {
    id: "google_cloud",
    label: "Google Cloud (свой ключ)",
    short: "Google Cloud (свой ключ)",
    needsKey: true,
  },
  {
    id: "yandex_cloud",
    label: "Yandex Cloud (свой ключ)",
    short: "Yandex Cloud (свой ключ)",
    needsKey: true,
    needsFolder: true,
  },
  {
    id: "deepl",
    label: "DeepL (свой ключ)",
    short: "DeepL (свой ключ)",
    needsKey: true,
  },
];

const PROVIDER_IDS = TRANSLATE_PROVIDERS.map((item) => item.id);

export function normalizeTranslateProvider(raw: unknown): TranslateProviderId {
  return PROVIDER_IDS.includes(raw as TranslateProviderId)
    ? (raw as TranslateProviderId)
    : "google_free";
}

export function translateProviderMeta(id: TranslateProviderId) {
  return TRANSLATE_PROVIDERS.find((item) => item.id === id) ?? TRANSLATE_PROVIDERS[0];
}

export function translateProviderShort(id: TranslateProviderId): string {
  return translateProviderMeta(id).short;
}

/** Human label of the provider reported by `translate_text` (may be the MyMemory fallback). */
export function translateServiceLabel(provider: string): string {
  switch (provider) {
    case "google_free":
      return "Google (бесплатно)";
    case "mymemory":
      return "MyMemory (бесплатно)";
    case "google_cloud":
      return "Google Cloud (свой ключ)";
    case "yandex_cloud":
      return "Yandex Cloud (свой ключ)";
    case "deepl":
      return "DeepL (свой ключ)";
    default:
      return provider || "сервис перевода";
  }
}

const LANGUAGE_NAMES: Record<string, string> = {
  ru: "русский",
  en: "английский",
  de: "немецкий",
  fr: "французский",
  es: "испанский",
  it: "итальянский",
  pt: "португальский",
  nl: "нидерландский",
  pl: "польский",
  uk: "украинский",
  be: "белорусский",
  cs: "чешский",
  sk: "словацкий",
  ro: "румынский",
  hu: "венгерский",
  bg: "болгарский",
  sr: "сербский",
  hr: "хорватский",
  el: "греческий",
  tr: "турецкий",
  sv: "шведский",
  da: "датский",
  no: "норвежский",
  fi: "финский",
  et: "эстонский",
  lv: "латышский",
  lt: "литовский",
  he: "иврит",
  ar: "арабский",
  fa: "персидский",
  hi: "хинди",
  zh: "китайский",
  "zh-cn": "китайский",
  "zh-tw": "китайский",
  ja: "японский",
  ko: "корейский",
  vi: "вьетнамский",
  th: "тайский",
  id: "индонезийский",
  ms: "малайский",
  ka: "грузинский",
  hy: "армянский",
  az: "азербайджанский",
  kk: "казахский",
  uz: "узбекский",
};

/** Russian nominative name of a language code (`en` → «английский»). */
export function languageName(code: string | null | undefined): string {
  const raw = (code ?? "").trim().toLowerCase();
  if (!raw) return "";
  const base = raw.split("-")[0];
  return LANGUAGE_NAMES[raw] ?? LANGUAGE_NAMES[base] ?? raw.toUpperCase();
}

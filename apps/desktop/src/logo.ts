/** WBS Mail logo variants selectable in Settings → Оформление. */
export type LogoVariant = "coral" | "ink" | "white" | "blue" | "space" | "amethyst";

export interface LogoVariantInfo {
  id: LogoVariant;
  label: string;
  hint: string;
  swatch: string;
}

export const LOGO_VARIANTS: LogoVariantInfo[] = [
  {
    id: "coral",
    label: "Коралл",
    hint: "Фирменный тёплый",
    swatch: "linear-gradient(135deg, #ffb3a3, #ff6b5b 48%, #e23e56)",
  },
  {
    id: "ink",
    label: "Чёрный",
    hint: "Строгий тёмный",
    swatch: "linear-gradient(135deg, #3b4252, #171a22 55%, #05070d)",
  },
  {
    id: "white",
    label: "Белый",
    hint: "Светлая плитка",
    swatch: "linear-gradient(135deg, #ffffff, #f1f4fb 55%, #dce3f0)",
  },
  {
    id: "blue",
    label: "Синий",
    hint: "Глубокий синий",
    swatch: "linear-gradient(135deg, #7dd3fc, #3b82f6 48%, #1e3a8a)",
  },
  {
    id: "space",
    label: "Космос",
    hint: "Звёзды и космос",
    swatch: "radial-gradient(circle at 28% 24%, #8b5cf6 0%, transparent 34%), radial-gradient(circle at 78% 72%, #22d3ee 0%, transparent 38%), linear-gradient(135deg, #17143b, #2e1f6e 50%, #080a1c)",
  },
  {
    id: "amethyst",
    label: "Аметист",
    hint: "Фиолет и бирюза",
    swatch: "linear-gradient(135deg, #c4a9ff, #8b5cf6 46%, #22d3ee)",
  },
];

export const DEFAULT_LOGO: LogoVariant = "coral";

export function isLogoVariant(value: string | null | undefined): value is LogoVariant {
  return !!value && LOGO_VARIANTS.some((item) => item.id === value);
}

export function normalizeLogo(value: string | null | undefined): LogoVariant {
  return isLogoVariant(value) ? value : DEFAULT_LOGO;
}

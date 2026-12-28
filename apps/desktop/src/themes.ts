export interface Accent {
  id: string;
  label: string;
  from: string;
  via: string;
  to: string;
}

/** WBS accents from WBS-DESIGN: the default for WBS Mail is coral. */
export const DEFAULT_ACCENT = "coral";

export const ACCENTS: Accent[] = [
  { id: "coral", label: "Коралл", from: "#ffb3a3", via: "#ff6b5b", to: "#e23e56" },
  { id: "amethyst", label: "Аметист", from: "#c4a9ff", via: "#8b5cf6", to: "#22d3ee" },
  { id: "ice", label: "Лёд", from: "#a5f3fc", via: "#22d3ee", to: "#3b82f6" },
  { id: "pistachio", label: "Фисташка", from: "#c6efa8", via: "#8fcf6a", to: "#35b58b" },
  { id: "amber", label: "Янтарь", from: "#ffe08a", via: "#f59e0b", to: "#e0570b" },
  { id: "fuchsia", label: "Фуксия", from: "#f0abfc", via: "#d946ef", to: "#a855f7" },
  { id: "steel", label: "Сталь", from: "#b8c4d4", via: "#64748b", to: "#334155" },
];

export function accentById(id: string): Accent {
  return ACCENTS.find((accent) => accent.id === id) ?? ACCENTS[0];
}

export function normalizeAccent(id: string | null | undefined): string {
  return id && ACCENTS.some((accent) => accent.id === id) ? id : DEFAULT_ACCENT;
}

export type ThemeMode = "dark" | "light";

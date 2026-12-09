export type Theme = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";
export type Layout = "side" | "stacked";
export const MIN_PANEL_WIDTH = 260;
export const MAX_PANEL_WIDTH = 560;

function read(key: string): string | null {
  try {
    return localStorage.getItem(`sourceneo.${key}`);
  } catch {
    return null;
  }
}
export function savePreference(key: string, value: string) {
  try {
    localStorage.setItem(`sourceneo.${key}`, value);
  } catch {
    /* Preferences are optional when storage is unavailable. */
  }
}
export function initialTheme(): Theme {
  const saved = read("theme");
  if (saved === "system" || saved === "light" || saved === "dark") return saved;
  return "system";
}
export function resolveTheme(theme: Theme): ResolvedTheme {
  if (theme === "light" || theme === "dark") return theme;
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}
export function initialLayout(): Layout {
  return read("layout") === "stacked" ? "stacked" : "side";
}
export function initialPanelWidth(): number {
  const width = Number(read("panelWidth"));
  return Number.isFinite(width) &&
    width >= MIN_PANEL_WIDTH &&
    width <= MAX_PANEL_WIDTH
    ? width
    : 420;
}
export function applyTheme(theme: Theme) {
  const resolved = resolveTheme(theme);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.style.colorScheme = resolved;
}

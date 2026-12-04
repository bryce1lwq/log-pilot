import type { AppTheme } from "../types";

const THEME_STORAGE_KEY = "logpilot-theme";

export function normalizeTheme(value?: string | null): AppTheme {
  return value === "light" ? "light" : "dark";
}

export function getInitialTheme(): AppTheme {
  try {
    return normalizeTheme(window.localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return "dark";
  }
}

export function applyTheme(theme: string | null | undefined, persist = true): AppTheme {
  const normalized = normalizeTheme(theme);
  const root = document.documentElement;
  root.classList.toggle("dark", normalized === "dark");
  root.style.colorScheme = normalized;
  if (persist) {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, normalized);
    } catch {
      // Ignore storage errors in restricted environments
    }
  }
  return normalized;
}

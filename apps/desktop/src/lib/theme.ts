import { api } from "./api";
import type { ThemeMode } from "./types";

export type ResolvedTheme = "light" | "dark";

const STORAGE_KEY = "openwork.theme";
const listeners = new Set<() => void>();
let current: ResolvedTheme = "light";
let syncedWindowTheme: ResolvedTheme | null = null;

function darkQuery(): MediaQueryList {
  return window.matchMedia("(prefers-color-scheme: dark)");
}

export function resolveTheme(mode: ThemeMode): ResolvedTheme {
  if (mode === "system") return darkQuery().matches ? "dark" : "light";
  return mode;
}

export function applyTheme(mode: ThemeMode): ResolvedTheme {
  const resolved = resolveTheme(mode);
  const root = document.documentElement;
  root.dataset.theme = resolved;
  root.style.colorScheme = resolved;
  if (resolved !== syncedWindowTheme) {
    syncedWindowTheme = resolved;
    void api.setWindowTheme(resolved).catch(() => {});
  }
  try {
    localStorage.setItem(STORAGE_KEY, mode);
  } catch {
    // Storage can be unavailable; the in-memory theme still applies.
  }
  if (resolved !== current) {
    current = resolved;
    listeners.forEach((listener) => listener());
  }
  return resolved;
}

export function getStoredTheme(): ThemeMode {
  try {
    const value = localStorage.getItem(STORAGE_KEY);
    if (value === "light" || value === "dark" || value === "system") return value;
  } catch {
    // Ignore storage failures and fall back to the default theme.
  }
  return "light";
}

export function getResolvedTheme(): ResolvedTheme {
  return current;
}

export function subscribeResolvedTheme(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function watchSystemTheme(onChange: () => void): () => void {
  const query = darkQuery();
  query.addEventListener("change", onChange);
  return () => query.removeEventListener("change", onChange);
}

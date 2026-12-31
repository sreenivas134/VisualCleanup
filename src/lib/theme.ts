export type ColorSchemePref = "system" | "light" | "dark";

const STORAGE_KEY = "color-scheme";

function getSystemScheme(): "light" | "dark" {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function readStoredScheme(): ColorSchemePref {
  try {
    const val = localStorage.getItem(STORAGE_KEY);
    if (val === "light" || val === "dark") return val;
  } catch {
    // ignore storage errors
  }
  return "system";
}

export function getResolvedScheme(): "light" | "dark" {
  const stored = readStoredScheme();
  return stored === "system" ? getSystemScheme() : stored;
}

export function applyColorScheme(pref: ColorSchemePref): void {
  const meta = document.querySelector('meta[name="color-scheme"]');
  const content = pref === "system" ? "light dark" : pref;
  if (meta) {
    meta.setAttribute("content", content);
  }
  try {
    if (pref === "system") {
      localStorage.removeItem(STORAGE_KEY);
    } else {
      localStorage.setItem(STORAGE_KEY, pref);
    }
  } catch {
    // ignore storage errors
  }
}

/**
 * Two-state quick toggle per Modern Web Guidance:
 * Switches to the opposite of the currently rendered scheme.
 * If the target matches the OS preference, removes the stored override so the app follows OS again.
 */
export function toggleColorScheme(): "light" | "dark" {
  const rendered = getResolvedScheme();
  const target: "light" | "dark" = rendered === "dark" ? "light" : "dark";
  const system = getSystemScheme();
  applyColorScheme(target === system ? "system" : target);
  return target;
}

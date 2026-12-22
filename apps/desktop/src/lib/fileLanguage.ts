import { LanguageDescription, type LanguageSupport } from "@codemirror/language";
import { languages } from "@codemirror/language-data";

const MAX_HIGHLIGHT_CHARS = 1_000_000;
const MAX_HIGHLIGHT_LINES = 10_000;

const cache = new Map<string, Promise<LanguageSupport | null>>();

function baseName(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash === -1 ? path : path.slice(slash + 1);
}

export function shouldHighlight(text: string): boolean {
  if (text.length > MAX_HIGHLIGHT_CHARS) return false;
  let lines = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (text.charCodeAt(index) === 10 && (lines += 1) > MAX_HIGHLIGHT_LINES) return false;
  }
  return true;
}

export function loadLanguageSupport(path: string): Promise<LanguageSupport | null> {
  const desc = LanguageDescription.matchFilename(languages, baseName(path));
  if (!desc) return Promise.resolve(null);
  let pending = cache.get(desc.name);
  if (!pending) {
    pending = desc.load().catch(() => null);
    cache.set(desc.name, pending);
  }
  return pending;
}

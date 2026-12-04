export type Locale = "en" | "ko";

export function localeFrom(value: string | null): Locale | undefined {
  return value === "en" || value === "ko" ? value : undefined;
}

export function preferredLocale(languages: readonly string[]): Locale {
  for (const language of languages) {
    const locale = localeFrom(language.split("-")[0].toLowerCase());
    if (locale) return locale;
  }
  return "en";
}

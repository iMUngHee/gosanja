import { useContext } from "preact/hooks";
import { DisplayLocale } from "../display-text.ts";

import { catalogs } from "../messages.ts";
const formats = {
  en: new Intl.NumberFormat("en"),
  ko: new Intl.NumberFormat("ko"),
};

export function useCompareText() {
  const locale = useContext(DisplayLocale);
  const number = formats[locale];
  return { labels: catalogs[locale].messages.compare, locale, number };
}

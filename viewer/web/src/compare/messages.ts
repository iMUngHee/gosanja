import { useContext } from "preact/hooks";
import { DisplayLocale } from "../display-text.ts";

import { catalogs } from "../messages.ts";
const formats = {
  en: new Intl.NumberFormat("en"),
  ko: new Intl.NumberFormat("ko"),
};
const scores = {
  en: new Intl.NumberFormat("en", {
    minimumFractionDigits: 3,
    maximumFractionDigits: 3,
  }),
  ko: new Intl.NumberFormat("ko", {
    minimumFractionDigits: 3,
    maximumFractionDigits: 3,
  }),
};

export function useCompareText() {
  const locale = useContext(DisplayLocale);
  const number = formats[locale];
  return {
    labels: catalogs[locale].messages.compare,
    locale,
    number,
    score: (millionths: number) =>
      scores[locale].format(millionths / 1_000_000),
  };
}

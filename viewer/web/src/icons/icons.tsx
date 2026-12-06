import mark from "../../../../docs/assets/icons/app-mark.svg?raw";
import back from "../../../../docs/assets/icons/back.svg?raw";
import compare from "../../../../docs/assets/icons/compare.svg?raw";
import confidence from "../../../../docs/assets/icons/confidence.svg?raw";
import copy from "../../../../docs/assets/icons/copy.svg?raw";
import cycle from "../../../../docs/assets/icons/cycle.svg?raw";
import definition from "../../../../docs/assets/icons/definition.svg?raw";
import file from "../../../../docs/assets/icons/file.svg?raw";
import filter from "../../../../docs/assets/icons/filter.svg?raw";
import gap from "../../../../docs/assets/icons/gap.svg?raw";
import incoming from "../../../../docs/assets/icons/incoming.svg?raw";
import folder from "../../../../docs/assets/icons/module.svg?raw";
import forward from "../../../../docs/assets/icons/forward.svg?raw";
import open from "../../../../docs/assets/icons/open-snapshot.svg?raw";
import source from "../../../../docs/assets/icons/open-source.svg?raw";
import outgoing from "../../../../docs/assets/icons/outgoing.svg?raw";
import overview from "../../../../docs/assets/icons/overview.svg?raw";
import reference from "../../../../docs/assets/icons/reference.svg?raw";
import rules from "../../../../docs/assets/icons/rules.svg?raw";
import structure from "../../../../docs/assets/icons/structure.svg?raw";
import search from "../../../../docs/assets/icons/search.svg?raw";
import settings from "../../../../docs/assets/icons/settings.svg?raw";
import close from "../../../../docs/assets/icons/close.svg?raw";
import upload from "../../../../docs/assets/icons/upload.svg?raw";
import warning from "../../../../docs/assets/icons/warning.svg?raw";
import fit from "../../../../docs/assets/icons/zoom-fit.svg?raw";

const atlas = {
  Overview: overview,
  Structure: structure,
  Cycles: cycle,
  Rules: rules,
  Confidence: confidence,
  Compare: compare,
  mark,
  back,
  copy,
  definition,
  file,
  filter,
  folder,
  forward,
  gap,
  incoming,
  open,
  outgoing,
  reference,
  source,
  search,
  settings,
  close,
  upload,
  warning,
  fit,
};

export function AtlasIcon({ name }: { name: keyof typeof atlas }) {
  return (
    <span
      className={"atlas-icon" + (name === "mark" ? " atlas-mark" : "")}
      aria-hidden="true"
      dangerouslySetInnerHTML={{ __html: atlas[name] }}
    />
  );
}

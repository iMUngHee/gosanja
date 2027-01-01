import type { MapPolicyVerdict } from "../../../bindings/gosanja_web.js";

/** How a rule's verdict on a direction is marked. */
export const policyMarks: Record<
  MapPolicyVerdict,
  { mark: string; color: string }
> = {
  allowed: { mark: "✓", color: "--green" },
  "test-only": { mark: "◐", color: "--amber" },
  violation: { mark: "×", color: "--red" },
  held: { mark: "…", color: "--tertiary" },
};

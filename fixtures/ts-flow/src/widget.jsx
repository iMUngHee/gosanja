import { Panel } from "./view.js";

export function Widget() {
  return <Panel>{label()}</Panel>;
}

function label() {
  return "w";
}

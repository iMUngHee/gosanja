import { count } from "./flow.js";

export function Panel(props: { children?: unknown }): unknown {
  return props.children;
}

export function View(): unknown {
  return <Panel>{count("view")}</Panel>;
}

interface Twin {
  value?: string;
}

function Twin(): null {
  return null;
}

export function TwinView(): unknown {
  return <Twin />;
}

export function LocalView(): unknown {
  const Local = () => null;
  let Changed = () => null;
  Changed = () => null;
  { const Local = Panel; <Local />; }
  <Changed />;
  return <>{"🦀"}<Local>{count("local")}</Local><Local /></>;
}

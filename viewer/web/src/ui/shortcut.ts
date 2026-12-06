export function shortcut(key: string) {
  const mac = navigator.platform.startsWith("Mac");
  return {
    label: `${mac ? "⌘" : "Ctrl"} ${key}`,
    aria: `${mac ? "Meta" : "Control"}+${key}`,
  };
}

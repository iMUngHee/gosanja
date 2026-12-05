export const themes = ["Tokyo Night", "Catppuccin", "Dracula"] as const;
export type Theme = (typeof themes)[number];

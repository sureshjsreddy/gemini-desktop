export type ConcreteThemeId =
  | "soft-dark"
  | "warm-dusk"
  | "platinum-dark"
  | "platinum-white"
  | "gemini-aurora"
  | "cyber-emerald";

export type ThemeId = ConcreteThemeId | "adaptive";

export type FontSize = "normal" | "comfortable";

export const DARK_CONCRETE_THEMES: ConcreteThemeId[] = [
  "soft-dark",
  "warm-dusk",
  "platinum-dark",
  "gemini-aurora",
  "cyber-emerald",
];

export const LIGHT_CONCRETE_THEMES: ConcreteThemeId[] = ["platinum-white"];

export function isConcreteThemeId(id: string | null | undefined): id is ConcreteThemeId {
  return (
    id === "soft-dark" ||
    id === "warm-dusk" ||
    id === "platinum-dark" ||
    id === "platinum-white" ||
    id === "gemini-aurora" ||
    id === "cyber-emerald"
  );
}

/**
 * Resolves which concrete CSS `data-theme` attribute applies given committed selection,
 * temporary hover preview (`Esc`-revertable), OS dark preference, and adaptive endpoints.
 */
export function resolveEffectiveTheme(params: {
  selected: ThemeId;
  preview: ThemeId | null;
  prefersDark: boolean;
  darkTheme: ConcreteThemeId;
  lightTheme: ConcreteThemeId;
}): ConcreteThemeId {
  const activeChoice = params.preview ?? params.selected;
  if (activeChoice === "adaptive") {
    return params.prefersDark ? params.darkTheme : params.lightTheme;
  }
  return activeChoice;
}

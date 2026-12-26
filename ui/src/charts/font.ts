import dataFontUrl from "@fontsource-variable/archivo/files/archivo-latin-wdth-normal.woff2?url";

/**
 * Canvas text cannot ask for a width axis value, so this registers Archivo again under a second name
 * with its width range pinned to the narrow data width. The browser clamps to that range.
 */
export const DATA_FAMILY = "Archivo Data";

let loading: Promise<boolean> | null = null;

export function loadDataFont(): Promise<boolean> {
  loading ??= (async () => {
    try {
      const w = getComputedStyle(document.documentElement).getPropertyValue("--wdth-data").trim() || "88";
      const face = new FontFace(DATA_FAMILY, `url(${dataFontUrl})`, {
        weight: "100 900",
        stretch: `${w}%`,
        featureSettings: '"tnum"',
      } as FontFaceDescriptors);
      document.fonts.add(await face.load());
      return true;
    } catch {
      return false; // The chart keeps its fallback font.
    }
  })();
  return loading;
}

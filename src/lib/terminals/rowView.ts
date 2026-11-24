import type { TerminalInfo } from "../generated/TerminalInfo";

export type RowTone = "running" | "exited" | "idle";

const MAX_CHARS = 40;

/** First 40 characters plus `…` when longer. */
export function clip(text: string): string {
  const chars = Array.from(text);
  return chars.length > MAX_CHARS ? chars.slice(0, MAX_CHARS).join("") + "…" : text;
}

/** What a sidebar terminal row shows: ellipsized text, the full text for `title`, and the tone. */
export function terminalRowView(t: TerminalInfo): { text: string; title: string; tone: RowTone } {
  if (t.exitMarker) {
    const suffix = ` · exited ${t.exitMarker.code}`;
    return {
      text: clip(t.exitMarker.label) + suffix,
      title: t.exitMarker.label + suffix,
      tone: "exited",
    };
  }
  if (t.running && t.foreground) {
    return { text: clip(t.foreground.label), title: t.foreground.label, tone: "running" };
  }
  return { text: clip(t.shellName), title: t.shellName, tone: "idle" };
}

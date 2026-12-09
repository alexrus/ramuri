import type { IconName } from "../ui/icons";

// keys lower-case; matched case-insensitively like VS Code
const NAMES: Record<string, IconName> = {
  "package.json": "file-json",
  "cargo.toml": "file-cog",
  ".gitignore": "file-cog",
  ".editorconfig": "file-cog",
  ".env": "file-cog",
  dockerfile: "file-terminal",
  makefile: "file-terminal",
  readme: "file-text",
  license: "file-badge",
};

const EXTS: Record<string, IconName> = {};
const add = (icon: IconName, exts: string) => exts.split(" ").forEach((e) => (EXTS[e] = icon));
add("file-code", "ts tsx js jsx mjs cjs svelte vue rs go py java kt swift c h cpp rb php css scss html sql");
add("file-json", "json jsonc");
add("file-cog", "toml yml yaml ini env lock");
add("file-terminal", "sh zsh bash");
add("file-text", "md txt rst");
add("file-image", "png jpg jpeg gif svg webp ico");

export function fileIcon(name: string): IconName {
  const lower = name.toLowerCase();
  if (NAMES[lower]) return NAMES[lower];
  if (/\.(test|spec)\.[^.]+$/.test(lower)) return "file-check";
  const dot = lower.lastIndexOf(".");
  return (dot > 0 && EXTS[lower.slice(dot + 1)]) || "file";
}

export const folderIcon = (open: boolean): IconName => (open ? "folder-open" : "folder");

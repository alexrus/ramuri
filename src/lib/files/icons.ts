import { generateManifest } from "material-icon-theme";

/** Icon URLs for a tree row; `light` is set only when the light theme uses a different icon. */
export type IconUrls = { dark: string; light: string | null };

type Names = Record<string, string> | undefined;

// URLs only: each SVG stays its own asset (see build.assetsInlineLimit in vite.config.ts)
const assets = import.meta.glob("/node_modules/material-icon-theme/icons/*.svg", {
  query: "?url",
  import: "default",
  eager: true,
}) as Record<string, string>;
const byFile = new Map(Object.entries(assets).map(([k, url]) => [k.slice(k.lastIndexOf("/") + 1), url]));

const m = generateManifest();

function url(id: string): string {
  const path = m.iconDefinitions?.[id]?.iconPath ?? "";
  return byFile.get(path.slice(path.lastIndexOf("/") + 1)) ?? byFile.get("file.svg")!;
}

/** VS Code order: exact name (as written, then lower-case), then the longest extension. */
function lookup(name: string, names: Names, exts: Names): string | undefined {
  const lower = name.toLowerCase();
  const hit = names?.[name] ?? names?.[lower];
  if (hit) return hit;
  for (let i = lower.indexOf("."); i >= 0; i = lower.indexOf(".", i + 1)) {
    const id = exts?.[lower.slice(i + 1)];
    if (id) return id;
  }
}

function pair(dark: string, light: string | undefined): IconUrls {
  return { dark: url(dark), light: light && light !== dark ? url(light) : null };
}

const files = new Map<string, IconUrls>();
const folders = new Map<string, IconUrls>();

export function fileIcon(name: string): IconUrls {
  let r = files.get(name);
  if (!r) {
    const dark = lookup(name, m.fileNames, m.fileExtensions) ?? m.file ?? "file";
    r = pair(dark, lookup(name, m.light?.fileNames, m.light?.fileExtensions));
    files.set(name, r);
  }
  return r;
}

export function folderIcon(name: string, open: boolean): IconUrls {
  const key = `${open ? 1 : 0}${name}`;
  let r = folders.get(key);
  if (!r) {
    const lower = name.toLowerCase();
    const names = open ? m.folderNamesExpanded : m.folderNames;
    const light = open ? m.light?.folderNamesExpanded : m.light?.folderNames;
    const dark = names?.[lower] ?? (open ? m.folderExpanded : m.folder) ?? "folder";
    r = pair(dark, light?.[lower]);
    folders.set(key, r);
  }
  return r;
}

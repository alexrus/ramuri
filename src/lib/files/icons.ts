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

type Manifest = ReturnType<typeof generateManifest>;
let manifest: Manifest | undefined;
// built on first use: generateManifest() costs ~100 ms and the panel module loads at app start
const man = (): Manifest => (manifest ??= generateManifest());

function url(id: string): string {
  const path = man().iconDefinitions?.[id]?.iconPath ?? "";
  return byFile.get(path.slice(path.lastIndexOf("/") + 1)) ?? byFile.get("file.svg")!;
}

type Hit = { id: string; key: string; byName: boolean };

/** VS Code order: exact name (as written, then lower-case), then the longest extension. */
function lookup(name: string, names: Names, exts: Names): Hit | undefined {
  const lower = name.toLowerCase();
  for (const key of [name, lower]) if (names?.[key]) return { id: names[key], key, byName: true };
  for (let i = lower.indexOf("."); i >= 0; i = lower.indexOf(".", i + 1)) {
    const key = lower.slice(i + 1);
    if (exts?.[key]) return { id: exts[key], key, byName: false };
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
    const m = man();
    const hit = lookup(name, m.fileNames, m.fileExtensions);
    // the light override must come from the same entry the dark icon matched, never a broader one
    const light = hit && (hit.byName ? m.light?.fileNames : m.light?.fileExtensions)?.[hit.key];
    r = pair(hit?.id ?? m.file ?? "file", light);
    files.set(name, r);
  }
  return r;
}

export function folderIcon(name: string, open: boolean): IconUrls {
  const key = `${open ? 1 : 0}${name}`;
  let r = folders.get(key);
  if (!r) {
    const m = man();
    const lower = name.toLowerCase();
    const names = open ? m.folderNamesExpanded : m.folderNames;
    const light = open ? m.light?.folderNamesExpanded : m.light?.folderNames;
    const dark = names?.[lower] ?? (open ? m.folderExpanded : m.folder) ?? "folder";
    r = pair(dark, light?.[lower]);
    folders.set(key, r);
  }
  return r;
}

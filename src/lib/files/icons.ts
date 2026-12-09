import { generateManifest } from "material-icon-theme";

/** Icon URLs for a tree row; `light` is set only when the light theme uses a different icon. */
export type IconUrls = { dark: string; light: string | null };

type Names = Record<string, string> | undefined;

// URLs only, never inlined: each SVG stays its own asset, fetched when shown
const assets = import.meta.glob("/node_modules/material-icon-theme/icons/*.svg", {
  query: "?url&no-inline",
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

const lowered = new WeakMap<object, Record<string, string>>();
/** The map with lower-case keys, built once per map: VS Code matches names case-insensitively. */
function ci(map: Names): Names {
  if (!map) return map;
  let r = lowered.get(map);
  if (!r) {
    r = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), v]));
    lowered.set(map, r);
  }
  return r;
}

/** An exact-case entry wins over one that differs only in case. */
const byName = (map: Names, name: string): string | undefined => map?.[name] ?? ci(map)?.[name.toLowerCase()];

/** VS Code order: file name (any case), then the longest extension. */
function lookup(name: string, names: Names, exts: Names): Hit | undefined {
  const lower = name.toLowerCase();
  const id = byName(names, name);
  if (id) return { id, key: name, byName: true };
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
    const light = hit && (hit.byName ? byName(m.light?.fileNames, hit.key) : m.light?.fileExtensions?.[hit.key]);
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
    const names = open ? m.folderNamesExpanded : m.folderNames;
    const light = open ? m.light?.folderNamesExpanded : m.light?.folderNames;
    const dark = byName(names, name) ?? (open ? m.folderExpanded : m.folder) ?? "folder";
    r = pair(dark, byName(light, name));
    folders.set(key, r);
  }
  return r;
}

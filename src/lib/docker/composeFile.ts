/** Compose file path relative to the repo root; `null` for one outside it (or with `..`). */
export function composeFileRel(root: string, path: string): string | null {
  const base = root.endsWith("/") ? root : `${root}/`;
  if (!path.startsWith(base)) return null;
  const rel = path.slice(base.length);
  return rel.split("/").includes("..") ? null : rel;
}

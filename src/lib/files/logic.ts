import { rowLetter } from "../branch-view/changes";
import type { WorktreeFile } from "../generated/WorktreeFile";

export type TreeNode = {
  name: string;
  path: string;
  dir: boolean;
  children: TreeNode[];
  letter: string | null;
  changed: boolean;
};

export function fileLetters(files: WorktreeFile[]): Map<string, string> {
  return new Map(files.map((f) => [f.path, rowLetter(f, f.worktreeStatus !== "." ? "changes" : "staged")]));
}

const byName = (a: TreeNode, b: TreeNode) =>
  Number(b.dir) - Number(a.dir) || a.name.toLowerCase().localeCompare(b.name.toLowerCase());

export function buildTree(paths: string[], letters: Map<string, string>, changedOnly: boolean): TreeNode[] {
  const root: TreeNode = { name: "", path: "", dir: true, children: [], letter: null, changed: false };
  for (const p of paths) {
    const letter = letters.get(p) ?? null;
    if (changedOnly && !letter) continue;
    // A trailing slash (untracked nested repo) yields an empty last segment, dropped here: it stays a leaf.
    const parts = p.split("/").filter(Boolean);
    let node = root;
    parts.forEach((name, i) => {
      if (i === parts.length - 1) {
        node.children.push({ name, path: p, dir: false, children: [], letter, changed: false });
        return;
      }
      const path = parts.slice(0, i + 1).join("/");
      let dir = node.children.find((c) => c.dir && c.path === path);
      if (!dir) node.children.push((dir = { name, path, dir: true, children: [], letter: null, changed: false }));
      node = dir;
    });
  }
  const finish = (n: TreeNode): boolean => {
    n.children.sort(byName);
    n.changed = n.dir ? n.children.map(finish).some(Boolean) : n.letter !== null;
    return n.changed;
  };
  finish(root);
  return root.children;
}

function subsequence(text: string, q: string): boolean {
  let i = 0;
  for (const c of text) if (c === q[i] && ++i === q.length) return true;
  return q.length === 0;
}

export function quickOpen(paths: string[], query: string, limit = 50): string[] {
  const q = query.toLowerCase();
  if (!q) return [];
  return paths
    .filter((p) => subsequence(p.toLowerCase(), q))
    .map((p) => ({ p, inName: subsequence(p.slice(p.lastIndexOf("/") + 1).toLowerCase(), q) }))
    .sort((a, b) => Number(b.inName) - Number(a.inName) || a.p.length - b.p.length)
    .slice(0, limit)
    .map((x) => x.p);
}

export function reconcileTabs(
  tabs: string[],
  preview: string | null,
  paths: Set<string>,
  letters: Map<string, string>,
  dirty: Set<string>,
): { tabs: string[]; preview: string | null } {
  const keep = (p: string) => paths.has(p) || letters.has(p) || dirty.has(p);
  return { tabs: tabs.filter(keep), preview: preview !== null && keep(preview) ? preview : null };
}

export function lineSeparator(text: string): "\r\n" | "\n" {
  const i = text.indexOf("\n");
  return i > 0 && text[i - 1] === "\r" ? "\r\n" : "\n";
}

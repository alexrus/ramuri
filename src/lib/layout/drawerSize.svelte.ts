/** Drawer size as a fraction of its container; in memory only, survives tab/branch/repo switches. */
export interface DrawerFraction {
  value: number;
  readonly default: number;
}

/** Commit drawer anchored right: fraction of the tab body width. */
export const drawerRight: DrawerFraction = $state({ value: 0.78, default: 0.78 });

/** Commit drawer anchored bottom: fraction of the tab body height. */
export const drawerBottom: DrawerFraction = $state({ value: 0.55, default: 0.55 });

/** Part of the commit list that always stays visible next to the drawer. */
export const MIN_LIST_VISIBLE = 160;

/** Smallest bottom drawer height. */
export const MIN_DRAWER_HEIGHT = 200;

/** Drawer size in px for a container size; the visible list keeps MIN_LIST_VISIBLE, which wins over `min`. Unknown container (0): `min`. */
export function drawerPx(fraction: number, container: number, min: number): number {
  if (!(container > 0)) return min;
  return Math.max(0, Math.min(container - MIN_LIST_VISIBLE, Math.max(min, fraction * container)));
}

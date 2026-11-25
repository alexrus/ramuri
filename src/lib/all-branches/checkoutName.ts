/** Local branch name to use when checking out `<remote>/<name>`. */
export function checkoutName(localNames: string[], remote: string, name: string): string {
  const taken = new Set(localNames);
  if (!taken.has(name)) return name;
  const prefixed = `${remote}-${name}`;
  if (!taken.has(prefixed)) return prefixed;
  for (let n = 2; ; n++) {
    const candidate = `${prefixed}-${n}`;
    if (!taken.has(candidate)) return candidate;
  }
}

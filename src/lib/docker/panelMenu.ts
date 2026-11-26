/**
 * Calls `close` on any window click or Escape (a panel's ⋯ menu stops the
 * propagation of its own clicks). Returns the cleanup that removes the listeners.
 */
export function closeOnOutside(close: () => void): () => void {
  const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
  window.addEventListener("click", close);
  window.addEventListener("keydown", onKey);
  return () => {
    window.removeEventListener("click", close);
    window.removeEventListener("keydown", onKey);
  };
}

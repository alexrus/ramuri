// jsdom has no HTMLDialogElement.prototype.showModal / show / close.
// Minimal stand-ins: toggle the `open` attribute and fire `close` like a browser would.
if (typeof HTMLDialogElement !== "undefined" && typeof HTMLDialogElement.prototype.showModal !== "function") {
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.show = function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.removeAttribute("open");
    // Browsers fire `close` asynchronously, after close() returns.
    queueMicrotask(() => this.dispatchEvent(new Event("close")));
  };
}

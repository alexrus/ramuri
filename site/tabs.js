// Feature tabs: click or arrow keys swap the visible panel (WAI-ARIA tabs pattern).
// A classic script on purpose: module scripts do not run when the page is opened from disk.
(function () {
  function select(tabs, next, focus) {
    tabs.forEach(function (tab) {
      var on = tab === next;
      tab.setAttribute("aria-selected", on ? "true" : "false");
      tab.setAttribute("tabindex", on ? "0" : "-1");
      var panel = document.getElementById(tab.getAttribute("aria-controls"));
      if (panel) panel.hidden = !on;
    });
    if (focus) next.focus();
  }

  function wire(list) {
    var tabs = Array.prototype.slice.call(list.querySelectorAll('[role="tab"]'));
    tabs.forEach(function (tab, i) {
      tab.addEventListener("click", function () {
        select(tabs, tab, false);
      });
      tab.addEventListener("keydown", function (e) {
        var last = tabs.length - 1;
        var to;
        if (e.key === "ArrowRight") to = i === last ? 0 : i + 1;
        else if (e.key === "ArrowLeft") to = i === 0 ? last : i - 1;
        else if (e.key === "Home") to = 0;
        else if (e.key === "End") to = last;
        else return;
        e.preventDefault();
        select(tabs, tabs[to], true);
      });
    });
  }

  function init() {
    Array.prototype.forEach.call(document.querySelectorAll('[role="tablist"]'), wire);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();

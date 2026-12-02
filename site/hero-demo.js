// Puts the live demo (demo/index.html, the real app on recorded data) in the hero on wide
// screens: loads the iframe, scales the 1440 x 900 window to the column, and swaps out the
// screenshot once the app has loaded. Narrow screens and no-JS keep the screenshot.
// A classic script on purpose: module scripts do not run when the page is opened from disk.
(function () {
  var WIDTH = 1440;
  var HEIGHT = 900;
  var MIN_SCREEN = 860;

  function init() {
    var fig = document.querySelector(".hero-shot");
    var frame = fig && fig.querySelector(".live-frame");
    var iframe = frame && frame.querySelector("iframe");
    if (!iframe || window.innerWidth < MIN_SCREEN) return;

    function fit() {
      var scale = fig.clientWidth / WIDTH;
      iframe.style.transform = "scale(" + scale + ")";
      frame.style.height = Math.round(HEIGHT * scale) + "px";
    }

    var picture = fig.querySelector("picture");
    iframe.addEventListener("load", function () {
      if (picture) picture.hidden = true;
    });
    iframe.setAttribute("src", iframe.getAttribute("data-src"));
    frame.hidden = false;
    fit();
    if ("ResizeObserver" in window) new ResizeObserver(fit).observe(fig);
    else window.addEventListener("resize", fit);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();

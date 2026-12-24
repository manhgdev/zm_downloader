(function () {
  "use strict";
  var d = document, root = d.documentElement;

  // Scroll reveal
  var els = [].slice.call(d.querySelectorAll(".rv"));
  if ("IntersectionObserver" in window) {
    var io = new IntersectionObserver(function (items) {
      items.forEach(function (it) {
        if (it.isIntersecting) { it.target.classList.add("in"); io.unobserve(it.target); }
      });
    }, { threshold: 0.12, rootMargin: "0px 0px -40px 0px" });
    els.forEach(function (el) { io.observe(el); });
  } else {
    els.forEach(function (el) { el.classList.add("in"); });
  }

  // Spotlight on cards
  [].forEach.call(d.querySelectorAll(".card"), function (c) {
    c.addEventListener("pointermove", function (e) {
      var r = c.getBoundingClientRect();
      c.style.setProperty("--x", e.clientX - r.left + "px");
      c.style.setProperty("--y", e.clientY - r.top + "px");
    });
  });

  // Copy command
  [].forEach.call(d.querySelectorAll("[data-copy]"), function (btn) {
    btn.addEventListener("click", function () {
      var code = btn.parentNode.querySelector("code");
      if (!code || !navigator.clipboard) return;
      navigator.clipboard.writeText(code.textContent).then(function () {
        var old = btn.innerHTML;
        btn.innerHTML = '<svg class="ico"><use href="#i-check"/></svg>';
        setTimeout(function () { btn.innerHTML = old; }, 1400);
      });
    });
  });

  // Typing demo in mock input
  var field = d.querySelector("[data-type]");
  if (field && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
    var urls = [
      "https://www.youtube.com/watch?v=ys_iaP5KNdg",
      "https://www.tiktok.com/@user/video/7237370304337628442",
      "https://x.com/historyinmemes/status/1790637656616943991",
      "https://example.com/media/playlist.m3u8"
    ], u = 0, i = 0, dir = 1;
    (function tick() {
      var s = urls[u];
      i += dir;
      field.textContent = s.slice(0, i);
      var wait = dir > 0 ? 38 : 14;
      if (i >= s.length) { dir = -1; wait = 2200; }
      else if (i <= 0) { dir = 1; u = (u + 1) % urls.length; wait = 500; }
      setTimeout(tick, wait);
    })();
  }
})();

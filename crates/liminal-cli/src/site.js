// The script every page of a site `lim build` writes carries, unless
// scripts are off: a search box, a copy button for each code block, the
// sidebar and table of contents opened on wide screens, and keyboard focus
// for regions that scroll. No dependencies; nothing leaves the site.
(function () {
  "use strict";
  var script = document.currentScript;
  var root = script ? new URL("..", script.src) : null;
  var status = document.createElement("div");
  status.className = "liminal-status";
  status.setAttribute("role", "status");
  document.body.appendChild(status);
  function say(text) {
    status.textContent = text;
  }

  // Wide screens show the sidebar and contents open, narrow ones folded.
  // The stylesheet shows them where it can style a <details> element's
  // content; opening them too tells assistive technology they are open,
  // and does it in browsers whose stylesheet cannot.
  function fold(selector, rem) {
    var details = document.querySelector(selector);
    if (!details || !window.matchMedia) return;
    var query = window.matchMedia("(min-width: " + rem + "rem)");
    details.open = query.matches;
    var follow = function () {
      details.open = query.matches;
    };
    if (query.addEventListener) query.addEventListener("change", follow);
  }
  fold(".liminal-pages > details", 48.0625);
  fold(".liminal-toc > details", 75);

  // A region that scrolls sideways, such as a long line of code or a wide
  // table, takes keyboard focus so it can be scrolled without a mouse.
  var scrollers = document.querySelectorAll(
    "main pre, main .liminal-table, main .math.display, .liminal-toc"
  );
  function focusable() {
    for (var i = 0; i < scrollers.length; i++) {
      var region = scrollers[i];
      var scrolls =
        region.scrollWidth > region.clientWidth + 1 ||
        region.scrollHeight > region.clientHeight + 1;
      if (scrolls && !region.hasAttribute("tabindex")) {
        region.setAttribute("tabindex", "0");
        region.setAttribute("data-liminal-focus", "");
      } else if (!scrolls && region.hasAttribute("data-liminal-focus")) {
        region.removeAttribute("tabindex");
        region.removeAttribute("data-liminal-focus");
      }
    }
  }
  focusable();
  var resized = null;
  window.addEventListener("resize", function () {
    clearTimeout(resized);
    resized = setTimeout(focusable, 150);
  });

  // A copy button on each code block.
  function copy(text, button) {
    function done() {
      button.textContent = "Copied";
      say("Copied to the clipboard");
      setTimeout(function () {
        button.textContent = "Copy";
      }, 1500);
    }
    function fallback() {
      var area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      try {
        if (document.execCommand("copy")) done();
      } catch (e) {
        say("Could not copy");
      }
      document.body.removeChild(area);
    }
    if (navigator.clipboard && window.isSecureContext) {
      navigator.clipboard.writeText(text).then(done, fallback);
    } else {
      fallback();
    }
  }
  var blocks = document.querySelectorAll("main pre > code");
  for (var i = 0; i < blocks.length; i++) {
    (function (code) {
      var pre = code.parentNode;
      var wrap = document.createElement("div");
      wrap.className = "liminal-pre";
      pre.parentNode.insertBefore(wrap, pre);
      wrap.appendChild(pre);
      var button = document.createElement("button");
      button.type = "button";
      button.className = "liminal-copy";
      button.textContent = "Copy";
      button.setAttribute("aria-label", "Copy code");
      button.addEventListener("click", function () {
        copy(code.textContent, button);
      });
      wrap.appendChild(button);
    })(blocks[i]);
  }

  // The search box, in the bar at the top. The index is loaded on first use.
  var header = document.querySelector(".liminal-header");
  if (!header || !root || !window.fetch) return;
  var form = document.createElement("form");
  form.className = "liminal-search";
  form.setAttribute("role", "search");
  var input = document.createElement("input");
  input.type = "search";
  input.placeholder = "Search";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("aria-label", "Search this site");
  input.setAttribute("aria-controls", "liminal-results");
  var list = document.createElement("ul");
  list.id = "liminal-results";
  list.className = "liminal-results";
  list.hidden = true;
  form.appendChild(input);
  form.appendChild(list);
  header.appendChild(form);

  var index = null;
  var loading = null;
  function load() {
    if (!loading) {
      loading = fetch(new URL("search-index.json", root))
        .then(function (response) {
          if (!response.ok) throw new Error(response.status);
          return response.json();
        })
        .then(function (data) {
          index = data.pages.map(function (page) {
            return {
              title: page[0],
              url: page[1],
              low: page[0].toLowerCase(),
              sections: page[2].map(function (s) {
                return {
                  id: s[0],
                  heading: s[1],
                  text: s[2],
                  low: (s[1] + "\n" + s[2] + "\n" + s[3]).toLowerCase(),
                };
              }),
            };
          });
        })
        .catch(function () {
          index = [];
          say("Search is not available here: serve the site over HTTP to search it.");
        });
    }
    return loading;
  }

  function count(haystack, term) {
    var n = 0;
    var at = haystack.indexOf(term);
    while (at !== -1 && n < 10) {
      n++;
      at = haystack.indexOf(term, at + term.length);
    }
    return n;
  }

  // Pages that hold every term, best first: a term in the title counts
  // most, then in a heading, then in the text.
  function search(query) {
    var terms = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!terms.length || !index) return [];
    var found = [];
    index.forEach(function (page) {
      var best = null;
      var total = 0;
      var all = terms.every(function (term) {
        var hit = page.low.indexOf(term) !== -1;
        page.sections.forEach(function (section) {
          if (section.low.indexOf(term) !== -1) hit = true;
        });
        return hit;
      });
      if (!all) return;
      terms.forEach(function (term) {
        if (page.low.indexOf(term) !== -1) total += 20;
      });
      page.sections.forEach(function (section) {
        var score = 0;
        terms.forEach(function (term) {
          if (section.heading.toLowerCase().indexOf(term) !== -1) score += 5;
          score += count(section.low, term);
        });
        total += score;
        if (score > 0 && (!best || score > best.score)) best = { section: section, score: score };
      });
      found.push({ page: page, best: best && best.section, score: total });
    });
    found.sort(function (a, b) {
      return b.score - a.score || (a.page.title < b.page.title ? -1 : 1);
    });
    return found.slice(0, 10).map(function (hit) {
      return { hit: hit, terms: terms };
    });
  }

  // The text around the first term found, with the terms marked.
  function snippet(text, terms, into) {
    var low = text.toLowerCase();
    var at = -1;
    terms.forEach(function (term) {
      var found = low.indexOf(term);
      if (found !== -1 && (at === -1 || found < at)) at = found;
    });
    var start = Math.max(0, at - 50);
    var shown = (start > 0 ? "…" : "") + text.slice(start, start + 160) + (text.length > start + 160 ? "…" : "");
    var lower = shown.toLowerCase();
    var pos = 0;
    while (pos < shown.length) {
      var next = -1;
      var length = 0;
      terms.forEach(function (term) {
        var found = lower.indexOf(term, pos);
        if (found !== -1 && (next === -1 || found < next)) {
          next = found;
          length = term.length;
        }
      });
      if (next === -1) {
        into.appendChild(document.createTextNode(shown.slice(pos)));
        break;
      }
      into.appendChild(document.createTextNode(shown.slice(pos, next)));
      var mark = document.createElement("mark");
      mark.textContent = shown.slice(next, next + length);
      into.appendChild(mark);
      pos = next + length;
    }
  }

  function show(results) {
    list.textContent = "";
    if (!input.value.trim()) {
      list.hidden = true;
      return;
    }
    results.forEach(function (result) {
      var hit = result.hit;
      var item = document.createElement("li");
      var link = document.createElement("a");
      var id = hit.best && hit.best.id;
      link.href = new URL(hit.page.url + (id ? "#" + id : ""), root).href;
      var title = document.createElement("span");
      title.className = "liminal-result-title";
      title.textContent = hit.page.title;
      if (hit.best && hit.best.heading && hit.best.heading !== hit.page.title) {
        title.textContent += " › " + hit.best.heading;
      }
      link.appendChild(title);
      var text = (hit.best && hit.best.text) || (hit.page.sections[0] && hit.page.sections[0].text) || "";
      if (text) {
        var part = document.createElement("span");
        part.className = "liminal-result-text";
        snippet(text, result.terms, part);
        link.appendChild(part);
      }
      item.appendChild(link);
      list.appendChild(item);
    });
    if (!results.length) {
      var none = document.createElement("li");
      none.className = "liminal-result-none";
      none.textContent = index && index.length === 0 ? "Search is not available." : "No pages match.";
      list.appendChild(none);
    }
    list.hidden = false;
    say(results.length === 1 ? "1 page found" : results.length + " pages found");
  }

  var timer = null;
  input.addEventListener("input", function () {
    clearTimeout(timer);
    timer = setTimeout(function () {
      load().then(function () {
        show(search(input.value));
      });
    }, 60);
  });
  input.addEventListener("focus", load);
  form.addEventListener("submit", function (event) {
    event.preventDefault();
    var first = list.querySelector("a");
    if (first) window.location.href = first.href;
  });
  function links() {
    return Array.prototype.slice.call(list.querySelectorAll("a"));
  }
  form.addEventListener("keydown", function (event) {
    var all = links();
    var at = all.indexOf(document.activeElement);
    if (event.key === "ArrowDown" && all.length) {
      event.preventDefault();
      all[Math.min(at + 1, all.length - 1)].focus();
    } else if (event.key === "ArrowUp" && at !== -1) {
      event.preventDefault();
      if (at === 0) input.focus();
      else all[at - 1].focus();
    } else if (event.key === "Escape") {
      list.hidden = true;
      input.focus();
    }
  });
  document.addEventListener("click", function (event) {
    if (!form.contains(event.target)) list.hidden = true;
  });
  document.addEventListener("keydown", function (event) {
    var target = event.target;
    var typing = target && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
    if (event.key === "/" && !typing && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      input.focus();
    }
  });
})();

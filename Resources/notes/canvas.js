// An Obsidian canvas (JSON Canvas 1.0), read only: Swift hands it over
// (CanvasRendering) with every card's Markdown already a reading-view
// payload; this lays the cards out, draws the edges, pans and zooms, and
// says what was pressed. A card's Markdown is drawn by reader.js — the
// same renderer and DOMPurify as a note's reading view. Nothing here
// loads from anywhere but overterm-note:, and a link card is its address,
// never the page it names.
"use strict";

(function () {
  const post = (message) => window.webkit?.messageHandlers?.note?.postMessage(message);
  const SVG = "http://www.w3.org/2000/svg";
  const viewport = document.getElementById("viewport");
  const world = document.getElementById("world");
  const line = document.getElementById("note-line");
  let view = { x: 0, y: 0, zoom: 1 };
  let shownPath = null;
  let bounds = null;
  const MIN_ZOOM = 0.05, MAX_ZOOM = 4;

  const vaultURL = (vault, path) => vault + path.split("/").map(encodeURIComponent).join("/");

  /** A preset (1–6) as the theme's colour, a hex as itself, else nothing. */
  function colour(value) {
    if (typeof value !== "string") return null;
    if (/^[1-6]$/.test(value)) return `var(--canvas-${value})`;
    if (/^#[0-9a-f]{3,8}$/i.test(value)) return value;
    return null;
  }

  function apply() {
    world.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.zoom})`;
    viewport.style.backgroundSize = `${24 * view.zoom}px ${24 * view.zoom}px`;
    viewport.style.backgroundPosition = `${view.x}px ${view.y}px`;
  }

  function fit() {
    if (!bounds) return;
    const pad = 60;
    const width = Math.max(1, bounds.maxX - bounds.minX), height = Math.max(1, bounds.maxY - bounds.minY);
    const zoom = Math.min(1, (innerWidth - pad * 2) / width, (innerHeight - pad * 2) / height);
    view.zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));
    view.x = (innerWidth - width * view.zoom) / 2 - bounds.minX * view.zoom;
    view.y = (innerHeight - height * view.zoom) / 2 - bounds.minY * view.zoom;
    apply();
  }

  /** Zoom by `factor` keeping the point (`cx`, `cy`) of the window still. */
  function zoomBy(factor, cx = innerWidth / 2, cy = innerHeight / 2) {
    const zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, view.zoom * factor));
    const k = zoom / view.zoom;
    view.x = cx - (cx - view.x) * k;
    view.y = cy - (cy - view.y) * k;
    view.zoom = zoom;
    apply();
  }

  // MARK: Cards

  function place(element, node) {
    element.style.left = node.x + "px";
    element.style.top = node.y + "px";
    element.style.width = node.width + "px";
    element.style.height = node.height + "px";
    element.dataset.id = node.id;
  }

  function cardShell(node, kind) {
    const card = document.createElement("div");
    card.className = "card " + kind;
    place(card, node);
    const c = colour(node.color);
    if (c) {
      card.style.borderColor = c;
      card.style.background = `color-mix(in srgb, ${c} 10%, var(--bg))`;
    }
    return card;
  }

  function titled(card, text) {
    const title = document.createElement("div");
    title.className = "card-title";
    title.textContent = text;
    card.appendChild(title);
  }

  function content(card) {
    const box = document.createElement("div");
    box.className = "card-content";
    card.appendChild(box);
    return box;
  }

  function group(node) {
    const element = document.createElement("div");
    element.className = "group";
    place(element, node);
    const c = colour(node.color);
    if (c) {
      element.style.borderColor = c;
      element.style.background = `color-mix(in srgb, ${c} 8%, transparent)`;
    }
    if (node.background) {
      element.style.backgroundImage = `url("${node.background.replace(/["\\]/g, "")}")`;
      element.style.backgroundSize = node.backgroundStyle === "ratio" ? "contain" : node.backgroundStyle === "repeat" ? "auto" : "cover";
      element.style.backgroundRepeat = node.backgroundStyle === "repeat" ? "repeat" : "no-repeat";
    }
    if (node.label) {
      const label = document.createElement("div");
      label.className = "group-label";
      label.textContent = node.label;
      if (c) label.style.color = c;
      element.appendChild(label);
    }
    return element;
  }

  function fileCard(node, data) {
    const kind = node.kind;
    const opens = kind !== "missing";
    const card = cardShell(node, { note: "file note", drawing: "file note", image: "image", audio: "media", video: "media", pdf: "pdf" }[kind] || (kind === "missing" ? "missing" : "other"));
    if (opens) {
      card.classList.add("opens");
      card.dataset.open = node.path;
      if (node.anchor) card.dataset.anchor = node.anchor;
    }
    const name = node.name.replace(/\.md$/i, "") + (node.anchor ? " › " + node.anchor.replace(/^\^/, "^") : "");
    titled(card, name);
    const box = content(card);
    const src = node.path ? vaultURL(data.vault, node.path) : null;
    if (kind === "note" || kind === "drawing") {
      if (node.card) cards.push([box, node.card]);
      else box.textContent = "Open to read it.";
    } else if (kind === "image") {
      const img = document.createElement("img");
      img.src = src;
      img.alt = node.name;
      img.draggable = false;
      box.appendChild(img);
    } else if (kind === "audio" || kind === "video") {
      const medium = document.createElement(kind);
      medium.controls = true;
      medium.preload = "metadata";
      medium.src = src;
      box.appendChild(medium);
    } else if (kind === "pdf") {
      const frame = document.createElement("iframe");
      frame.className = "pdf";
      frame.title = node.path;
      frame.src = src + (node.page ? "#page=" + node.page : "");
      box.appendChild(frame);
    } else if (kind === "missing") {
      box.textContent = "Not in the vault.";
    } else {
      box.textContent = kind === "canvas" ? "A canvas — open it." : "Open it.";
    }
    return card;
  }

  function linkCard(node) {
    const card = cardShell(node, "link opens");
    card.dataset.url = node.url;
    titled(card, "Link");
    const box = content(card);
    const url = document.createElement("div");
    url.className = "url";
    url.textContent = node.url;
    const hint = document.createElement("div");
    hint.className = "hint";
    hint.textContent = "Not loaded here — press to open it.";
    box.append(url, hint);
    return card;
  }

  // MARK: Edges

  function anchor(node, side) {
    switch (side) {
      case "top": return { x: node.x + node.width / 2, y: node.y, dx: 0, dy: -1 };
      case "bottom": return { x: node.x + node.width / 2, y: node.y + node.height, dx: 0, dy: 1 };
      case "left": return { x: node.x, y: node.y + node.height / 2, dx: -1, dy: 0 };
      default: return { x: node.x + node.width, y: node.y + node.height / 2, dx: 1, dy: 0 };
    }
  }

  /** The side facing the other node, when the file names none. */
  function facing(from, to) {
    const dx = to.x + to.width / 2 - (from.x + from.width / 2);
    const dy = to.y + to.height / 2 - (from.y + from.height / 2);
    if (Math.abs(dx) * from.height > Math.abs(dy) * from.width) return dx > 0 ? "right" : "left";
    return dy > 0 ? "bottom" : "top";
  }

  function arrowhead(tip, from, fill) {
    const angle = Math.atan2(tip.y - from.y, tip.x - from.x);
    const size = 12, spread = 0.45;
    const a = { x: tip.x - size * Math.cos(angle - spread), y: tip.y - size * Math.sin(angle - spread) };
    const b = { x: tip.x - size * Math.cos(angle + spread), y: tip.y - size * Math.sin(angle + spread) };
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", `M${tip.x},${tip.y} L${a.x},${a.y} L${b.x},${b.y} Z`);
    path.style.fill = fill;
    path.style.stroke = fill;
    path.style.strokeWidth = "1";
    return path;
  }

  function edges(data, byId, svg, labels) {
    let drawn = 0;
    for (const edge of data.edges) {
      const from = byId.get(edge.fromNode), to = byId.get(edge.toNode);
      if (!from || !to) continue;
      const p0 = anchor(from, edge.fromSide || facing(from, to));
      const p3 = anchor(to, edge.toSide || facing(to, from));
      const distance = Math.hypot(p3.x - p0.x, p3.y - p0.y);
      const reach = Math.max(30, Math.min(distance / 2, 150));
      const c1 = { x: p0.x + p0.dx * reach, y: p0.y + p0.dy * reach };
      const c2 = { x: p3.x + p3.dx * reach, y: p3.y + p3.dy * reach };
      const stroke = colour(edge.color) || "var(--muted)";
      const path = document.createElementNS(SVG, "path");
      path.setAttribute("d", `M${p0.x},${p0.y} C${c1.x},${c1.y} ${c2.x},${c2.y} ${p3.x},${p3.y}`);
      path.style.stroke = stroke;
      path.dataset.edge = edge.id;
      svg.appendChild(path);
      if (edge.toEnd === "arrow") svg.appendChild(arrowhead(p3, c2, stroke));
      if (edge.fromEnd === "arrow") svg.appendChild(arrowhead(p0, c1, stroke));
      if (edge.label) {
        const mid = {
          x: 0.125 * p0.x + 0.375 * c1.x + 0.375 * c2.x + 0.125 * p3.x,
          y: 0.125 * p0.y + 0.375 * c1.y + 0.375 * c2.y + 0.125 * p3.y,
        };
        const label = document.createElement("div");
        label.className = "edge-label";
        label.style.left = mid.x + "px";
        label.style.top = mid.y + "px";
        label.textContent = edge.label;
        labels.push(label);
      }
      drawn += 1;
    }
    return drawn;
  }

  // MARK: Showing

  let cards = [];
  let edgeCount = 0;

  function show(data) {
    OT.setUp({ ...data, text: "", links: {}, embeds: {}, properties: [], lineOffset: 0 });
    world.replaceChildren();
    cards = [];
    const byId = new Map();
    const groups = [], others = [], labels = [];
    bounds = null;
    for (const node of data.nodes) {
      byId.set(node.id, node);
      bounds = bounds
        ? { minX: Math.min(bounds.minX, node.x), minY: Math.min(bounds.minY, node.y), maxX: Math.max(bounds.maxX, node.x + node.width), maxY: Math.max(bounds.maxY, node.y + node.height) }
        : { minX: node.x, minY: node.y, maxX: node.x + node.width, maxY: node.y + node.height };
      if (node.type === "group") groups.push(group(node));
      else if (node.type === "text") {
        const card = cardShell(node, "text");
        cards.push([content(card), node.card]);
        others.push(card);
      } else if (node.type === "file") others.push(fileCard(node, data));
      else if (node.type === "link") others.push(linkCard(node));
    }
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("class", "edges");
    edgeCount = edges(data, byId, svg, labels);
    // Groups below everything, then the edges, then the cards in the file's order.
    world.append(...groups, svg, ...others, ...labels);
    for (const [box, card] of cards) OT.renderCard(box, card);
    line.textContent = data.truncated ? `${data.truncated} more cards not shown` : data.nodes.length ? "" : "An empty canvas";
    if (shownPath !== data.path) {
      shownPath = data.path;
      fit();
    } else {
      apply();
    }
    post({ rendered: true, canvas: groups.length + others.length });
  }

  // MARK: Pan, zoom, press

  let press = null;
  let panned = false;
  const interactive = (target) => target.closest("a, button, input, audio, video, iframe, summary, .card-content pre");

  viewport.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || interactive(event.target)) return;
    press = { id: event.pointerId, x: event.clientX, y: event.clientY, viewX: view.x, viewY: view.y };
    panned = false;
  });
  window.addEventListener("pointermove", (event) => {
    if (!press || event.pointerId !== press.id) return;
    const dx = event.clientX - press.x, dy = event.clientY - press.y;
    if (!panned && Math.hypot(dx, dy) < 4) return;
    if (!panned) {
      panned = true;
      viewport.classList.add("panning");
      window.getSelection()?.removeAllRanges();
    }
    view.x = press.viewX + dx;
    view.y = press.viewY + dy;
    apply();
  });
  window.addEventListener("pointerup", () => {
    press = null;
    viewport.classList.remove("panning");
  });

  viewport.addEventListener("click", (event) => {
    if (panned) {
      panned = false;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.target.closest("a, button, input, audio, video, iframe, summary")) return;
    const card = event.target.closest(".card.opens");
    if (!card) return;
    event.preventDefault();
    if (card.dataset.url) return post({ external: card.dataset.url });
    if (card.dataset.open) post({ openFile: card.dataset.open, anchor: card.dataset.anchor || null, newTab: event.metaKey });
  }, true);

  /** Over a card whose text scrolls that way, the card scrolls; else the canvas pans. */
  function scrollsInside(target, dx, dy) {
    for (let node = target; node && node !== viewport; node = node.parentElement) {
      if (!node.classList || !node.classList.contains("card-content")) continue;
      if (dy && node.scrollHeight > node.clientHeight) {
        if ((dy < 0 && node.scrollTop > 0) || (dy > 0 && node.scrollTop + node.clientHeight < node.scrollHeight - 1)) return true;
      }
      if (dx && node.scrollWidth > node.clientWidth) {
        if ((dx < 0 && node.scrollLeft > 0) || (dx > 0 && node.scrollLeft + node.clientWidth < node.scrollWidth - 1)) return true;
      }
      return false;
    }
    return false;
  }

  viewport.addEventListener("wheel", (event) => {
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault();
      zoomBy(Math.exp(-event.deltaY * 0.01), event.clientX, event.clientY);
      return;
    }
    if (scrollsInside(event.target, event.deltaX, event.deltaY)) return;
    event.preventDefault();
    view.x -= event.deltaX;
    view.y -= event.deltaY;
    apply();
  }, { passive: false });

  // A trackpad's pinch, as WebKit hands it over.
  let gestureZoom = 1;
  window.addEventListener("gesturestart", (event) => {
    event.preventDefault();
    gestureZoom = view.zoom;
  });
  window.addEventListener("gesturechange", (event) => {
    event.preventDefault();
    zoomBy((gestureZoom * event.scale) / view.zoom, event.clientX, event.clientY);
  });
  window.addEventListener("gestureend", (event) => event.preventDefault());

  document.getElementById("zoom").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-zoom]");
    if (!button) return;
    if (button.dataset.zoom === "in") zoomBy(1.25);
    else if (button.dataset.zoom === "out") zoomBy(0.8);
    else fit();
  });

  document.addEventListener("keydown", (event) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "+" || event.key === "=") zoomBy(1.25);
    else if (event.key === "-") zoomBy(0.8);
    else if (event.key === "0") fit();
    else return;
    event.preventDefault();
  });

  window.addEventListener("resize", () => apply());

  window.OT.canvas = show;
  /** What is on the canvas — for checks. */
  window.OT.canvasInfo = () => ({
    cards: world.querySelectorAll(".card, .group").length,
    edges: edgeCount,
    zoom: view.zoom,
    text: [...world.querySelectorAll(".card")].map((card) => card.innerText).join("\n"),
  });
})();

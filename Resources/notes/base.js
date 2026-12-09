// An Obsidian base (Bases, `.base`), read only: Swift runs its views over
// the vault (BaseQuery, BaseRendering) and hands each one's rows over; this
// draws them — a tab a view, a table with its columns (a heading sorts the
// rows shown), cards with their covers, a list — and says which file a row
// opens. Every value goes in as text (textContent), never as HTML or in an
// attribute; nothing loads from anywhere but overterm-note:. Used by the
// reading view (```base blocks, ![[x.base]]) and by a .base file's page.
"use strict";

(function () {
  const states = [];

  const vaultURL = (vault, path) => vault + path.split("/").map(encodeURIComponent).join("/");

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = text;
    return node;
  }

  function open(state, path, event) {
    if (!path) return;
    event.preventDefault();
    event.stopPropagation();
    state.options.post({ openFile: path, newTab: event.metaKey });
  }

  /** A cell's parts: text, a vault file's as a link that opens it. */
  function fill(state, node, cell) {
    if (cell.st === "error" || cell.st === "unsupported") node.classList.add("base-" + cell.st);
    cell.t.forEach(([text, path], i) => {
      if (i) node.append(", ");
      if (path) {
        const a = el("a", "internal-link base-link", text);
        a.href = "#";
        a.addEventListener("click", (event) => open(state, path, event));
        node.append(a);
      } else {
        node.append(text);
      }
    });
  }

  /** The rows of each group, sorted by the heading pressed — else as the app sorted them. */
  function sortedRows(state, rows) {
    if (!state.sort) return rows;
    const { column, ascending } = state.sort;
    const key = (row) => row.c[column] ? row.c[column].s : null;
    return rows.map((row, i) => [row, i]).sort(([a, i], [b, j]) => {
      const x = key(a), y = key(b);
      if ((x === null) !== (y === null)) return x === null ? 1 : -1;
      if (x === null) return i - j;
      let order;
      if (typeof x === "number" && typeof y === "number") order = x - y;
      else order = String(x).localeCompare(String(y), undefined, { numeric: true, sensitivity: "base" });
      if (order === 0) return i - j;
      return ascending ? order : -order;
    }).map(([row]) => row);
  }

  function table(state, view) {
    const box = el("div", "base-table-box");
    const t = el("table", "base-table notes-table");
    const head = el("tr");
    view.columns.forEach((column, i) => {
      const th = el("th");
      const button = el("button", "base-sort", column.title);
      button.type = "button";
      button.title = "Sort the rows shown by " + column.title;
      if (state.sort && state.sort.column === i) button.append(state.sort.ascending ? " ▲" : " ▼");
      button.addEventListener("click", (event) => {
        event.stopPropagation();
        state.sort = state.sort && state.sort.column === i ? { column: i, ascending: !state.sort.ascending } : { column: i, ascending: true };
        render(state);
      });
      th.append(button);
      head.append(th);
    });
    const thead = el("thead");
    thead.append(head);
    t.append(thead);
    const body = el("tbody");
    for (const group of view.groups) {
      if (group.title !== null) {
        const tr = el("tr", "base-group");
        const td = el("td", null, group.title === "" ? "(none)" : group.title);
        td.colSpan = Math.max(1, view.columns.length);
        tr.append(td);
        body.append(tr);
      }
      for (const row of sortedRows(state, group.rows)) {
        const tr = el("tr", "base-row");
        tr.addEventListener("click", (event) => open(state, row.p, event));
        row.c.forEach((cell) => {
          const td = el("td");
          fill(state, td, cell);
          tr.append(td);
        });
        body.append(tr);
      }
    }
    t.append(body);
    if (view.summaries && view.summaries.some((s) => s !== null)) {
      const tr = el("tr", "base-summary");
      for (const summary of view.summaries) tr.append(el("td", null, summary ?? ""));
      const tfoot = el("tfoot");
      tfoot.append(tr);
      t.append(tfoot);
    }
    box.append(t);
    return box;
  }

  function cards(state, view) {
    const box = el("div", "base-cards-box");
    const size = Number(view.cardSize) || 200;
    for (const group of view.groups) {
      if (group.title !== null) box.append(el("div", "base-group-title", group.title === "" ? "(none)" : group.title));
      const grid = el("div", "base-cards");
      grid.style.gridTemplateColumns = `repeat(auto-fill, minmax(${size}px, 1fr))`;
      for (const row of sortedRows(state, group.rows)) {
        const card = el("div", "base-card base-row");
        card.addEventListener("click", (event) => open(state, row.p, event));
        if (row.cover || view.imageAspectRatio) {
          const cover = el("div", "base-cover");
          const ratio = Number(view.imageAspectRatio) || 0.5;
          cover.style.aspectRatio = String(1 / ratio);
          if (row.cover && row.cover.image) {
            const img = el("img");
            img.src = row.cover.image;
            img.alt = "";
            img.style.objectFit = view.imageFit === "contain" ? "contain" : "cover";
            cover.append(img);
          } else if (row.cover && row.cover.color) {
            cover.style.background = row.cover.color;
          } else if (row.cover && row.cover.remote) {
            cover.append(el("span", "base-remote", "Remote image — not loaded"));
            cover.title = row.cover.remote;
          }
          card.append(cover);
        }
        card.append(el("div", "base-card-title", row.name));
        view.columns.forEach((column, i) => {
          if (column.id === "file.name" || column.id === "file.basename") return;
          const cell = row.c[i];
          if (!cell || !cell.t.length) return;
          const line = el("div", "base-card-field");
          line.append(el("span", "base-card-key", column.title));
          const value = el("span", "base-card-value");
          fill(state, value, cell);
          line.append(value);
          card.append(line);
        });
        grid.append(card);
      }
      box.append(grid);
    }
    return box;
  }

  function list(state, view) {
    const box = el("div", "base-list-box");
    for (const group of view.groups) {
      if (group.title !== null) box.append(el("div", "base-group-title", group.title === "" ? "(none)" : group.title));
      const ul = el("ul", "base-list");
      for (const row of sortedRows(state, group.rows)) {
        const li = el("li", "base-row");
        const a = el("a", "internal-link base-link", row.name);
        a.href = "#";
        a.addEventListener("click", (event) => open(state, row.p, event));
        li.append(a);
        view.columns.forEach((column, i) => {
          if (column.id === "file.name" || column.id === "file.basename") return;
          const cell = row.c[i];
          if (!cell || !cell.t.length) return;
          li.append(" — ");
          const span = el("span");
          fill(state, span, cell);
          li.append(span);
        });
        ul.append(li);
      }
      box.append(ul);
    }
    return box;
  }

  function render(state) {
    const { holder, base } = state;
    holder.textContent = "";
    holder.classList.add("base-root");
    if (base.problem) {
      holder.append(el("div", "notes-table-error base-error", "This base can't be read: " + base.problem));
      return;
    }
    const views = base.views || [];
    const selected = Math.min(Math.max(0, state.selected), views.length - 1);
    const bar = el("div", "base-bar");
    views.forEach((view, i) => {
      const tab = el("button", "base-tab" + (i === selected ? " selected" : ""), view.name);
      tab.type = "button";
      tab.dataset.viewIndex = String(i);
      tab.setAttribute("aria-pressed", i === selected ? "true" : "false");
      tab.addEventListener("click", (event) => {
        event.stopPropagation();
        state.selected = i;
        state.sort = null;
        render(state);
        state.options.post({ rendered: true, baseView: views[i].name });
      });
      bar.append(tab);
    });
    const view = views[selected];
    if (!view) return;
    const shown = view.groups.reduce((n, g) => n + g.rows.length, 0);
    bar.append(el("span", "base-count", view.error ? "" : `${shown} ${shown === 1 ? "result" : "results"}`));
    holder.append(bar);
    const section = el("div", "base-view");
    section.dataset.drawnAs = view.drawnAs;
    for (const notice of view.notices) section.append(el("div", "notes-table-empty base-notice", notice));
    if (view.error) {
      section.append(el("div", "notes-table-error base-error", view.error));
    } else if (!shown) {
      section.append(el("div", "notes-table-empty", "No files match."));
    } else if (view.drawnAs === "cards") {
      section.append(cards(state, view));
    } else if (view.drawnAs === "list") {
      section.append(list(state, view));
    } else {
      section.append(table(state, view));
    }
    holder.append(section);
  }

  /** A base into `holder`; `options.post` tells the app what was pressed. */
  function draw(holder, base, options) {
    for (let i = states.length - 1; i >= 0; i--) if (!states[i].holder.isConnected || states[i].holder === holder) states.splice(i, 1);
    const state = { holder, base, selected: base.selected || 0, sort: null, options };
    states.push(state);
    render(state);
  }

  /** What is drawn — for the app's checks. */
  function info() {
    return states.filter((s) => s.holder.isConnected).map((s) => {
      const view = (s.base.views || [])[s.selected];
      return {
        path: s.base.path,
        views: (s.base.views || []).map((v) => v.name),
        selected: view ? view.name : null,
        drawnAs: view ? view.drawnAs : null,
        rows: s.holder.querySelectorAll(".base-row").length,
        text: s.holder.innerText,
      };
    });
  }

  /** A `.base` file's own page: the reading view's settings, then the base over the page. */
  function page(data) {
    window.OT.setUp({ ...data, text: "", links: {}, embeds: {}, properties: [], lineOffset: 0, base: data.vault, breaks: true });
    const main = document.getElementById("note");
    const post = (message) => window.webkit?.messageHandlers?.note?.postMessage(message);
    draw(main, data, { post, vault: data.vault });
    post({ rendered: true, baseRows: main.querySelectorAll(".base-row").length });
  }

  window.OTBase = { draw, info, page };
})();

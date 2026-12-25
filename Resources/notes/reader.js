// A note's reading view: markdown-it with Obsidian's syntax on top —
// [[wikilinks]] and ![[embeds]], #tags, ==highlights==, %%comments%%,
// $math$, - [ ] tasks, > [!callouts], mermaid — sanitized by DOMPurify.
// Swift resolves what a link means and hands it over (NoteReaderView);
// this only draws, and posts back what was clicked.
"use strict";

(function () {
  const post = (message) => window.webkit?.messageHandlers?.note?.postMessage(message);
  let payload = { text: "", links: {}, embeds: {}, properties: [], lineOffset: 0, vault: "", base: "", breaks: true };
  const mermaidCache = new Map();
  // A diagram's source, by index: not in an attribute, where DOMPurify
  // drops any value with `-->` in it — every flowchart arrow.
  let mermaidSources = [];
  let mermaidReady = false;
  // mermaid.min.js runs every `.mermaid` element at the page's load unless
  // told not to; the reader draws its own, through render().
  if (window.mermaid) mermaid.startOnLoad = false;
  // Embedded drawings, by index — their targets, out of the attributes too.
  let drawingKeys = [];
  // Embedded PDFs, by index: their paths and pages.
  let pdfKeys = [];
  // Bases shown in the note (```base, ![[x.base]]), by index: their keys in payload.bases.
  let baseKeys = [];

  const escapeHtml = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const vaultURL = (path) => payload.vault + path.split("/").map(encodeURIComponent).join("/");

  // MARK: Wikilinks and embeds

  function parseInner(inner) {
    inner = inner.replace(/\\\|/g, "|");
    let alias = null;
    const bar = inner.indexOf("|");
    if (bar >= 0) { alias = inner.slice(bar + 1); inner = inner.slice(0, bar); }
    let target = inner, anchor = null;
    const hash = inner.indexOf("#");
    if (hash >= 0) { target = inner.slice(0, hash); anchor = inner.slice(hash + 1); }
    return { target: target.trim(), anchor, alias };
  }

  function wikilinks(md) {
    md.inline.ruler.before("link", "wikilink", (state, silent) => {
      const src = state.src;
      let start = state.pos, embed = false;
      if (src.charCodeAt(start) === 0x21 && src.startsWith("[[", start + 1)) { embed = true; start += 1; }
      else if (!src.startsWith("[[", start)) return false;
      const end = src.indexOf("]]", start + 2);
      if (end < 0 || end > state.posMax) return false;
      const inner = src.slice(start + 2, end);
      if (!inner || inner.includes("\n") || inner.includes("[[")) return false;
      if (!silent) {
        const token = state.push("wikilink", "", 0);
        token.meta = { inner, embed };
      }
      state.pos = end + 2;
      return true;
    });
    md.renderer.rules.wikilink = (tokens, idx, _options, env) => {
      const { inner, embed } = tokens[idx].meta;
      const link = parseInner(inner);
      return embed ? renderEmbed(md, link, inner, env) : renderLink(link);
    };
  }

  function renderLink({ target, anchor, alias }) {
    const resolved = target === "" ? { path: payload.path, kind: "note" } : payload.links[target];
    let text = alias;
    if (!text) {
      const shownAnchor = anchor && anchor.startsWith("^") ? null : anchor;
      text = target === "" ? (shownAnchor ?? anchor ?? "") : shownAnchor ? `${target} > ${shownAnchor}` : target;
    }
    const classes = "internal-link" + (resolved ? "" : " unresolved");
    return `<a href="#" class="${classes}" data-target="${escapeHtml(target)}" data-anchor="${escapeHtml(anchor ?? "")}">${escapeHtml(text)}</a>`;
  }

  function renderEmbed(md, link, inner, env) {
    const resolved = link.target === "" ? { path: payload.path, kind: "note" } : payload.links[link.target];
    if (!resolved) return `<span class="embed missing">${escapeHtml(inner)}</span>`;
    if (payload.drawings && payload.drawings[link.target]) {
      return `<div class="embed drawing" data-drawing="${drawingKeys.push(link.target) - 1}"></div>`;
    }
    // A base: its views drawn by base.js once the HTML is sanitized.
    if (resolved.kind === "base") {
      const key = "embed:" + link.target + (link.anchor ? "#" + link.anchor : "");
      return `<div class="base-embed" data-base="${baseKeys.push(key) - 1}"></div>`;
    }
    if (resolved.kind === "image") {
      let size = "";
      const m = link.alias && link.alias.match(/^(\d+)(?:x(\d+))?$/);
      if (m) size = ` width="${m[1]}"` + (m[2] ? ` height="${m[2]}"` : "");
      const alt = link.alias && !m ? link.alias : link.target;
      return `<img src="${escapeHtml(vaultURL(resolved.path))}" alt="${escapeHtml(alt)}"${size}>`;
    }
    if (resolved.kind === "note") {
      const key = link.target + (link.anchor ? "#" + link.anchor : "");
      const text = payload.embeds[key];
      const depth = (env && env.depth) || 0;
      if (text === undefined || depth >= 3) return renderLink(link);
      const title = `<a href="#" class="embed-title internal-link" data-target="${escapeHtml(link.target)}" data-anchor="${escapeHtml(link.anchor ?? "")}">${escapeHtml(link.alias || key)}</a>`;
      return `<div class="embed">${title}${md.render(text, { depth: depth + 1 })}</div>`;
    }
    // A PDF of the vault: WebKit's own viewer in a frame, at `#page=N`,
    // made once the HTML is sanitized (DOMPurify takes every frame out).
    if (resolved.kind === "pdf") {
      const m = link.anchor && link.anchor.match(/^page=(\d+)$/i);
      const index = pdfKeys.push({ path: resolved.path, page: m ? Number(m[1]) : null }) - 1;
      return `<div class="embed pdf">${renderLink(link)}<div class="pdf-frame" data-pdf="${index}"></div></div>`;
    }
    // The vault's own audio and video (NOTE-G4): a player, loaded through
    // overterm-note: as an image is — never from elsewhere.
    const ext = (resolved.path.split(".").pop() || "").toLowerCase();
    const medium = AUDIO.has(ext) ? "audio" : VIDEO.has(ext) ? "video" : null;
    if (medium) {
      const src = escapeHtml(vaultURL(resolved.path));
      return `<div class="embed media"><${medium} controls preload="metadata" src="${src}" title="${escapeHtml(link.alias || link.target)}"></${medium}></div>`;
    }
    return `<div class="embed file">${renderLink(link)}</div>`;
  }

  const AUDIO = new Set(["mp3", "m4a", "wav", "ogg", "flac", "aac"]);
  const VIDEO = new Set(["mp4", "m4v", "mov", "webm", "ogv"]);

  // MARK: Tags, highlights, comments, math

  function tags(md) {
    md.inline.ruler.after("wikilink", "tag", (state, silent) => {
      const src = state.src, pos = state.pos;
      if (src.charCodeAt(pos) !== 0x23) return false;
      if (pos > 0 && !/[\s(]/.test(src[pos - 1])) return false;
      const m = src.slice(pos + 1).match(/^[\p{L}\p{N}_\/-]+/u);
      if (!m || !/[^\p{N}]/u.test(m[0])) return false;
      if (!silent) {
        const token = state.push("tag", "", 0);
        token.content = m[0].replace(/\/+$/, "");
      }
      state.pos = pos + 1 + m[0].length;
      return true;
    });
    md.renderer.rules.tag = (tokens, idx) =>
      `<a href="#" class="tag" data-tag="${escapeHtml(tokens[idx].content)}">#${escapeHtml(tokens[idx].content)}</a>`;
  }

  /** `==text==`, and `%%hidden%%` within a line. */
  function marks(md) {
    md.inline.ruler.before("emphasis", "mark", (state, silent) => {
      const src = state.src, pos = state.pos;
      if (src.charCodeAt(pos) !== 0x3d || src.charCodeAt(pos + 1) !== 0x3d) return false;
      const end = src.indexOf("==", pos + 2);
      if (end < 0 || end > state.posMax || end === pos + 2) return false;
      if (/\s/.test(src[pos + 2]) || /\s/.test(src[end - 1])) return false;
      if (!silent) {
        state.push("mark_open", "mark", 1);
        const max = state.posMax;
        state.pos = pos + 2;
        state.posMax = end;
        state.md.inline.tokenize(state);
        state.posMax = max;
        state.push("mark_close", "mark", -1);
      }
      state.pos = end + 2;
      return true;
    });
    md.inline.ruler.before("emphasis", "comment", (state, silent) => {
      const src = state.src, pos = state.pos;
      if (!src.startsWith("%%", pos)) return false;
      const end = src.indexOf("%%", pos + 2);
      if (end < 0 || end > state.posMax) return false;
      state.pos = end + 2;
      return true;
    });
    // A comment that is whole lines: `%%` to the line that ends it.
    md.block.ruler.before("paragraph", "comment_block", (state, startLine, endLine, silent) => {
      const first = state.src.slice(state.bMarks[startLine] + state.tShift[startLine], state.eMarks[startLine]);
      if (!first.startsWith("%%")) return false;
      let line = startLine;
      let rest = first.slice(2);
      while (!rest.includes("%%")) {
        line += 1;
        if (line >= endLine) return false;
        rest = state.src.slice(state.bMarks[line] + state.tShift[line], state.eMarks[line]);
      }
      if (silent) return true;
      state.line = line + 1;
      return true;
    });
  }

  function renderMath(source, display) {
    try {
      return katex.renderToString(source, { displayMode: display, throwOnError: false, output: "htmlAndMathml" });
    } catch (error) {
      return `<span class="math-error">${escapeHtml(source)}</span>`;
    }
  }

  function math(md) {
    md.inline.ruler.after("escape", "math_inline", (state, silent) => {
      const src = state.src, pos = state.pos;
      if (src.charCodeAt(pos) !== 0x24) return false;
      const display = src.charCodeAt(pos + 1) === 0x24;
      const open = display ? 2 : 1;
      if (!display && /\s/.test(src[pos + 1] ?? " ")) return false;
      let end = pos + open;
      for (;;) {
        end = src.indexOf(display ? "$$" : "$", end);
        if (end < 0 || end > state.posMax) return false;
        if (src[end - 1] !== "\\") break;
        end += 1;
      }
      if (end === pos + open) return false;
      if (!display && (/\s/.test(src[end - 1]) || /\d/.test(src[end + 1] ?? ""))) return false;
      if (!silent) {
        const token = state.push("math", "", 0);
        token.content = src.slice(pos + open, end);
        token.meta = { display };
      }
      state.pos = end + open;
      return true;
    });
    md.block.ruler.before("fence", "math_block", (state, startLine, endLine, silent) => {
      const start = state.bMarks[startLine] + state.tShift[startLine];
      const first = state.src.slice(start, state.eMarks[startLine]);
      if (!first.startsWith("$$")) return false;
      const sameLine = first.slice(2);
      if (sameLine.trimEnd().endsWith("$$") && sameLine.trim().length > 2) {
        if (!silent) {
          const token = state.push("math_block", "", 0);
          token.content = sameLine.trimEnd().slice(0, -2);
          token.map = [startLine, startLine + 1];
        }
        state.line = startLine + 1;
        return true;
      }
      let line = startLine + 1;
      const body = sameLine.trim() ? [sameLine] : [];
      for (; line < endLine; line++) {
        const text = state.src.slice(state.bMarks[line] + state.tShift[line], state.eMarks[line]);
        if (text.trimEnd().endsWith("$$")) {
          body.push(text.trimEnd().slice(0, -2));
          break;
        }
        body.push(text);
      }
      if (line >= endLine) return false;
      if (silent) return true;
      const token = state.push("math_block", "", 0);
      token.content = body.join("\n");
      token.map = [startLine, line + 1];
      state.line = line + 1;
      return true;
    });
    md.renderer.rules.math = (tokens, idx) => renderMath(tokens[idx].content, tokens[idx].meta.display);
    md.renderer.rules.math_block = (tokens, idx) => `<div class="math-block">${renderMath(tokens[idx].content, true)}</div>`;
  }

  // MARK: Tasks, headings, fences

  /** `- [ ] text`: a checkbox that knows its line in the file, so a click
   *  ticks it there. Inside an embed it only shows. */
  function tasks(md) {
    md.core.ruler.after("inline", "tasks", (state) => {
      const tokens = state.tokens;
      const depth = (state.env && state.env.depth) || 0;
      for (let i = 2; i < tokens.length; i++) {
        const inline = tokens[i];
        if (inline.type !== "inline" || tokens[i - 1].type !== "paragraph_open" || tokens[i - 2].type !== "list_item_open") continue;
        const m = inline.content.match(/^\[(.)\][ \t]/);
        if (!m) continue;
        const item = tokens[i - 2];
        const status = m[1];
        const done = status === "x" || status === "X";
        item.attrJoin("class", "task" + (done ? " done" : ""));
        item.attrSet("data-status", status.toLowerCase() === "x" ? "x" : status);
        const first = inline.children[0];
        if (first && first.type === "text") first.content = first.content.replace(/^\[.\][ \t]/, "");
        const line = item.map ? item.map[0] + payload.lineOffset : -1;
        const box = new state.Token("html_inline", "", 0);
        const attributes = depth > 0 || line < 0 ? " disabled" : ` data-line="${line}"`;
        box.content = `<input type="checkbox" class="task"${done ? " checked" : ""}${attributes}>`;
        inline.children.unshift(box);
      }
    });
  }

  function headings(md) {
    md.core.ruler.push("heading_ids", (state) => {
      const seen = new Map();
      for (let i = 0; i < state.tokens.length - 1; i++) {
        if (state.tokens[i].type !== "heading_open") continue;
        const text = state.tokens[i + 1].content;
        let slug = text.toLowerCase().trim().replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "") || "section";
        const count = seen.get(slug) || 0;
        seen.set(slug, count + 1);
        if (count) slug += "-" + count;
        state.tokens[i].attrSet("id", slug);
        state.tokens[i].attrSet("data-heading", text);
      }
    });
  }

  /** Shell blocks a note can run: ▶ Run in terminal, asked first by the app. */
  const runnable = new Set(["bash", "sh", "zsh", "shell", "console", "shell-session"]);

  function fences(md) {
    const fallback = md.renderer.rules.fence;
    md.renderer.rules.fence = (tokens, idx, options, env, self) => {
      const token = tokens[idx];
      const language = token.info.trim().split(/\s+/)[0].toLowerCase();
      const depth = (env && env.depth) || 0;
      // Inside a quote or a callout the app reads no fence (`> ```bash`): neither runs nor tabulates there.
      let quoted = 0;
      for (let i = 0; i < idx; i++) {
        if (tokens[i].type === "blockquote_open") quoted++;
        else if (tokens[i].type === "blockquote_close") quoted--;
      }
      const line = token.map && depth === 0 && quoted === 0 ? token.map[0] + payload.lineOffset : -1;
      if (language === "mermaid") return `<div class="mermaid" data-diagram="${mermaidSources.push(token.content) - 1}"></div>`;
      if (language === "math" || language === "latex" && token.content.trim().startsWith("\\begin")) {
        return `<div class="math-block">${renderMath(token.content, true)}</div>`;
      }
      if (language === "dataview" && line >= 0) return notesTable((payload.queries || {})[String(line)]);
      if (language === "base" && line >= 0) return `<div class="base-embed" data-base="${baseKeys.push("line:" + line) - 1}"></div>`;
      const block = fallback(tokens, idx, options, env, self);
      if (runnable.has(language) && line >= 0) {
        return `<div class="runnable">${block}<button type="button" class="run-block" data-line="${line}" title="Asked first, then typed into the selected tab">▶ Run in terminal</button></div>`;
      }
      return block;
    };
  }

  /** A notes table the app ran (NoteQuery): its rows, the note's name a link. */
  function notesTable(table) {
    if (!table) return `<div class="notes-table-error">This table runs when the note is opened from the vault.</div>`;
    if (table.error) return `<div class="notes-table-error">Notes table: ${escapeHtml(table.error)}</div>`;
    if (!table.rows.length) return `<div class="notes-table-empty">No notes match.</div>`;
    const head = table.columns.map((c) => `<th>${escapeHtml(c)}</th>`).join("");
    const rows = table.rows.map((row) => "<tr>" + row.map((cell) => {
      if (cell.p) {
        const target = cell.p.replace(/\.md$/i, "");
        return `<td><a href="#" class="internal" data-target="${escapeHtml(target)}">${escapeHtml(cell.t)}</a></td>`;
      }
      return `<td>${escapeHtml(cell.t)}</td>`;
    }).join("") + "</tr>").join("");
    const more = table.truncated ? `<div class="notes-table-empty">The first ${table.rows.length} shown.</div>` : "";
    return `<table class="notes-table"><thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table>${more}`;
  }

  function highlight(code, language) {
    if (language && window.hljs && hljs.getLanguage(language)) {
      try {
        return hljs.highlight(code, { language, ignoreIllegals: true }).value;
      } catch (error) {}
    }
    return "";
  }

  let md = null;
  function makeRenderer(breaks) {
    return window.markdownit({ html: true, linkify: true, breaks, highlight })
      .use(window.markdownitFootnote)
      .use(wikilinks)
      .use(tags)
      .use(marks)
      .use(math)
      .use(tasks)
      .use(headings)
      .use(fences);
  }

  // MARK: After rendering: callouts, links, mermaid

  const calloutIcons = {
    note: "✎", abstract: "☰", summary: "☰", tldr: "☰", info: "ℹ", todo: "☑", tip: "🔥", hint: "🔥", important: "🔥",
    success: "✓", check: "✓", done: "✓", question: "?", help: "?", faq: "?", warning: "⚠", caution: "⚠", attention: "⚠",
    failure: "✗", fail: "✗", missing: "✗", danger: "⚡", error: "⚡", bug: "🐞", example: "☷", quote: "❝", cite: "❝",
  };

  /** `> [!type]± Title` blockquotes into callouts — foldable with + or -. */
  function callouts(root) {
    for (const quote of [...root.querySelectorAll("blockquote")].reverse()) {
      const first = quote.firstElementChild;
      if (!first || first.tagName !== "P") continue;
      const m = first.innerHTML.match(/^\[!([\w-]+)\]([+-]?)[ \t]*([^\n<]*(?:<(?!br)[^\n]*?)?)(?:<br>\n?|\n|$)/);
      if (!m) continue;
      const type = m[1].toLowerCase();
      const fold = m[2];
      const titleHTML = m[3].trim() || escapeHtml(type.charAt(0).toUpperCase() + type.slice(1));
      first.innerHTML = first.innerHTML.slice(m[0].length);
      if (!first.innerHTML.trim()) first.remove();
      const box = document.createElement(fold ? "details" : "div");
      box.className = "callout";
      box.dataset.callout = type;
      if (fold === "+") box.open = true;
      const title = document.createElement(fold ? "summary" : "div");
      title.className = "callout-title";
      title.innerHTML = `<span class="callout-icon">${calloutIcons[type] ?? "✎"}</span><span>${titleHTML}</span>`;
      const content = document.createElement("div");
      content.className = "callout-content";
      while (quote.firstChild) content.appendChild(quote.firstChild);
      box.append(title, content);
      quote.replaceWith(box);
    }
  }

  function setUpMermaid() {
    if (mermaidReady || !window.mermaid) return;
    // Mermaid 13's "default" and "dark" are new themes; v12's, which notes
    // were drawn with, are "classic" and "classic-dark" now.
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: payload.dark ? "classic-dark" : "classic", fontFamily: "-apple-system, sans-serif" });
    mermaidReady = true;
  }

  let mermaidSerial = 0;
  async function drawMermaid(root) {
    const nodes = [...root.querySelectorAll(".mermaid[data-diagram]")];
    const sources = mermaidSources;
    if (!nodes.length) return;
    setUpMermaid();
    for (const node of nodes) {
      const source = sources[Number(node.dataset.diagram)];
      if (source === undefined) continue;
      const key = (payload.dark ? "d:" : "l:") + source;
      if (!mermaidCache.has(key)) {
        try {
          const { svg } = await mermaid.render("mermaid-" + ++mermaidSerial, source);
          mermaidCache.set(key, { svg });
        } catch (error) {
          // Mermaid 13 throws a MermaidError and draws nothing into the page.
          mermaidCache.set(key, { error: String(error?.message ?? error) });
        }
      }
      if (!node.isConnected) continue;
      const drawn = mermaidCache.get(key);
      // Mermaid 13 builds its SVG escaped, with no sanitizer of its own; it
      // goes through the page's DOMPurify anyway before it reaches the page.
      if (drawn.svg) node.innerHTML = window.DOMPurify ? DOMPurify.sanitize(drawn.svg, svgPurifyOptions) : "";
      else node.innerHTML = `<div class="mermaid-error">${escapeHtml(drawn.error)}</div>`;
      node.removeAttribute("data-diagram");
    }
    // Mermaid 13's own <svg> has the class `mermaid` too: only the roots count.
    post({ rendered: true, mermaid: root.querySelectorAll("div.mermaid > svg").length });
  }

  function properties() {
    if (!payload.properties.length) return "";
    const rows = payload.properties.map(([key, value, list]) => {
      const shown = list ? list.map((item) => `<span class="pill">${escapeHtml(item)}</span>`).join("") : escapeHtml(value);
      return `<div class="property"><span class="key">${escapeHtml(key)}</span><span class="value">${shown}</span></div>`;
    });
    return `<div class="properties">${rows.join("")}</div>`;
  }

  const purifyOptions = {
    ADD_ATTR: ["data-target", "data-anchor", "data-tag", "data-line", "data-status", "data-diagram", "data-heading", "data-callout", "checked", "disabled"],
    FORBID_TAGS: ["style", "form", "iframe", "object", "embed"],
    // DOMPurify's own list, and the app's scheme the vault's images come by.
    ALLOWED_URI_REGEXP: /^(?:(?:(?:f|ht)tps?|mailto|tel|overterm-note):|[^a-z]|[a-z+.\-]+(?:[^a-z+.\-:]|$))/i,
  };

  // A diagram's SVG: its own <style> kept, scripts, handlers and frames out
  // as for a note. Mermaid 13 draws its labels as SVG text (HTML labels are a
  // plugin, not loaded), so no foreignObject and no HTML inside the SVG.
  const svgPurifyOptions = {
    USE_PROFILES: { svg: true, svgFilters: true },
    ADD_TAGS: ["style"],
    FORBID_TAGS: ["form", "iframe", "object", "embed", "script"],
    ALLOWED_URI_REGEXP: purifyOptions.ALLOWED_URI_REGEXP,
  };

  // MARK: Showing

  /** The page's settings from what it was handed: line breaks, the theme. */
  function setUp(next) {
    const breaksChanged = !md || payload.breaks !== next.breaks;
    const darkChanged = payload.dark !== next.dark;
    payload = next;
    if (breaksChanged) md = makeRenderer(next.breaks);
    if (darkChanged) {
      mermaidReady = false;
      document.documentElement.classList.toggle("light", !next.dark);
    }
    for (const [name, value] of Object.entries(next.colors || {})) document.documentElement.style.setProperty("--" + name, value);
    const base = document.querySelector("base") || document.head.appendChild(document.createElement("base"));
    base.href = next.base;
  }

  function render(next) {
    setUp(next);
    const main = document.getElementById("note");
    draw(main, next, 0);
    post({ rendered: true });
    drawExtras(main);
  }

  /**
   * `next`'s Markdown into `main`, sanitized, with what a note's HTML gets
   * after: callouts, images by Obsidian's rules, remote ones held. `depth`
   * above 0 is a card of a canvas: no tasks to tick, no blocks to run.
   */
  let extras = null;
  function draw(main, next, depth) {
    payload = { ...payload, ...next, breaks: payload.breaks, dark: payload.dark };
    mermaidSources = [];
    drawingKeys = [];
    pdfKeys = [];
    baseKeys = [];
    const html = (depth ? "" : properties()) + md.render(next.text, { depth });
    main.innerHTML = window.DOMPurify ? DOMPurify.sanitize(html, purifyOptions) : html;
    callouts(main);
    // Markdown images by Obsidian's rules (Swift resolved them), not the
    // browser's: `![](assets/x.png)` in Projects/ may mean the vault's assets/.
    for (const img of main.querySelectorAll("img[src]")) {
      const src = img.getAttribute("src");
      if (/^[a-z][a-z0-9+.-]*:/i.test(src)) continue;
      let written = src;
      try { written = decodeURIComponent(src); } catch (error) {}
      const resolved = payload.links["md:" + written] || payload.links["md:" + written.replace(/^\.\//, "")];
      if (resolved) img.setAttribute("src", vaultURL(resolved.path));
    }
    remoteHolders(main);
    for (const a of main.querySelectorAll("a[href]")) {
      const href = a.getAttribute("href");
      if (/^[a-z][a-z0-9+.-]*:/i.test(href) && !href.startsWith("overterm-note:")) a.classList.add("external");
    }
    extras = { keys: drawingKeys, drawings: payload.drawings || {}, pdfs: pdfKeys, bases: baseKeys, baseData: payload.bases || {} };
  }

  /** What draws after the HTML is in: diagrams, drawings, PDFs. */
  function drawExtras(main) {
    const { keys, drawings, pdfs, bases, baseData } = extras;
    drawMermaid(main);
    drawDrawings(main, keys, drawings);
    framePDFs(main, pdfs);
    drawBases(main, bases, baseData);
  }

  // MARK: Bases

  /** Each base in the note drawn by base.js, from what the app ran — read only. */
  function drawBases(root, keys, data) {
    const holders = [...root.querySelectorAll(".base-embed[data-base]")];
    if (!holders.length) return;
    for (const holder of holders) {
      const key = keys[Number(holder.dataset.base)];
      holder.removeAttribute("data-base");
      const base = key !== undefined ? data[key] : undefined;
      if (!base || !window.OTBase) {
        holder.className = "notes-table-error";
        holder.textContent = "This base runs when the note is opened from the vault.";
        continue;
      }
      window.OTBase.draw(holder, base, { post, vault: payload.vault });
    }
    post({ rendered: true, bases: document.querySelectorAll(".base-view").length });
  }

  // MARK: Embedded PDFs

  /** Each `![[doc.pdf]]` a frame of WebKit's PDF viewer, from the vault only. */
  function framePDFs(root, keys) {
    for (const holder of root.querySelectorAll(".pdf-frame[data-pdf]")) {
      const pdf = keys[Number(holder.dataset.pdf)];
      holder.removeAttribute("data-pdf");
      if (!pdf) continue;
      const frame = document.createElement("iframe");
      frame.className = "pdf";
      frame.title = pdf.path;
      frame.addEventListener("load", () => {
        frame.dataset.loaded = "1";
        post({ rendered: true, pdfs: document.querySelectorAll("iframe.pdf[data-loaded]").length });
      });
      frame.src = vaultURL(pdf.path) + (pdf.page ? "#page=" + pdf.page : "");
      holder.replaceWith(frame);
    }
  }

  // MARK: Remote images and media

  /**
   * A note's image or medium on another server loads nothing by itself —
   * the page's policy allows none (the server would learn the reader's
   * address and when the note was read). An image's place is a button that
   * has the app fetch it through its own loader, handed back as data; a
   * medium's, a link to open it in the browser.
   */
  function remoteHolders(main) {
    for (const img of main.querySelectorAll("img[src]")) {
      const src = img.getAttribute("src");
      if (!/^https?:/i.test(src)) continue;
      let host = src;
      try { host = new URL(src).host; } catch (error) {}
      const holder = document.createElement("button");
      holder.type = "button";
      holder.className = "remote-image";
      holder.dataset.remote = src;
      holder.dataset.alt = img.getAttribute("alt") || "";
      holder.title = src;
      holder.textContent = `Remote image from ${host} — Load`;
      holder.addEventListener("click", () => post({ loadImage: src }));
      img.replaceWith(holder);
    }
    for (const medium of main.querySelectorAll("video, audio")) {
      const sources = [medium.getAttribute("src"), ...[...medium.querySelectorAll("source[src]")].map((s) => s.getAttribute("src"))];
      const remote = sources.find((src) => src && /^https?:/i.test(src));
      if (!remote) continue;
      const link = document.createElement("a");
      link.href = remote;
      link.className = "external remote-media";
      link.textContent = "Remote media — open in the browser";
      medium.replaceWith(link);
    }
  }

  /** What the app fetched for a remote image: in every place it shows. */
  function remoteImage(src, data) {
    for (const holder of document.querySelectorAll("button.remote-image")) {
      if (holder.dataset.remote !== src) continue;
      const img = document.createElement("img");
      img.src = data;
      img.alt = holder.dataset.alt;
      img.title = src;
      holder.replaceWith(img);
    }
  }

  /** Settings ▸ Notes says load them: each asked for once. */
  function loadRemoteImages() {
    const asked = new Set();
    for (const holder of document.querySelectorAll("button.remote-image")) {
      if (asked.has(holder.dataset.remote)) continue;
      asked.add(holder.dataset.remote);
      post({ loadImage: holder.dataset.remote });
    }
  }

  // MARK: Embedded drawings

  /** Excalidraw, loaded the first time a note embeds a drawing (it is megabytes). */
  let excalidraw = null;
  function loadExcalidraw() {
    if (excalidraw) return excalidraw;
    window.EXCALIDRAW_ASSET_PATH = "overterm-note://app/excalidraw/";
    const script = (src) =>
      new Promise((resolve, reject) => {
        const tag = document.createElement("script");
        tag.src = src;
        tag.onload = resolve;
        tag.onerror = () => reject(new Error("couldn't load " + src));
        document.head.appendChild(tag);
      });
    excalidraw = script("overterm-note://app/excalidraw/excalidraw.js").then(() => script("overterm-note://app/drawing-file.js"));
    return excalidraw;
  }

  /** Each `![[Drawing.excalidraw]]` as its picture, as Obsidian shows it. */
  async function drawDrawings(root, keys, drawings) {
    const nodes = [...root.querySelectorAll(".embed.drawing[data-drawing]")];
    if (!nodes.length) return;
    try {
      await loadExcalidraw();
    } catch (error) {
      for (const node of nodes) node.textContent = String(error.message || error);
      return;
    }
    const X = window.Draw.Excalidraw;
    let drawn = 0;
    for (const node of nodes) {
      const key = keys[Number(node.dataset.drawing)];
      const drawing = drawings[key];
      if (!drawing || !node.isConnected) continue;
      try {
        const restored = X.restore(DrawingFile.read(drawing.scene, drawing.encoding), null, null);
        const svg = await X.exportToSvg({
          elements: restored.elements,
          appState: { ...restored.appState, exportBackground: false, exportWithDarkMode: payload.dark },
          files: restored.files,
        });
        svg.removeAttribute("width");
        svg.removeAttribute("height");
        node.replaceChildren(svg);
        const title = document.createElement("a");
        title.href = "#";
        title.className = "embed-title internal-link";
        title.dataset.target = key;
        title.dataset.anchor = "";
        title.textContent = key;
        node.prepend(title);
        drawn += 1;
      } catch (error) {
        node.textContent = "This drawing can't be shown: " + String(error.message || error);
      }
    }
    post({ rendered: true, drawings: drawn });
  }

  function scrollToAnchor(anchor) {
    if (!anchor) return false;
    const main = document.getElementById("note");
    let target = null;
    if (anchor.startsWith("^")) {
      const id = anchor.slice(1);
      target = [...main.querySelectorAll("p, li, blockquote, .callout, td")].find((node) => node.textContent.trimEnd().endsWith("^" + id));
    } else {
      const wanted = anchor.toLowerCase().trim();
      target = [...main.querySelectorAll("[data-heading]")].find((node) => node.dataset.heading.toLowerCase().trim() === wanted);
    }
    if (!target) return false;
    target.scrollIntoView({ block: "start" });
    target.classList.remove("flash");
    void target.offsetWidth;
    target.classList.add("flash");
    return true;
  }

  document.addEventListener("click", (event) => {
    const run = event.target.closest("button.run-block");
    if (run) {
      event.preventDefault();
      if (run.dataset.line) post({ runBlock: Number(run.dataset.line) });
      return;
    }
    const box = event.target.closest("input.task");
    if (box) {
      event.preventDefault();
      if (box.dataset.line) post({ toggleTask: Number(box.dataset.line) });
      return;
    }
    const a = event.target.closest("a");
    if (!a) {
      // Inline code that may name a file of the checkout (`a/b.swift:42`):
      // the app decides whether it does.
      const code = event.target.closest("code");
      const text = code && !code.closest("pre") ? code.textContent.trim() : "";
      if (/^[\w.@+\-/]+\.[A-Za-z0-9]+(:\d+(-\d+|:\d+)?)?$/.test(text)) post({ code: text });
      return;
    }
    event.preventDefault();
    if (a.dataset.tag) return post({ tag: a.dataset.tag });
    if (a.dataset.target !== undefined) {
      if (a.dataset.target === "" && a.dataset.anchor) return void scrollToAnchor(a.dataset.anchor);
      return post({ open: a.dataset.target, anchor: a.dataset.anchor || null, newTab: event.metaKey });
    }
    const href = a.getAttribute("href") || "";
    if (href.startsWith("#fn") || href.startsWith("#fnref")) {
      document.getElementById(href.slice(1))?.scrollIntoView({ block: "center" });
      return;
    }
    if (href.startsWith("#")) return void scrollToAnchor(decodeURIComponent(href.slice(1)));
    if (/^[a-z][a-z0-9+.-]*:/i.test(href)) return post({ external: href });
    // A Markdown link into the vault, relative to the note.
    const [path, anchor] = decodeURIComponent(href).split("#");
    post({ open: path, anchor: anchor || null, markdown: true, newTab: event.metaKey });
  });

  window.OT = {
    render,
    /** The canvas page's: its settings, then a card's Markdown into `element`. */
    setUp,
    renderCard: (element, card) => {
      draw(element, card, 1);
      drawExtras(element);
    },
    scrollToAnchor,
    scrollFraction: () => {
      const max = document.documentElement.scrollHeight - innerHeight;
      return max > 0 ? scrollY / max : 0;
    },
    scrollToFraction: (fraction) => window.scrollTo(0, fraction * (document.documentElement.scrollHeight - innerHeight)),
    /** The first source line on screen, for keeping the place in the text. */
    topLine: () => {
      for (const node of document.querySelectorAll("[data-line]")) if (node.getBoundingClientRect().top >= 0) return Number(node.dataset.line);
      return null;
    },
    text: () => document.getElementById("note").innerText,
    remoteImage,
    loadRemoteImages,
    remoteCount: () => document.querySelectorAll("button.remote-image").length,
    baseInfo: () => (window.OTBase ? window.OTBase.info() : null),
    /** A `.base` file's page (base.html): its views over the page. */
    base: (data) => window.OTBase.page(data),
  };
  // Ready once the page is all there — a canvas's script comes after this one.
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", () => post({ ready: true }));
  else post({ ready: true });
})();

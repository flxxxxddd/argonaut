// What someone has pointed at, as its maker sees it: the element, its styles and, where the tools of the page tell it,
// the file it was written in. It runs beside the code of the page, because only there these notes can be read.
((x, y) => {
    let el = document.elementFromPoint(x, y);
    for (;;) {
        if (!el) return null;
        const inner = el.shadowRoot?.elementFromPoint(x, y);
        if (inner && inner !== el) { el = inner; continue }
        if (el.localName === "iframe") {
            let doc = null;
            try { doc = el.contentDocument } catch {}
            const b = el.getBoundingClientRect();
            const next = doc?.elementFromPoint(x -= b.left + el.clientLeft, y -= b.top + el.clientTop);
            if (next) { el = next; continue }
        }
        break;
    }
    const steps = [];
    for (let n = el; n && n.nodeType === 1 && steps.length < 6; n = n.parentElement) {
        let one = n.localName;
        if (n.id) { steps.unshift(one + "#" + CSS.escape(n.id)); break }
        const classes = [...n.classList].filter(c => c.length < 30).slice(0, 3);
        one += classes.map(c => "." + CSS.escape(c)).join("");
        const same = n.parentElement ? [...n.parentElement.children].filter(c => c.localName === n.localName) : [];
        if (same.length > 1) one += `:nth-of-type(${same.indexOf(n) + 1})`;
        steps.unshift(one);
    }
    const css = el.ownerDocument.defaultView.getComputedStyle(el), plain = {};
    const KEYS = ["display", "position", "width", "height", "margin", "padding", "color", "background-color", "background-image", "font-family", "font-size", "font-weight", "line-height", "letter-spacing", "text-align", "border", "border-radius", "box-shadow", "opacity", "gap", "flex-direction", "align-items", "justify-content", "grid-template-columns", "transform", "z-index", "overflow"];
    const DULL = new Set(["none", "normal", "auto", "0px", "static", "visible", "rgba(0, 0, 0, 0)", "1", "start", "row", "0px none rgb(0, 0, 0)"]);
    for (const k of KEYS) { const v = css.getPropertyValue(k); if (v && !DULL.has(v)) plain[k] = v.slice(0, 160) }
    // who has written it
    let source = "", parts = [];
    const fiber = node => node[Object.keys(node).find(k => k.startsWith("__reactFiber$") || k.startsWith("__reactInternalInstance$"))];
    for (let n = el; n && !source; n = n.parentElement) {
        const mark = n.getAttribute("data-astro-source-file") || n.getAttribute("data-inspector-relative-path") || n.getAttribute("data-source") || n.getAttribute("data-source-file");
        if (mark) source = mark + (n.getAttribute("data-astro-source-loc") ? ":" + n.getAttribute("data-astro-source-loc") : "");
        else if (n.__svelte_meta?.loc) source = n.__svelte_meta.loc.file + ":" + (n.__svelte_meta.loc.line + 1);
        else if (n.__vueParentComponent?.type?.__file) source = n.__vueParentComponent.type.__file;
        else break;
    }
    try {
        for (let f = fiber(el); f && parts.length < 5; f = f.return) {
            const name = typeof f.type === "function" ? f.type.displayName || f.type.name : f.type?.render?.name;
            if (name && name.length > 1) parts.push(name);
            if (!source && f._debugSource) source = f._debugSource.fileName + ":" + f._debugSource.lineNumber;
            if (!source && f._debugStack) {
                const line = String(f._debugStack.stack || f._debugStack).split("\n").slice(1).find(l => !/node_modules|react-dom|react_|jsx-|chunk-/.test(l) && /https?:|webpack|file:/.test(l));
                const at = line?.match(/((?:https?|webpack[^:]*|file):[^)\s]+)/)?.[1];
                if (at) source = at.replace(/^https?:\/\/[^/]+\//, "").replace(/\?[^:]*/, "");
            }
        }
        for (let v = el.__vueParentComponent; v && parts.length < 5; v = v.parent) { const n = v.type?.name || v.type?.__name; if (n) parts.push(n) }
    } catch {}
    const html = el.outerHTML, r = el.getBoundingClientRect();
    let left = r.left, top = r.top;
    for (let w = el.ownerDocument.defaultView; w !== window && w.frameElement; w = w.parent) { const b = w.frameElement.getBoundingClientRect(); left += b.left, top += b.top }
    return {
        name: el.localName + (el.id ? "#" + el.id : "") + [...el.classList].slice(0, 2).map(c => "." + c).join(""),
        path: steps.join(" > "), html: html.length > 1800 ? html.slice(0, 1800) + "…" : html,
        text: (el.innerText || "").replace(/\s+/g, " ").trim().slice(0, 200),
        styles: plain, source, parts, area: { x: left, y: top, w: r.width, h: r.height },
    };
})

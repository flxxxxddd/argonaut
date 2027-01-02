// What a page shows, told as lines, with a name for each thing that can be touched. It runs in a world of its own: the
// page does not see it. Nothing here changes the page, but for scrolling something into sight.
(() => {
    if (globalThis.__look) return;
    const refs = new Map(), names = new WeakMap();
    let count = 0;
    const ref = el => {
        let id = names.get(el);
        if (!id) names.set(el, id = "e" + ++count), refs.set(id, new WeakRef(el));
        return id;
    };
    const cut = (text, most = 140) => {
        text = (text || "").replace(/\s+/g, " ").trim();
        return text.length > most ? text.slice(0, most - 1) + "…" : text;
    };
    const style = el => el.ownerDocument.defaultView.getComputedStyle(el);
    // where it stands in the outermost window
    const area = el => {
        let r = el.getBoundingClientRect();
        // a box of its own is missing: then it is where its words are
        if (!r.width && el.firstChild) {
            const range = el.ownerDocument.createRange();
            range.selectNodeContents(el);
            r = range.getBoundingClientRect();
        }
        let x = r.left, y = r.top, w = el.ownerDocument.defaultView;
        while (w && w !== window && w.frameElement) {
            const f = w.frameElement, b = f.getBoundingClientRect();
            x += b.left + f.clientLeft;
            y += b.top + f.clientTop;
            w = f.ownerDocument.defaultView;
        }
        return { x: Math.round(x), y: Math.round(y), w: Math.round(r.width), h: Math.round(r.height) };
    };
    const shown = el => el.checkVisibility
        ? el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true })
        : style(el).display !== "none" && style(el).visibility !== "hidden";
    const inner = el => {
        if (el.localName === "iframe" || el.localName === "frame") {
            try { return el.contentDocument?.body ? [el.contentDocument.body] : null } catch { return null }
        }
        if (el.localName === "slot") {
            const given = el.assignedNodes({ flatten: true });
            if (given.length) return given;
        }
        return el.shadowRoot ? el.shadowRoot.childNodes : el.childNodes;
    };
    const TYPES = { checkbox: "checkbox", radio: "radio", range: "slider", button: "button", submit: "button", reset: "button", image: "button", file: "file", color: "color", number: "spinbutton", search: "searchbox" };
    const TAGS = { button: "button", select: "combobox", textarea: "textbox", summary: "button", option: "option", h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading", img: "image", nav: "navigation", main: "main", header: "header", footer: "footer", aside: "aside", form: "form", dialog: "dialog", table: "table", video: "video", audio: "audio", canvas: "canvas", iframe: "frame", progress: "progress", meter: "meter", label: "label" };
    const ACTS = new Set(["button", "link", "textbox", "searchbox", "combobox", "checkbox", "radio", "slider", "switch", "tab", "menuitem", "menuitemcheckbox", "menuitemradio", "option", "spinbutton", "file", "color", "treeitem", "gridcell", "clickable", "video", "audio", "canvas"]);
    const GROUPS = new Set(["navigation", "main", "header", "footer", "aside", "form", "dialog", "alertdialog", "table", "frame", "menu", "listbox", "tablist", "toolbar", "region", "alert"]);
    const role = el => {
        const own = el.getAttribute("role")?.split(" ")[0];
        if (own && own !== "presentation" && own !== "none" && own !== "generic" && own !== "group") return own;
        if (el.localName === "a") return el.hasAttribute("href") ? "link" : clicks(el) ? "clickable" : "";
        if (el.localName === "input") return el.type === "hidden" ? "" : TYPES[el.type] || "textbox";
        // a drawn box stands for one that is hidden: then the words are what is touched
        if (el.localName === "label") return field(el) && !there(field(el)) ? role(field(el)) : "";
        if (TAGS[el.localName]) return TAGS[el.localName];
        if (el.isContentEditable && !el.parentElement?.isContentEditable) return "textbox";
        return clicks(el) ? "clickable" : "";
    };
    const there = el => shown(el) && el.getBoundingClientRect().width > 1;
    // not every browser knows `control`
    const field = label => label.control ?? (label.htmlFor ? label.getRootNode().getElementById?.(label.htmlFor) : label.querySelector("input,select,textarea"));
    // the words of a label without those of the field inside of it
    const words = node => node.nodeType === 3 ? node.data : node.nodeType !== 1 || /^(select|textarea|button|script|style)$/.test(node.localName) ? "" : [...node.childNodes].map(words).join(" ");
    const clicks = el => {
        if (el.onclick || el.hasAttribute("onclick") || el.hasAttribute("@click")) return true;
        if (el.tabIndex >= 0 && el.hasAttribute("tabindex")) return true;
        if (!(el instanceof el.ownerDocument.defaultView.HTMLElement)) return false;
        const up = el.parentElement;
        return style(el).cursor === "pointer" && !(up && style(up).cursor === "pointer");
    };
    const byIds = (el, ids) => ids.split(/\s+/).map(id => el.getRootNode().getElementById?.(id)?.textContent || "").join(" ");
    const name = (el, kind) => {
        const said = el.getAttribute("aria-label") || (el.getAttribute("aria-labelledby") && byIds(el, el.getAttribute("aria-labelledby")));
        if (said && said.trim()) return cut(said);
        if (el.labels?.length) {
            const text = cut([...el.labels].map(words).join(" "));
            if (text) return text;
        }
        if (el.localName === "img" || el.type === "image") return cut(el.alt || el.title || el.src?.split("/").pop()?.split("?")[0], 60);
        if (el.localName === "input" && /^(button|submit|reset)$/.test(el.type)) return cut(el.value || el.type);
        if (/^(textbox|searchbox|combobox|spinbutton|slider|file|color)$/.test(kind)) return cut(el.placeholder || el.title || el.name || el.id);
        if (GROUPS.has(kind)) return cut(el.title, 60);
        const text = cut(el.innerText ?? el.textContent);
        if (text) return text;
        const sign = el.querySelector?.("img[alt],svg title,[aria-label]");
        return cut(el.title || sign?.getAttribute?.("alt") || sign?.getAttribute?.("aria-label") || sign?.textContent || el.id, 60);
    };
    const states = (el, kind) => {
        if (el.localName === "label" && field(el)) el = field(el);
        const out = [], is = (attr, word) => el.getAttribute(attr) === "true" && out.push(word);
        if (el.disabled || el.getAttribute("aria-disabled") === "true") out.push("disabled");
        if (el.checked || el.getAttribute("aria-checked") === "true") out.push("checked");
        is("aria-selected", "selected"), is("aria-pressed", "pressed");
        if (el.hasAttribute("aria-expanded")) out.push(el.getAttribute("aria-expanded") === "true" ? "open" : "closed");
        else if (el.localName === "summary") out.push(el.parentElement.open ? "open" : "closed");
        if (el.getAttribute("aria-current") && el.getAttribute("aria-current") !== "false") out.push("current");
        if (el.required) out.push("required");
        if (el.validity && !el.validity.valid && el.matches(":user-invalid")) out.push("invalid");
        if (el.getRootNode().activeElement === el) out.push("focused");
        let value = "";
        if (kind === "combobox" && el.selectedOptions) value = [...el.selectedOptions].map(o => o.text).join(", ");
        else if (/^(textbox|searchbox|spinbutton|slider|color|file)$/.test(kind)) value = el.type === "password" ? "•".repeat(Math.min(el.value.length, 12)) : el.value ?? el.innerText;
        if (el.getAttribute("aria-valuenow")) value = el.getAttribute("aria-valuenow");
        if (value) out.unshift("= " + JSON.stringify(cut(String(value), 100)));
        return out.join(", ");
    };
    const look = ({ all = false, from = "" } = {}) => {
        const lines = [], marks = [], high = innerHeight, wide = innerWidth;
        let above = 0, below = 0, aside = 0;
        const sees = a => {
            if (all) return true;
            if (a.y + a.h <= 0) return above++, false;
            if (a.y >= high) return below++, false;
            if (a.x + a.w <= 0 || a.x >= wide) return aside++, false;
            return true;
        };
        const put = (deep, text) => lines.length < 2000 && lines.push("  ".repeat(Math.min(deep, 6)) + text);
        const walk = (node, deep, quiet) => {
            if (node.nodeType === 3) {
                const text = cut(node.data, 400);
                if (!text || quiet) return;
                const range = node.ownerDocument.createRange();
                range.selectNodeContents(node);
                const r = range.getBoundingClientRect();
                if (!r.width || !r.height) return;
                const a = { x: r.left, y: r.top, w: r.width, h: r.height };
                // text inside of a frame is where the frame is
                if (node.ownerDocument !== document || sees(a)) put(deep, JSON.stringify(text));
                return;
            }
            if (node.nodeType !== 1) return;
            const el = node;
            if (/^(script|style|noscript|template|head|meta|link|title)$/.test(el.localName)) return;
            if (el.getAttribute("aria-hidden") === "true" && !el.querySelector("a,button,input")) return;
            const list = el.localName === "slot" || style(el).display === "contents";
            if (!list && !shown(el)) return;
            const kind = role(el);
            if (kind && !list) {
                const a = area(el);
                const acts = ACTS.has(kind);
                if (GROUPS.has(kind)) {
                    const called = name(el, kind), at = lines.length;
                    for (const n of inner(el) || []) walk(n, deep + 1, false);
                    const far = el.localName === "iframe" && !inner(el) ? " (another site, not to be looked into)" : "";
                    if (lines.length > at || far) lines.splice(at, 0, "  ".repeat(Math.min(deep, 6)) + kind + (called ? " " + JSON.stringify(called) : "") + far);
                    return;
                }
                if ((acts || kind === "heading" || kind === "image" || kind === "progress" || kind === "meter") && a.w > 0 && a.h > 0) {
                    if (!sees(a)) return;
                    const called = name(el, kind), state = states(el, kind);
                    const how = kind === "heading" ? "heading " + (el.localName[1] || el.getAttribute("aria-level") || "") : kind;
                    const where = `(${Math.round(a.x + a.w / 2)},${Math.round(a.y + a.h / 2)})`;
                    const id = acts ? ref(el) : "";
                    put(deep, (id ? "@" + id + " " : "") + how.trim() + (called ? " " + JSON.stringify(called) : "") + (state ? ` [${state}]` : "") + (id ? " " + where : ""));
                    if (id) marks.push({ id, role: kind, name: called, area: a });
                    // what can be touched inside of it has a name of its own
                    if (kind === "heading" || kind === "clickable" || kind === "gridcell" || kind === "treeitem")
                        for (const n of el.children) walk(n, deep + 1, true);
                    return;
                }
            }
            // its field is told with these words
            if (el.localName === "label" && field(el)) quiet = true;
            for (const n of inner(el) || []) walk(n, deep, quiet);
        };
        const top = from ? refs.get(from)?.deref() : document.body;
        if (top) walk(top, 0, false);
        const near = [above && `${above} things above`, below && `${below} things below`, aside && `${aside} at the sides`].filter(Boolean);
        return { title: cut(document.title), place: location.href, lines, marks, more: near.length ? near.join(", ") + ": scroll to see them" : "" };
    };
    const deepest = (x, y) => {
        let doc = document, el = doc.elementFromPoint(x, y);
        for (;;) {
            if (!el) return null;
            if (el.shadowRoot) {
                const next = el.shadowRoot.elementFromPoint(x, y);
                if (next && next !== el) { el = next; continue }
            }
            if (el.localName === "iframe") {
                let doc = null;
                try { doc = el.contentDocument } catch {}
                if (doc) {
                    const b = el.getBoundingClientRect();
                    x -= b.left + el.clientLeft, y -= b.top + el.clientTop;
                    const next = doc.elementFromPoint(x, y);
                    if (next) { el = next; continue }
                }
            }
            return el;
        }
    };
    const called = el => el.localName + (el.id ? "#" + el.id : "") + [...el.classList].slice(0, 2).map(c => "." + c).join("");
    const find = id => refs.get(id.replace(/^@/, ""))?.deref();
    // the middle of a thing, brought into sight, and what lies over it
    const spot = id => {
        const el = find(id);
        if (!el || !el.isConnected) return { error: "it is no longer there. Look again" };
        let a = area(el);
        const middle = () => [a.x + a.w / 2, a.y + a.h / 2];
        let [x, y] = middle();
        if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight) {
            el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
            a = area(el), [x, y] = middle();
        }
        if (!a.w || !a.h) return { error: "it has no size now. Look again" };
        const top = deepest(x, y);
        const holds = (a, b) => { for (let n = b; n; n = n.parentNode || n.host || n.defaultView?.frameElement) if (n === a) return true; return false };
        const over = top && !holds(el, top) && !holds(top, el) && ![...(el.labels || [])].some(l => holds(l, top)) ? called(top) : "";
        return { area: a, over, off: el.disabled === true };
    };
    const focus = (id, clear) => {
        const el = id ? find(id) : document.activeElement;
        if (!el) return { error: "it is no longer there. Look again" };
        if (id) el.focus();
        const writes = el.isContentEditable || "value" in el && !/^(button|submit|checkbox|radio|range|color|file)$/.test(el.type);
        if (!writes) return { error: id ? "nothing can be written there" : "no field has the keyboard. Name one with ref" };
        if (clear) {
            if (el.select) el.select();
            else el.ownerDocument.getSelection().selectAllChildren(el);
        }
        return {};
    };
    const choose = (id, text) => {
        const el = find(id);
        if (!el) return { error: "it is no longer there. Look again" };
        if (el.localName !== "select") return { other: true };
        const all = [...el.options], low = text.toLowerCase();
        const one = all.find(o => o.text.trim().toLowerCase() === low) || all.find(o => o.value.toLowerCase() === low) || all.find(o => o.text.toLowerCase().includes(low));
        if (!one) return { error: "there is no such choice. There are: " + cut(all.map(o => o.text.trim()).join(", "), 400) };
        el.value = one.value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return {};
    };
    // nothing has changed for a moment
    const quiet = (ms, most) => new Promise(done => {
        let timer;
        const end = () => { watch.disconnect(); clearTimeout(timer); clearTimeout(last); done(true) };
        const watch = new MutationObserver(() => { clearTimeout(timer); timer = setTimeout(end, ms) });
        watch.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
        timer = setTimeout(end, ms);
        const last = setTimeout(end, most);
    });
    const waits = (text, gone, most) => new Promise(done => {
        const low = text.toLowerCase();
        const here = () => {
            if (/^@?e\d+$/.test(text)) { const el = find(text); return !!el?.isConnected && shown(el) }
            return (document.body?.innerText || "").toLowerCase().includes(low) || document.title.toLowerCase().includes(low);
        };
        const until = Date.now() + most;
        const ask = () => here() !== gone ? done(true) : Date.now() > until ? done(false) : setTimeout(ask, 80);
        ask();
    });
    const under = (x, y) => {
        const el = deepest(x, y);
        return el && { area: area(el), name: called(el) };
    };
    // what is touched at a place, as it is told in a look
    const named = (x, y) => {
        for (let el = deepest(x, y); el; el = el.parentElement || el.getRootNode().host) {
            const kind = role(el), called = ACTS.has(kind) && name(el, kind);
            if (ACTS.has(kind)) return kind + (called ? " " + JSON.stringify(called) : "");
        }
        return "";
    };
    const scroll = (id, dx, dy) => {
        let el = id ? find(id) : null;
        for (; el; el = el.parentElement) {
            const s = style(el);
            if (/auto|scroll/.test(s.overflowY) && el.scrollHeight > el.clientHeight + 1 || /auto|scroll/.test(s.overflowX) && el.scrollWidth > el.clientWidth + 1) break;
        }
        const it = el || document.scrollingElement || document.documentElement;
        it.scrollBy({ left: dx, top: dy, behavior: "instant" });
        return { y: Math.round(it.scrollTop), most: it.scrollHeight - it.clientHeight };
    };
    globalThis.__look = { look, spot, focus, choose, quiet, waits, under, named, scroll, area: id => { const el = find(id); return el && area(el) }, place: () => ({ x: scrollX, y: scrollY, w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight, title: document.title, ready: document.readyState }) };
})()

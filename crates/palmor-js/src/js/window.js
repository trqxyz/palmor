// Document, window, observers and the non-DOM web APIs.

const cookies = new Map();
class Document extends Node {
    get nodeType() { return 9; }
    get nodeName() { return "#document"; }
    get ownerDocument() { return null; }
    get textContent() { return null; }
    set textContent(_) {}
    get documentElement() { return wrap(n.elements(this.$)[0] ?? -1); }
    get head() { return this.querySelector("head"); }
    get body() { return this.querySelector("body"); }
    get title() { return this.querySelector("title")?.textContent.trim() ?? ""; }
    set title(v) { let t = this.querySelector("title"); if (!t) { t = this.createElement("title"); (this.head ?? this.documentElement).appendChild(t); } t.textContent = v; n.setTitle(String(v)); }
    get defaultView() { return g; }
    get readyState() { return n.readyState(); }
    get activeElement() { return wrap(n.active()) ?? this.body; }
    get visibilityState() { return n.visible() ? "visible" : "hidden"; }
    get hidden() { return !n.visible(); }
    get compatMode() { return "CSS1Compat"; }
    get characterSet() { return "UTF-8"; }
    get contentType() { return "text/html"; }
    get URL() { return location.href; }
    get documentURI() { return location.href; }
    get referrer() { return ""; }
    // Kept until the app closes. Nothing is sent to servers.
    get cookie() { const now = Date.now(); for (const [k, c] of cookies) if (c.until <= now) cookies.delete(k); return [...cookies].map(([k, c]) => (k ? `${k}=${c.value}` : c.value)).join("; "); }
    set cookie(text) {
        const [pair, ...rest] = String(text).split(";").map((s) => s.trim()), at = pair.indexOf("="), name = at < 0 ? "" : pair.slice(0, at).trim(); let until = Infinity;
        for (const r of rest) { const [k, v = ""] = r.split("="); if (/^expires$/i.test(k)) { const d = Date.parse(v.replace(/-/g, " ")); if (!Number.isNaN(d) && until === Infinity) until = d; } if (/^max-age$/i.test(k)) until = Number(v) > 0 ? Date.now() + v * 1000 : 0; }
        cookies.set(name, { value: pair.slice(at + 1).trim(), until });
    }
    getAnimations() { return n.web?.animations() ?? []; }
    get location() { return location; }
    get scrollingElement() { return this.documentElement; }
    get styleSheets() { return cssom().styleSheets(); }
    get fonts() { return fonts; }
    get fullscreenElement() { return null; }
    get pointerLockElement() { return null; }
    get forms() { return this.getElementsByTagName("form"); }
    get images() { return this.getElementsByTagName("img"); }
    get links() { return this.querySelectorAll("a[href]"); }
    get scripts() { return this.getElementsByTagName("script"); }
    get currentScript() { return wrap(n.currentScript()); }
    get implementation() { return { hasFeature: () => true, createHTMLDocument: (t = "") => new DOMParser().parseFromString(`<title>${t}</title>`, "text/html") }; }
    hasFocus() { return n.focused(); }
    getElementById(id) { return wrap(n.byId(String(id))); }
    getElementsByTagName(t) { return liveQuery(this, t === "*" ? "*" : CSS.escape(t)); }
    getElementsByClassName(c) { return Element.prototype.getElementsByClassName.call(this, c); }
    getElementsByName(k) { return this.querySelectorAll(`[name="${CSS.escape(k)}"]`); }
    createElement(name) {
        name = String(name).toLowerCase();
        if (!/^[a-z_][^\s/>]*$/i.test(name)) throw new DOMException(`"${name}" is not a valid tag name`, "InvalidCharacterError");
        const el = make(n.createHtml(name), htmlClass(name), false, name, HTML_NS);
        if (name === "script") el.$made = true;
        if (customCount && byName.has(name)) upgrade(el);
        return el;
    }
    createElementNS(ns, name) { return ns === HTML_NS || !ns ? this.createElement(name) : wrap(n.createElement(String(name), String(ns))); }
    createTextNode(s) { return make(n.createText(String(s)), Text, false); }
    createComment(s) { return wrap(n.createComment(String(s))); }
    createDocumentFragment() { return wrap(n.createElement("#document-fragment", HTML_NS)); }
    createAttribute(name) { return { name, value: "" }; }
    createEvent(kind) { const C = g[{ Event: "Event", Events: "Event", HTMLEvents: "Event", MouseEvents: "MouseEvent", UIEvents: "UIEvent" }[kind] ?? kind] ?? Event; return new C(""); }
    createRange() { return new Range(); }
    createTreeWalker(root, what = 0xffffffff, filter = null) { return new TreeWalker(root, what, filter); }
    createNodeIterator(root, what, filter) { const w = new TreeWalker(root, what, filter); let first = true; return { nextNode: () => (first ? ((first = false), w.$accept(root) === 1 ? root : w.nextNode()) : w.nextNode()) }; }
    importNode(node, deep) { return node.cloneNode(deep); }
    adoptNode(node) { node.remove?.(); return node; }
    elementFromPoint(x, y) { return wrap(n.fromPoint(x, y)[0] ?? -1); }
    elementsFromPoint(x, y) { return listOf(Array, n.fromPoint(x, y)); }
    getSelection() { return g.getSelection(); }
    execCommand(c) { if (c === "copy") { const s = String(getSelection()); return s !== "" && n.clipboardWrite(s); } return false; }
    startViewTransition(f) { const done = Promise.resolve().then(() => f?.()); return { ready: done, updateCallbackDone: done, finished: done, skipTransition() {} }; }
}
mixin(Document, ParentNode);
defineHandlers(Document.prototype, [...HANDLERS, "readystatechange", "visibilitychange", "DOMContentLoaded"]);
class HTMLDocument extends Document {}
Object.assign(g, { Document, HTMLDocument });

class NodeFilter {}
Object.assign(NodeFilter, { FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xffffffff, SHOW_ELEMENT: 1, SHOW_TEXT: 4, SHOW_COMMENT: 128 });
g.NodeFilter = NodeFilter;
class TreeWalker {
    constructor(root, what, filter) { this.root = root; this.whatToShow = what >>> 0; this.filter = filter; this.currentNode = root; }
    $accept(node) { if (!((1 << (node.nodeType - 1)) & this.whatToShow)) return 3; const f = this.filter; return f == null ? 1 : typeof f === "function" ? f(node) : f.acceptNode(node); }
    nextNode() {
        let node = this.currentNode, r = 1;
        for (;;) {
            let next = r !== 2 ? node.firstChild : null;
            while (!next) { if (node === this.root) return null; next = node.nextSibling; if (!next) { node = node.parentNode; if (!node || node === this.root) return null; } }
            node = next; r = this.$accept(node);
            if (r === 1) return (this.currentNode = node);
        }
    }
    previousNode() { const all = [], w = new TreeWalker(this.root, this.whatToShow, this.filter); let c; while ((c = w.nextNode()) && c !== this.currentNode) all.push(c); return all.length ? (this.currentNode = all.at(-1)) : null; }
    parentNode() { let p = this.currentNode; while (p !== this.root && (p = p.parentNode)) if (this.$accept(p) === 1) return (this.currentNode = p); return null; }
    firstChild() { for (let c = this.currentNode.firstChild; c; c = c.nextSibling) if (this.$accept(c) === 1) return (this.currentNode = c); return null; }
    nextSibling() { for (let c = this.currentNode.nextSibling; c; c = c.nextSibling) if (this.$accept(c) === 1) return (this.currentNode = c); return null; }
}
g.TreeWalker = TreeWalker;

class Range {
    constructor() { this.startContainer = this.endContainer = document; this.startOffset = this.endOffset = 0; }
    get collapsed() { return this.startContainer === this.endContainer && this.startOffset === this.endOffset; }
    get commonAncestorContainer() { let a = this.startContainer; while (a && !a.contains(this.endContainer)) a = a.parentNode; return a; }
    setStart(c, o) { this.startContainer = c; this.startOffset = o; if (!this.endContainer.isConnected) this.setEnd(c, o); }
    setEnd(c, o) { this.endContainer = c; this.endOffset = o; }
    collapse(start) { if (start) this.setEnd(this.startContainer, this.startOffset); else this.setStart(this.endContainer, this.endOffset); }
    selectNode(c) { const p = c.parentNode, i = p.childNodes.indexOf(c); this.setStart(p, i); this.setEnd(p, i + 1); }
    selectNodeContents(c) { this.setStart(c, 0); this.setEnd(c, c.nodeType === 3 ? c.length : c.childNodes.length); }
    cloneRange() { return Object.assign(new Range(), this); }
    getClientRects() { return n.rangeRects(this.startContainer.$, this.startOffset, this.endContainer.$, this.endOffset).map(rectOf); }
    getBoundingClientRect() { const r = this.getClientRects(); if (!r.length) return rectOf([0, 0, 0, 0]); const l = Math.min(...r.map((x) => x.left)), t = Math.min(...r.map((x) => x.top)); return rectOf([l, t, Math.max(...r.map((x) => x.right)) - l, Math.max(...r.map((x) => x.bottom)) - t]); }
    createContextualFragment(html) { const t = document.createElement("template"); t.innerHTML = html; return t.content; }
    toString() { return this.startContainer === this.endContainer && this.startContainer.nodeType === 3 ? this.startContainer.data.slice(this.startOffset, this.endOffset) : this.startContainer.textContent; }
    detach() {}
}
g.Range = Range;
const theSelection = {
    get isCollapsed() { return n.selectedText() === ""; }, get type() { return this.isCollapsed ? "None" : "Range"; },
    get rangeCount() { return n.docSelection().length ? 1 : 0; },
    get anchorNode() { return wrap(n.docSelection()[0] ?? -1); }, get anchorOffset() { return n.docSelection()[1] ?? 0; },
    get focusNode() { return wrap(n.docSelection()[2] ?? -1); }, get focusOffset() { return n.docSelection()[3] ?? 0; },
    getRangeAt() { const s = n.docSelection(); if (!s.length) throw new DOMException("There is no selection", "IndexSizeError"); const r = new Range(); r.setStart(wrap(s[0]), s[1]); r.setEnd(wrap(s[2]), s[3]); return r; },
    addRange(r) { n.setDocSelection(r.startContainer.$, r.startOffset, r.endContainer.$, r.endOffset); },
    removeAllRanges() { n.setDocSelection(-1, 0, -1, 0); }, empty() { this.removeAllRanges(); },
    selectAllChildren(e) { const r = new Range(); r.selectNodeContents(e); this.addRange(r); },
    collapse() { this.removeAllRanges(); }, toString() { return n.selectedText(); },
};
g.getSelection = () => theSelection;
g.DOMParser = class DOMParser {
    parseFromString(s) {
        // Parsed into a detached tree: a document-like object with head, body and queries
        const root = document.createElement("html");
        const t = document.createElement("template"); t.innerHTML = String(s);
        const head = root.appendChild(document.createElement("head")), body = root.appendChild(document.createElement("body"));
        for (const c of t.content.childNodes) (/^(title|meta|link|style|base)$/.test(c.localName) ? head : body).appendChild(c);
        return { documentElement: root, head, body, title: head.querySelector("title")?.textContent ?? "", querySelector: (q) => root.querySelector(q), querySelectorAll: (q) => root.querySelectorAll(q), getElementById: (i) => root.querySelector("#" + CSS.escape(i)), createElement: (x) => document.createElement(x) };
    }
};
g.XMLSerializer = class XMLSerializer { serializeToString(node) { return node.outerHTML ?? node.data; } };

// ---- CSSOM and geometry, evaluated on first use -----------------------------------------
let cssomApi;
const cssom = () => {
    if (cssomApi) return cssomApi;
    const shim = (k) => (owner, ...a) => n["sheet_" + k](owner.$, ...a);
    for (const k of ["disabled", "set_disabled", "style_css_text", "style_set_css_text", "style_property_names", "style_get", "style_set", "style_remove", "rule_count", "insert_rule", "delete_rule", "set_selector_text", "rule_info"]) g["__blitz_sheet_" + k] = shim(k);
    g.__blitz_wrap_style = (native) => new Proxy(native, {
        get: (t, p) => (p in t ? (typeof t[p] === "function" ? t[p].bind(t) : t[p]) : typeof p === "string" ? t.getPropertyValue(kebab(p)) : undefined),
        set: (t, p, v) => { if (p in t) t[p] = v; else t.setProperty(kebab(p), v == null ? "" : String(v)); return true; },
        has: (t, p) => p in t || p in CSSStyleDeclaration.prototype,
    });
    g.__blitz_stylesheet_generation = () => n.sheet_generation();
    g.__blitz_node_has_stylesheet = (o) => n.sheet_has(o.$);
    g.__blitz_stylesheet_owner_nodes = () => n.sheet_owners().map(wrap);
    n.evalInternal("stylesheets");
    cssomApi = { sheetForNode: g.__blitz_sheet_for_node, styleSheets: g.__blitz_style_sheets };
    return cssomApi;
};
const lazy = (names, load) => {
    for (const k of names) Object.defineProperty(g, k, { configurable: true, enumerable: false,
        get() { for (const x of names) delete g[x]; load(); return g[k]; },
        set(v) { Object.defineProperty(g, k, { value: v, writable: true, configurable: true }); } });
};
lazy(["CSSStyleSheet", "StyleSheet", "StyleSheetList", "CSSRule", "CSSRuleList", "CSSStyleRule", "CSSMediaRule", "CSSKeyframesRule", "CSSKeyframeRule", "CSSSupportsRule", "CSSFontFaceRule", "CSSImportRule", "CSSLayerBlockRule", "CSSContainerRule", "CSSGroupingRule", "CSSPropertyRule", "MediaList"], () => cssom());
lazy(["ReadableStream", "ReadableStreamDefaultReader", "ReadableStreamDefaultController", "WritableStream", "WritableStreamDefaultWriter", "TransformStream", "TextDecoderStream", "TextEncoderStream", "CountQueuingStrategy", "ByteLengthQueuingStrategy", "CloseEvent", "WebSocket", "EventSource"], () => { const before = n.webParts; n.webParts = { EventTarget, Event, MessageEvent, defineHandlers, parts, callId: () => ++callSeq }; g.__blitz_streams = n; n.evalInternal("streams"); delete g.__blitz_streams; n.webParts = before; });
lazy(["DOMPoint", "DOMPointReadOnly", "DOMRect", "DOMRectReadOnly", "DOMRectList", "DOMQuad", "DOMMatrix", "DOMMatrixReadOnly", "WebKitCSSMatrix", "SVGMatrix"], () => { g.__blitz_parse_transform = n.parseTransform; n.evalInternal("geometry"); });
lazy(["CanvasRenderingContext2D", "CanvasGradient", "CanvasPattern", "TextMetrics", "ImageData", "Path2D", "ImageBitmap", "OffscreenCanvas", "createImageBitmap"], () => { g.__blitz_canvas = n; n.evalInternal("canvas"); delete g.__blitz_canvas; });
n.canvasFlush = () => {};
// Languages: the methods of numbers, dates and texts work without `Intl` being loaded before
const intl = () => { if (!intl.shared) { delete g.Intl; g.__blitz_intl = { data: JSON.parse(n.intlData()), language: n.language(), warn: n.warnOnce }; n.evalInternal("intl"); intl.shared = g.__blitz_intl.shared; delete g.__blitz_intl; } return intl.shared; };
lazy(["Intl"], intl);
const method = (C, name, f) => Object.defineProperty(C.prototype, name, { value: { [name](...a) { return f(this, ...a); } }[name], writable: true, configurable: true });
for (const C of [Number, BigInt]) method(C, "toLocaleString", (v, l, o) => intl()("N", l, o).format(v.valueOf()));
for (const [name, ...need] of [["toLocaleString", "any", "both"], ["toLocaleDateString", "date", "date"], ["toLocaleTimeString", "time", "time"]]) method(Date, name, (d, l, o) => (Number.isNaN(+d) ? "Invalid Date" : intl()("D", l, o, ...need).format(d)));
method(String, "localeCompare", (s, other, l, o) => intl()("C", l, o).compare(s, other));
const web = () => { if (!n.web) { n.webParts = { EventTarget, ProgressEvent, Event, defineHandlers }; g.__blitz_web = n; n.evalInternal("web"); delete g.__blitz_web; } return n.web; };
lazy(["Animation", "KeyframeEffect", "XMLHttpRequest"], web);
Object.assign(Element.prototype, { animate(frames, o) { return web().animate(this, frames, o); }, getAnimations(o) { return n.web?.animations(this, o?.subtree) ?? []; } });
if (n.hasWebgl()) lazy(["WebGLRenderingContext", "WebGL2RenderingContext", "WebGLBuffer", "WebGLFramebuffer", "WebGLRenderbuffer", "WebGLTexture", "WebGLVertexArrayObject", "WebGLSampler", "WebGLQuery", "WebGLTransformFeedback", "WebGLProgram", "WebGLShader", "WebGLSync", "WebGLUniformLocation", "WebGLActiveInfo", "WebGLShaderPrecisionFormat"], () => { g.__blitz_webgl = { w: n.webgl(), n, constants: JSON.parse(n.webglConstants()) }; n.evalInternal("webgl"); delete g.__blitz_webgl; });
if (n.hasWasm()) lazy(["WebAssembly"], () => { g.__blitz_wasm = n.wasm(); n.evalInternal("wasm"); delete g.__blitz_wasm; });
g.CSS = {
    supports: (a, b) => n.cssSupports(String(a), b === undefined ? null : String(b)),
    registerProperty(d) { const e = n.registerProperty(String(d.name), d.syntax ?? "*", !!d.inherits, d.initialValue ?? null); if (e) throw new DOMException(e[1], e[0]); },
    px: (v) => v + "px", percent: (v) => v + "%",
};
g.getComputedStyle = (el, pseudo) => new ComputedStyle(idOf(el), /^::?before$/i.test(pseudo) ? 1 : /^::?after$/i.test(pseudo) ? 2 : 0);

// ---- Timers and frames ----------------------------------------------------------------
const timers = new Map();
let timerSeq = 0;
const addTimer = (f, ms, args, repeat) => {
    const id = ++timerSeq;
    ms = Math.max(0, Number(ms) || 0);
    timers.set(id, { f: typeof f === "function" ? f : new Function(String(f)), args, repeat: repeat ? Math.max(ms, 1) : -1 });
    n.setTimer(id, ms);
    return id;
};
g.setTimeout = (f, ms, ...args) => addTimer(f, ms, args, false);
g.setInterval = (f, ms, ...args) => addTimer(f, ms, args, true);
g.clearTimeout = g.clearInterval = (id) => { if (timers.delete(id)) n.clearTimer(id); };
const fireTimer = (id) => {
    const t = timers.get(id);
    if (!t) return;
    if (t.repeat < 0) timers.delete(id); else n.setTimer(id, t.repeat);
    try { t.f(...t.args); } catch (e) { reportError(e); }
};
let frames = new Map(), frameSeq = 0;
g.requestAnimationFrame = (f) => { frames.set(++frameSeq, f); n.requestFrame(); return frameSeq; };
g.cancelAnimationFrame = (id) => { frames.delete(id); };
const runFrame = (t) => {
    const due = frames; frames = new Map();
    for (const f of due.values()) try { f(t); } catch (e) { reportError(e); }
    if (mediaLists.size) checkMedia();
    return due.size > 0;
};
g.requestIdleCallback = (f, o) => setTimeout(() => f({ didTimeout: false, timeRemaining: () => 8 }), Math.min(o?.timeout ?? 1, 1));
g.cancelIdleCallback = g.clearTimeout;
g.queueMicrotask ??= (f) => { Promise.resolve().then(() => { try { f(); } catch (e) { reportError(e); } }); };
const performance = (g.performance = Object.assign(new EventTarget(), {
    now: n.now, timeOrigin: Date.now() - n.now(), mark: (name) => ({ name, startTime: n.now(), duration: 0 }), measure: (name) => ({ name, startTime: 0, duration: 0 }),
    getEntries: () => [], getEntriesByType: () => [], getEntriesByName: () => [], clearMarks() {}, clearMeasures() {},
}));

// ---- Observers ------------------------------------------------------------------------
const resizeTargets = new Map(); // element -> Set<ResizeObserver>
let resizeQueue = new Map();
class ResizeObserver {
    constructor(cb) { this.cb = cb; this.targets = new Map(); }
    observe(el, o) { if (this.targets.has(el)) this.unobserve(el); this.targets.set(el, o?.box ?? "content-box"); let s = resizeTargets.get(el); if (!s) resizeTargets.set(el, (s = new Set())); s.add(this); n.observeResize(el.$); listen("resize"); }
    unobserve(el) { if (!this.targets.delete(el)) return; const s = resizeTargets.get(el); s.delete(this); if (!s.size) resizeTargets.delete(el); n.unobserveResize(el.$); }
    disconnect() { for (const el of [...this.targets.keys()]) this.unobserve(el); }
}
const resized = (id, [bw, bh, cw, ch]) => {
    const el = wrap(id), cs = getComputedStyle(el);
    const entry = { target: el, contentRect: rectOf([parseFloat(cs.paddingLeft) || 0, parseFloat(cs.paddingTop) || 0, cw, ch]), borderBoxSize: [{ inlineSize: bw, blockSize: bh }], contentBoxSize: [{ inlineSize: cw, blockSize: ch }], devicePixelContentBoxSize: [{ inlineSize: cw * devicePixelRatio, blockSize: ch * devicePixelRatio }] };
    for (const ob of resizeTargets.get(el) ?? []) { if (!resizeQueue.has(ob)) resizeQueue.set(ob, []); resizeQueue.get(ob).push(entry); }
};
const deliverResizes = () => {
    if (!resizeQueue.size) return;
    const q = resizeQueue; resizeQueue = new Map();
    for (const [ob, entries] of q) try { ob.cb.call(ob, entries, ob); } catch (e) { reportError(e); }
};
const intersecting = new Set();
class IntersectionObserver {
    constructor(cb, o = {}) {
        this.cb = cb; this.root = o.root ?? null; this.rootMargin = o.rootMargin ?? "0px";
        this.thresholds = [o.threshold ?? 0].flat().sort((a, b) => a - b); this.targets = new Map(); this.records = [];
        const m = this.rootMargin.trim().split(/\s+/); this.$m = [m[0], m[1] ?? m[0], m[2] ?? m[0], m[3] ?? m[1] ?? m[0]];
    }
    observe(el) { this.targets.set(el, -1); intersecting.add(this); n.watchLayout(true); n.requestFrame(); }
    unobserve(el) { this.targets.delete(el); if (!this.targets.size) this.disconnect(); }
    disconnect() { this.targets.clear(); intersecting.delete(this); n.watchLayout(intersecting.size > 0); }
    takeRecords() { const r = this.records; this.records = []; return r; }
    $check(time) {
        const base = this.root && this.root !== document ? n.rect(this.root.$) : [0, 0, innerWidth, innerHeight];
        const px = (m, size) => (m.endsWith("%") ? (parseFloat(m) / 100) * size : parseFloat(m) || 0);
        const [mt, mr, mb, ml] = this.$m.map((m, i) => px(m, base[i % 2 ? 2 : 3]));
        const R = [base[0] - ml, base[1] - mt, base[0] + base[2] + mr, base[1] + base[3] + mb];
        for (const [el, prev] of this.targets) {
            const r = n.rect(el.$), clip = n.clipRect(el.$, this.root && this.root !== document ? this.root.$ : -1);
            const l = Math.max(R[0], clip[0], r[0]), t = Math.max(R[1], clip[1], r[1]);
            const w = Math.min(R[2], clip[2], r[0] + r[2]) - l, h = Math.min(R[3], clip[3], r[1] + r[3]) - t;
            const hit = el.isConnected && w >= 0 && h >= 0 && n.rects(el.$).length > 0;
            const area = r[2] * r[3], ratio = !hit ? 0 : area > 0 ? Math.min(1, (w * h) / area) : 1;
            // Index of the first threshold above the ratio; 0 means "not intersecting"
            let step = 0; if (hit) { step = this.thresholds.findIndex((x) => x > ratio); step = step < 0 ? this.thresholds.length + 1 : Math.max(1, step + 1); }
            if (step === prev) continue;
            this.targets.set(el, step);
            this.records.push({ target: el, time, isIntersecting: hit, intersectionRatio: ratio, boundingClientRect: rectOf(r), intersectionRect: rectOf(hit ? [l, t, w, h] : [0, 0, 0, 0]), rootBounds: rectOf([R[0], R[1], R[2] - R[0], R[3] - R[1]]) });
        }
        const recs = this.takeRecords();
        if (recs.length) try { this.cb.call(this, recs, this); } catch (e) { reportError(e); }
    }
}
const afterLayout = (t) => { deliverResizes(); for (const ob of [...intersecting]) ob.$check(t); };
Object.assign(g, { ResizeObserver, IntersectionObserver });

const mediaLists = new Set();
class MediaQueryList extends EventTarget {
    constructor(q) { super(); this.media = n.mediaText(q); this.$q = q; this.$last = n.mediaMatches(q); }
    get matches() { return n.mediaMatches(this.$q); }
    addListener(f) { this.addEventListener("change", f); }
    removeListener(f) { this.removeEventListener("change", f); }
    addEventListener(...a) { super.addEventListener(...a); mediaLists.add(this); }
}
defineHandlers(MediaQueryList.prototype, ["change"]);
const setChange = Object.getOwnPropertyDescriptor(MediaQueryList.prototype, "onchange");
Object.defineProperty(MediaQueryList.prototype, "onchange", { ...setChange, set(v) { mediaLists.add(this); setChange.set.call(this, v); } });
const checkMedia = () => { for (const m of mediaLists) { const now = m.matches; if (now !== m.$last) { m.$last = now; m.dispatchEvent(new MediaQueryListEvent("change", { media: m.media, matches: now })); } } };
g.MediaQueryList = MediaQueryList;
g.matchMedia = (q) => new MediaQueryList(String(q));

// ---- Storage, URL, encoding ---------------------------------------------------------------
const makeStorage = (persistent) => {
    const map = new Map(persistent ? n.storageLoad() : []);
    const save = () => { if (persistent) n.storageSave([...map].flat()); };
    const api = {
        getItem: (k) => map.get(String(k)) ?? null, setItem(k, v) { map.set(String(k), String(v)); save(); },
        removeItem(k) { if (map.delete(String(k))) save(); }, clear() { map.clear(); save(); }, key: (i) => [...map.keys()][i] ?? null,
    };
    return new Proxy(api, {
        get: (t, p) => (p === "length" ? map.size : p in t ? t[p] : typeof p === "string" ? map.get(p) : undefined),
        set: (t, p, v) => (t.setItem(p, v), true), has: (t, p) => p in t || map.has(p), deleteProperty: (t, p) => (t.removeItem(p), true),
        ownKeys: () => [...map.keys()], getOwnPropertyDescriptor: (_, p) => (map.has(p) ? { value: map.get(p), enumerable: true, configurable: true, writable: true } : undefined),
    });
};
for (const [k, persistent] of [["localStorage", true], ["sessionStorage", false]]) {
    let s; Object.defineProperty(g, k, { get: () => (s ??= makeStorage(persistent)), configurable: true, enumerable: true });
}
class URL {
    #p;
    constructor(url, base) { const p = n.urlParse(String(url), base === undefined ? null : String(base)); if (!p) throw new TypeError(`Invalid URL: ${url}`); this.#p = p; }
    static canParse(u, b) { return n.urlParse(String(u), b === undefined ? null : String(b)) !== null; }
    static parse(u, b) { try { return new URL(u, b); } catch { return null; } }
    static createObjectURL(blob) { return n.blobUrl(blob.type, blob.$b.buffer.slice(blob.$b.byteOffset, blob.$b.byteOffset + blob.$b.byteLength)); }
    static revokeObjectURL() {}
    #set(k, v) { const p = n.urlSet(this.#p[0], k, String(v)); if (p) this.#p = p; }
    get href() { return this.#p[0]; } set href(v) { const p = n.urlParse(String(v), null); if (!p) throw new TypeError("Invalid URL"); this.#p = p; }
    get origin() { return this.#p[1]; }
    toString() { return this.href; } toJSON() { return this.href; }
    static { ["protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash"].forEach((k, i) => Object.defineProperty(URL.prototype, k, { get() { return this.#p[i + 2]; }, set(v) { this.#set(k, v); }, enumerable: true, configurable: true })); }
}
g.URL = URL;
g.TextEncoder = class TextEncoder { get encoding() { return "utf-8"; } encode(s = "") { return new Uint8Array(n.utf8Encode(String(s))); } encodeInto(s, u8) { const b = this.encode(s); u8.set(b.subarray(0, u8.length)); return { read: s.length, written: Math.min(b.length, u8.length) }; } };
const bytesOf = (v) => (v instanceof ArrayBuffer ? new Uint8Array(v) : new Uint8Array(v.buffer, v.byteOffset, v.byteLength));
const bufferOf = (v) => { const b = bytesOf(v); return b.byteLength === b.buffer.byteLength ? b.buffer : b.slice().buffer; };
// How many bytes at the end begin a character that is not complete
const unfinished = (b) => { for (let i = 1; i <= Math.min(3, b.length); i++) { const c = b[b.length - i]; if ((c & 0xC0) !== 0x80) return c >= 0xF0 && i < 4 || c >= 0xE0 && i < 3 || c >= 0xC0 && i < 2 ? i : 0; } return 0; };
g.TextDecoder = class TextDecoder {
    #rest = null; #begun = false;
    constructor(label = "utf-8", o = {}) { if (!/^utf-?8$/i.test(label)) throw new RangeError(`Unsupported encoding: ${label}`); this.fatal = !!o?.fatal; this.ignoreBOM = !!o?.ignoreBOM; }
    get encoding() { return "utf-8"; }
    decode(v, { stream = false } = {}) {
        let b = v === undefined ? new Uint8Array() : bytesOf(v);
        if (this.#rest) { const all = new Uint8Array(this.#rest.length + b.length); all.set(this.#rest); all.set(b, this.#rest.length); b = all; this.#rest = null; }
        if (stream) { const cut = unfinished(b); if (cut) { this.#rest = b.slice(b.length - cut); b = b.subarray(0, b.length - cut); } }
        const first = !this.#begun; this.#begun = stream && (this.#begun || b.length > 0);
        if (!b.length) return "";
        const s = n.utf8Decode(bufferOf(b)); if (this.fatal && s.includes("\ufffd") && n.utf8Encode(s).byteLength !== b.length) throw new TypeError("The encoded data was not valid."); return first && !this.ignoreBOM && s.charCodeAt(0) === 0xFEFF ? s.slice(1) : s;
    }
};
g.btoa = (s) => { const r = n.btoa(String(s)); if (r === null) throw new DOMException("The string contains characters outside Latin1", "InvalidCharacterError"); return r; };
g.atob = (s) => { const r = n.atob(String(s)); if (r === null) throw new DOMException("The string is not correctly encoded", "InvalidCharacterError"); return r; };
g.crypto = { getRandomValues(a) { bytesOf(a).set(new Uint8Array(n.random(a.byteLength))); return a; }, randomUUID() { const b = new Uint8Array(n.random(16)); b[6] = (b[6] & 15) | 64; b[8] = (b[8] & 63) | 128; const h = [...b].map((x) => x.toString(16).padStart(2, "0")).join(""); return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`; } };
g.structuredClone = (value) => {
    const seen = new Map();
    const copy = (v) => {
        if (typeof v === "function" || typeof v === "symbol" || v instanceof Node) throw new DOMException("The object could not be cloned", "DataCloneError");
        if (typeof v !== "object" || v === null) return v;
        if (seen.has(v)) return seen.get(v);
        let r;
        if (v instanceof Date) return new Date(v); if (v instanceof RegExp) return new RegExp(v.source, v.flags);
        if (v instanceof ArrayBuffer) return v.slice(0); if (ArrayBuffer.isView(v)) return new v.constructor(bufferOf(v).slice(0));
        if (v instanceof Map) { seen.set(v, (r = new Map())); v.forEach((x, k) => r.set(copy(k), copy(x))); return r; }
        if (v instanceof Set) { seen.set(v, (r = new Set())); v.forEach((x) => r.add(copy(x))); return r; }
        if (v instanceof Error) { r = Object.create(Object.getPrototypeOf(v)); r.message = v.message; r.stack = v.stack; return r; }
        r = Array.isArray(v) ? [] : {}; seen.set(v, r); for (const k of Object.keys(v)) r[k] = copy(v[k]); return r;
    };
    return copy(value);
};
class Blob {
    constructor(parts = [], o = {}) { const bs = parts.map((p) => (p instanceof Blob ? p.$b : typeof p === "object" ? bytesOf(p) : new TextEncoder().encode(p))); this.$b = new Uint8Array(bs.reduce((a, b) => a + b.length, 0)); let at = 0; for (const b of bs) { this.$b.set(b, at); at += b.length; } this.type = o.type ?? ""; }
    get size() { return this.$b.length; }
    async text() { return new TextDecoder().decode(this.$b); } async arrayBuffer() { return this.$b.slice().buffer; } async bytes() { return this.$b.slice(); }
    slice(a, b, type) { return new Blob([this.$b.slice(a, b)], { type }); }
}
class File extends Blob {
    constructor(parts, name, o = {}) { super(parts, o); this.name = String(name); this.lastModified = o.lastModified ?? Date.now(); this.webkitRelativePath = ""; }
    // A file on disk, read when it is needed. `path` is an addition of palmor.
    static $chosen(path, size, lastModified) {
        const name = path.slice(path.lastIndexOf("/") + 1), f = new File([], name, { lastModified, type: MIME[name.slice(name.lastIndexOf(".") + 1).toLowerCase()] ?? "" });
        let data; const load = async () => (data ??= new Uint8Array(await g.__palmor.fs.readBytes(path)));
        Object.defineProperties(f, {
            path: { value: path, enumerable: true }, size: { get: () => data?.length ?? size },
            $b: { get: () => (data ??= new Uint8Array(n.readFile(path))) },
            text: { value: async () => new TextDecoder().decode(await load()) }, bytes: { value: async () => (await load()).slice() }, arrayBuffer: { value: async () => (await load()).slice().buffer },
        });
        return f;
    }
}
const MIME = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", svg: "image/svg+xml", bmp: "image/bmp", avif: "image/avif", ico: "image/x-icon", txt: "text/plain", csv: "text/csv", html: "text/html", htm: "text/html", css: "text/css", js: "text/javascript", mjs: "text/javascript", md: "text/markdown", xml: "text/xml", json: "application/json", pdf: "application/pdf", zip: "application/zip", mp3: "audio/mpeg", ogg: "audio/ogg", opus: "audio/ogg", flac: "audio/flac", wav: "audio/wav", m4a: "audio/mp4", mp4: "video/mp4", webm: "video/webm", mov: "video/quicktime" };
class FileList extends Array { static get [Symbol.species]() { return Array; } constructor(files = []) { super(); files.forEach((f, i) => (this[i] = f)); } item(i) { return this[i] ?? null; } }
class FileReader extends EventTarget {
    readyState = 0; result = null; error = null; #run = 0;
    #read(blob, convert) {
        if (this.readyState === 1) throw new DOMException("The object is already busy reading Blobs.", "InvalidStateError");
        this.readyState = 1; this.result = null; this.error = null; const run = ++this.#run;
        const send = (type) => this.dispatchEvent(new ProgressEvent(type, { lengthComputable: true, loaded: this.result === null ? 0 : blob.size, total: blob.size }));
        queueMicrotask(() => run === this.#run && send("loadstart"));
        blob.bytes().then((b) => { this.result = convert(b); }, (e) => { this.error = e; }).then(() => { if (run !== this.#run) return; this.readyState = 2; if (!this.error) send("progress"); send(this.error ? "error" : "load"); send("loadend"); });
    }
    readAsText(b, label) { this.#read(b, (x) => new TextDecoder(label).decode(x)); } readAsArrayBuffer(b) { this.#read(b, (x) => x.buffer); }
    readAsDataURL(b) { this.#read(b, (x) => n.blobUrl(b.type || "application/octet-stream", x.buffer)); } readAsBinaryString(b) { this.#read(b, (x) => { let s = ""; for (const c of x) s += String.fromCharCode(c); return s; }); }
    abort() { if (this.readyState !== 1) return; this.#run++; this.readyState = 2; this.result = null; this.dispatchEvent(new ProgressEvent("abort")); this.dispatchEvent(new ProgressEvent("loadend")); }
}
for (const [i, k] of ["EMPTY", "LOADING", "DONE"].entries()) FileReader[k] = FileReader.prototype[k] = i;
defineHandlers(FileReader.prototype, ["loadstart", "progress", "load", "abort", "error", "loadend"]);
class FormData {
    #e = [];
    constructor(form) { if (form) for (const e of form.elements) if (e.name && !e.disabled && !(/^(checkbox|radio)$/.test(e.type) && !e.checked) && !/^(submit|button|reset)$/.test(e.type)) { if (e.type === "file") for (const f of e.files.length ? e.files : [new File([], "", { type: "application/octet-stream" })]) this.append(e.name, f); else this.append(e.name, e.value); } }
    append(k, v) { this.#e.push([String(k), v instanceof Blob ? v : String(v)]); } set(k, v) { this.delete(k); this.append(k, v); } delete(k) { this.#e = this.#e.filter((e) => e[0] !== k); }
    get(k) { return this.#e.find((e) => e[0] === k)?.[1] ?? null; } getAll(k) { return this.#e.filter((e) => e[0] === k).map((e) => e[1]); } has(k) { return this.#e.some((e) => e[0] === k); }
    forEach(f) { this.#e.forEach(([k, v]) => f(v, k, this)); } entries() { return this.#e.values(); } keys() { return this.#e.map((e) => e[0]).values(); } values() { return this.#e.map((e) => e[1]).values(); } [Symbol.iterator]() { return this.entries(); }
}
class Headers {
    #m = new Map();
    constructor(init) { if (init) for (const [k, v] of init instanceof Headers || Array.isArray(init) ? init : Object.entries(init)) this.append(k, v); }
    append(k, v) { k = String(k).toLowerCase(); this.#m.set(k, this.#m.has(k) ? this.#m.get(k) + ", " + v : String(v)); } set(k, v) { this.#m.set(String(k).toLowerCase(), String(v)); }
    get(k) { return this.#m.get(String(k).toLowerCase()) ?? null; } has(k) { return this.#m.has(String(k).toLowerCase()); } delete(k) { this.#m.delete(String(k).toLowerCase()); }
    forEach(f) { this.#m.forEach((v, k) => f(v, k, this)); } entries() { return this.#m.entries(); } keys() { return this.#m.keys(); } values() { return this.#m.values(); } [Symbol.iterator]() { return this.entries(); }
}
// What arrives for a fetch or a socket, by the number of the call: (kind, value, more) => …
const parts = new Map();
const part = ([id, kind, a, b]) => { parts.get(id)?.(kind, a, b); };
// A body that comes piece by piece
class Body {
    constructor(stop) { this.queue = []; this.ended = false; this.error = null; this.wake = null; this.copies = null; this.stop = stop; }
    push(piece) { if (this.copies) for (const c of this.copies) c.push(piece); else { this.queue.push(piece); this.wake?.(); } }
    end(error = null) { if (this.ended) return; this.ended = true; this.error = error; this.copies?.forEach((c) => c.end(error)); this.wake?.(); }
    async next() { while (!this.queue.length && !this.ended) await new Promise((ok) => (this.wake = ok)); if (this.queue.length) return this.queue.shift(); if (this.error) throw this.error; return null; }
    async all() { const list = []; for (let p; (p = await this.next()) !== null;) list.push(p); return list.length === 1 ? list[0] : new Blob(list).$b; }
    split() { let left = 2; const stop = () => { if (!--left) this.stop?.(); }; const copies = [new Body(stop), new Body(stop)]; for (const c of copies) { c.queue = [...this.queue]; if (this.ended) c.end(this.error); } this.copies = copies; return copies; }
}
class Response {
    #used = false; #stream = null;
    constructor(body = null, o = {}) {
        this.$body = body === null ? null : new Body(); const b = this.$body;
        if (body instanceof Body) this.$body = body;
        else if (b && body instanceof Object && typeof body.getReader === "function") { const r = body.getReader(); b.stop = () => r.cancel(); (async () => { for (let x; !(x = await r.read()).done;) b.push(bytesOf(x.value)); b.end(); })().catch((e) => b.end(e)); }
        else if (b) { const bytes = body instanceof Blob ? body.$b : typeof body === "object" && !(body instanceof URLSearchParams) ? bytesOf(body) : new TextEncoder().encode(body); if (bytes.length) b.push(bytes); b.end(); }
        this.status = o.status ?? 200; this.statusText = o.statusText ?? ""; this.headers = new Headers(o.headers); this.url = o.url ?? ""; this.redirected = false; this.type = "basic";
    }
    get ok() { return this.status >= 200 && this.status < 300; }
    get bodyUsed() { return this.#used || !!this.#stream?.$used; }
    get body() {
        const b = this.$body; if (!b) return null;
        return (this.#stream ??= new g.ReadableStream({ type: "bytes", async pull(c) { const p = await b.next(); p === null ? c.close() : c.enqueue(p); }, cancel() { b.end(); b.stop?.(); } }));
    }
    async #take() { if (this.bodyUsed || this.#stream?.locked) throw new TypeError("Body has already been consumed"); this.#used = !!this.$body; return this.$body ? this.$body.all() : new Uint8Array(); }
    async text() { return new TextDecoder().decode(await this.#take()); } async json() { return JSON.parse(await this.text()); } async bytes() { return this.#take(); }
    async arrayBuffer() { return bufferOf(await this.#take()); } async blob() { return new Blob([await this.#take()], { type: this.headers.get("content-type") ?? "" }); }
    clone() { if (this.bodyUsed || this.#stream?.locked) throw new TypeError("Body has already been consumed"); let copy = null; if (this.$body) { [this.$body, copy] = this.$body.split(); this.#stream = null; } return new Response(copy, this); }
    static json(v, o) { return new Response(JSON.stringify(v), { ...o, headers: { "content-type": "application/json", ...o?.headers } }); } static error() { return new Response(null, { status: 0 }); }
}
class Request { constructor(url, o = {}) { const r = url instanceof Request ? url : null; this.url = r ? r.url : new URL(url, location.href).href; this.method = (o.method ?? r?.method ?? "GET").toUpperCase(); this.headers = new Headers(o.headers ?? r?.headers); this.body = o.body ?? r?.body ?? null; this.signal = o.signal ?? r?.signal ?? null; } }
Object.assign(g, { Blob, File, FileList, FileReader, FormData, Headers, Response, Request });

// ---- Calls into Rust: every pending call is a promise keyed by a number ------------------------
const calls = new Map();
let callSeq = 0;
const pending = (start) => new Promise((ok, no) => { const id = ++callSeq; calls.set(id, [ok, no]); try { start(id); } catch (e) { calls.delete(id); no(e); } });
const settle = (id, ok, value) => { const c = calls.get(id); if (c) { calls.delete(id); c[ok ? 0 : 1](ok ? value : value instanceof Error ? value : new Error(value)); } };
g.fetch = async (input, init) => {
    const r = new Request(input, init);
    r.signal?.throwIfAborted();
    let body = r.body;
    if (body instanceof URLSearchParams) { body = body.toString(); if (!r.headers.has("content-type")) r.headers.set("content-type", "application/x-www-form-urlencoded;charset=UTF-8"); }
    if (body instanceof FormData) {
        const mark = `----palmor${Math.random().toString(36).slice(2)}${Math.random().toString(36).slice(2)}`, quote = (s) => s.replace(/\r?\n|\r/g, "%0D%0A").replace(/"/g, "%22"), parts = [];
        for (const [k, v] of body) { const file = v instanceof Blob; parts.push(`--${mark}\r\nContent-Disposition: form-data; name="${quote(k)}"${file ? `; filename="${quote(v.name ?? "blob")}"\r\nContent-Type: ${v.type || "application/octet-stream"}` : ""}\r\n\r\n`, file ? v : v.replace(/\r?\n|\r/g, "\r\n"), "\r\n"); }
        body = new Blob([...parts, `--${mark}--\r\n`]); r.headers.set("content-type", `multipart/form-data; boundary=${mark}`);
    }
    if (body instanceof Blob && body.type && !r.headers.has("content-type")) r.headers.set("content-type", body.type);
    const buf = body === null ? null : bufferOf(typeof body === "string" ? new TextEncoder().encode(body) : body instanceof Blob ? body.$b : body);
    let id; const source = new Body(() => { parts.delete(id); n.fetchStop(id); });
    const arrived = (kind, a) => { if (kind === "data") source.push(new Uint8Array(a)); else { source.end(kind === "error" ? new TypeError("network error: " + a) : null); source.stop(); } };
    const call = pending((key) => (id = key, parts.set(id, arrived), n.fetch(id, r.url, r.method, [...r.headers].flat(), buf)));
    call.catch(() => source.stop()); r.signal?.addEventListener("abort", () => { source.end(r.signal.reason); source.stop(); }, { once: true });
    const res = await (r.signal ? Promise.race([call, new Promise((_, no) => r.signal.addEventListener("abort", () => no(r.signal.reason), { once: true }))]) : call).catch((e) => { throw r.signal?.aborted ? r.signal.reason : new TypeError("Failed to fetch: " + e.message); });
    const headers = []; for (let i = 0; i < res[2].length; i += 2) headers.push([res[2][i], res[2][i + 1]]);
    if (res[3].byteLength) source.push(new Uint8Array(res[3])); if (!res[4]) { source.end(); source.stop(); }
    return new Response(source, { status: res[0], url: res[1], headers });
};
const listeners = new Map();
g.__palmor = {
    invoke: (command, args = {}) => pending((id) => { const r = n.invoke(id, String(command), args); if (r !== undefined) settle(id, r[0], r[1]); }).catch((e) => { e.name = "CommandError"; e.command = command; throw e; }),
    listen(name, f) { let s = listeners.get(name); if (!s) listeners.set(name, (s = new Set())); s.add(f); return () => s.delete(f); },
    once(name, f) { const off = g.__palmor.listen(name, (p) => { off(); f(p); }); return off; },
    fs: {
        readBytes: (path) => g.__palmor.invoke("palmor:read", { path }),
        readText: async (path) => new TextDecoder().decode(await g.__palmor.invoke("palmor:read", { path })),
        write: (path, data) => g.__palmor.invoke("palmor:write", { path, data: typeof data === "string" ? new TextEncoder().encode(data) : data }),
    },
    dialog: {
        open: (options = {}) => g.__palmor.invoke("palmor:open", options),
        save: async (options = {}) => (await g.__palmor.invoke("palmor:save", options))[0] ?? null,
    },
    notify: (title, body = "") => g.__palmor.invoke("palmor:notify", { title: String(title), body: String(body) }),
    run: (program, args = []) => g.__palmor.invoke("palmor:run", { program, args }),
    emit: (name, payload = null) => n.emit(String(name), payload),
    appWindow: { setTitle: (t) => n.setTitle(String(t)), minimize: () => n.window("minimize"), toggleMaximize: () => n.window("maximize"), close: () => n.window("close"), startDragging: () => n.window("drag"), setDecorations: (v) => n.window(v ? "decorate" : "undecorate") },
};
const receive = (name, payload) => { for (const f of [...(listeners.get(name) ?? [])]) try { f(payload); } catch (e) { reportError(e); } };

// ---- window ---------------------------------------------------------------------------------
Object.setPrototypeOf(g, Object.create(EventTarget.prototype, { constructor: { value: function Window() {}, configurable: true } }));
g.Window = Object.getPrototypeOf(g).constructor; g.Window.prototype = Object.getPrototypeOf(g);
defineHandlers(g, [...HANDLERS, "load", "unload", "beforeunload", "hashchange", "popstate", "message", "online", "offline", "storage", "unhandledrejection", "pagehide", "pageshow"]);
g.window = g.self = g.parent = g.top = g.frames = g;
g.opener = null; g.frameElement = null; g.closed = false; g.name = ""; g.length = 0; g.origin = "null"; g.isSecureContext = true;
const live = (k, get) => Object.defineProperty(g, k, { get, configurable: true, enumerable: true });
live("innerWidth", () => n.viewport()[0]); live("innerHeight", () => n.viewport()[1]); live("outerWidth", () => n.viewport()[0]); live("outerHeight", () => n.viewport()[1]);
live("devicePixelRatio", () => n.viewport()[2]); live("scrollX", () => n.viewport()[3]); live("scrollY", () => n.viewport()[4]); live("pageXOffset", () => n.viewport()[3]); live("pageYOffset", () => n.viewport()[4]);
live("screen", () => { const v = n.viewport(); return { width: v[0], height: v[1], availWidth: v[0], availHeight: v[1], colorDepth: 24, pixelDepth: 24, orientation: { type: "landscape-primary", angle: 0, addEventListener() {}, removeEventListener() {} } }; });
live("visualViewport", () => (visual ??= Object.assign(new EventTarget(), { scale: 1, offsetLeft: 0, offsetTop: 0, get width() { return g.innerWidth; }, get height() { return g.innerHeight; }, get pageLeft() { return g.scrollX; }, get pageTop() { return g.scrollY; } })));
let visual;
g.scrollTo = g.scroll = (a, b) => { const [x, y, m] = scrollArgs(a, b); n.scrollTo(-1, x, y, m); };
g.scrollBy = (a, b) => { const [x, y, m] = scrollArgs(a, b); n.scrollTo(-1, g.scrollX + (x || 0), g.scrollY + (y || 0), m); };
g.close = () => n.window("close"); g.focus = () => {}; g.blur = () => {}; g.stop = () => {}; g.print = () => {};
g.open = (u) => { n.openExternal(new URL(u, location.href).href); return null; };
for (const k of ["alert", "confirm", "prompt"]) g[k] = (m) => { n.warnOnce(`window.${k} is not supported`); n.log(1, `${k}: ${m}`); return k === "confirm" ? false : k === "prompt" ? null : undefined; };
g.postMessage = (data) => { setTimeout(() => g.dispatchEvent(new MessageEvent("message", { data, source: g })), 0); };
class MessagePort extends EventTarget { postMessage(data) { const o = this.$other; setTimeout(() => o.dispatchEvent(new MessageEvent("message", { data })), 0); } start() {} close() {} }
defineHandlers(MessagePort.prototype, ["message"]);
g.MessagePort = MessagePort;
g.MessageChannel = class MessageChannel { constructor() { this.port1 = new MessagePort(); this.port2 = new MessagePort(); this.port1.$other = this.port2; this.port2.$other = this.port1; } };
let here = new URL(n.baseUrl());
const entries = [[null, here.href]]; let entry = 0;
const navigate = (u) => {
    const to = new URL(u, here.href);
    if (to.href.split("#")[0] !== here.href.split("#")[0]) { if (/^https?:|^mailto:/.test(to.protocol)) return n.openExternal(to.href); n.warnOnce("Navigating to another document is not supported: " + to.href); return; }
    const oldURL = here.href; if (to.href === oldURL) return;
    here = to; entries.length = entry + 1; entries.push([null, to.href]); entry++;
    n.scrollToFragment(to.hash.slice(1));
    g.dispatchEvent(new g.HashChangeEvent("hashchange", { oldURL, newURL: to.href }));
};
const location = { assign: navigate, replace: navigate, reload() { n.window("reload"); }, toString: () => here.href };
for (const k of ["href", "origin", "protocol", "host", "hostname", "port", "pathname", "search", "hash"]) Object.defineProperty(location, k, { get: () => here[k], set(v) { if (k === "href") navigate(v); else { const u = new URL(here.href); u[k] = v; navigate(u.href); } }, enumerable: true });
Object.defineProperty(g, "location", { get: () => location, set: navigate, configurable: true, enumerable: true });
const go = (d) => setTimeout(() => { if (!entries[entry + d] || !d) return; entry += d; here = new URL(entries[entry][1]); g.dispatchEvent(new g.PopStateEvent("popstate", { state: entries[entry][0] })); }, 0);
g.history = { get length() { return entries.length; }, get state() { return entries[entry][0]; }, scrollRestoration: "auto", back: () => go(-1), forward: () => go(1), go,
    pushState(s, _, u) { if (u != null) here = new URL(u, here.href); entries.length = entry + 1; entries.push([s, here.href]); entry++; }, replaceState(s, _, u) { if (u != null) here = new URL(u, here.href); entries[entry] = [s, here.href]; } };
const [PLATFORM, SYSTEM] = { macos: ["MacIntel", "Macintosh; Intel Mac OS X 10_15_7"], windows: ["Win32", "Windows NT 10.0; Win64; x64"] }[n.system()] ?? ["Linux x86_64", "X11; Linux x86_64"];
g.navigator = { userAgent: `Mozilla/5.0 (${SYSTEM}) palmor/0.1 Blitz`, platform: PLATFORM, vendor: "", language: n.language(), languages: [n.language()], onLine: true, maxTouchPoints: 0, hardwareConcurrency: 4, cookieEnabled: false, webdriver: false,
    clipboard: { writeText: async (t) => { if (!n.clipboardWrite(String(t))) throw new DOMException("Clipboard is not available", "NotAllowedError"); }, readText: async () => { throw new DOMException("Reading the clipboard is only possible in a paste event", "NotAllowedError"); } }, vibrate: () => false };
const fonts = Object.assign(new EventTarget(), { status: "loaded", ready: Promise.resolve(), check: () => true, load: async () => [], add() {}, delete() {}, forEach() {}, size: 0, [Symbol.iterator]: () => [][Symbol.iterator]() });

const show = (v, depth = 0) => {
    if (typeof v === "string") return depth ? JSON.stringify(v) : v;
    if (typeof v === "function") return `[Function ${v.name || "anonymous"}]`;
    if (typeof v !== "object" || v === null) return String(v);
    if (v instanceof Error) return `${v.name}: ${v.message}\n${v.stack ?? ""}`.trimEnd();
    if (v instanceof Node) return v.nodeType === 1 ? `<${v.localName}${v.id ? "#" + v.id : ""}>` : v.nodeName;
    if (depth > 2) return Array.isArray(v) ? "[…]" : "{…}";
    if (Array.isArray(v)) return `[${v.slice(0, 100).map((x) => show(x, depth + 1)).join(", ")}${v.length > 100 ? ", …" : ""}]`;
    if (v instanceof Map) return `Map(${v.size}) ${show(Object.fromEntries(v), depth + 1)}`;
    if (v instanceof Set) return `Set(${v.size}) ${show([...v], depth + 1)}`;
    return `{${Object.keys(v).slice(0, 50).map((k) => `${k}: ${show(v[k], depth + 1)}`).join(", ")}}`;
};
const format = (a) => { if (typeof a[0] === "string" && a.length > 1) { let i = 1; a = [a[0].replace(/%([sdifoOc%])/g, (m, c) => (c === "%" ? "%" : i >= a.length ? m : c === "c" ? (i++, "") : show(a[i++], c === "s" ? 0 : 1))), ...a.slice(i)]; } return a.map((x) => show(x)).join(" "); };
const counts = new Map(), clocks = new Map();
g.console = { log: (...a) => n.log(0, format(a)), info: (...a) => n.log(0, format(a)), debug: (...a) => n.log(3, format(a)), warn: (...a) => n.log(1, format(a)), error: (...a) => n.log(2, format(a)), trace: (...a) => n.log(0, format(a) + "\n" + new Error().stack), assert: (c, ...a) => { if (!c) n.log(2, "Assertion failed: " + format(a)); }, dir: (v) => n.log(0, show(v)), table: (v) => n.log(0, show(v)), group: (...a) => n.log(0, format(a)), groupCollapsed: (...a) => n.log(0, format(a)), groupEnd() {}, count(k = "default") { counts.set(k, (counts.get(k) ?? 0) + 1); n.log(0, `${k}: ${counts.get(k)}`); }, countReset(k = "default") { counts.delete(k); }, time(k = "default") { clocks.set(k, n.now()); }, timeEnd(k = "default") { n.log(0, `${k}: ${(n.now() - clocks.get(k)).toFixed(3)}ms`); clocks.delete(k); }, timeLog(k = "default") { n.log(0, `${k}: ${(n.now() - clocks.get(k)).toFixed(3)}ms`); }, clear() {} };

const document = wrap(n.document());
g.document = document;
parsedInline(document.$);
function parsedInline(id) { for (const [el, type, code] of n.inlineHandlers(id)) (el === document.body?.$ && /^(load|unload|beforeunload|hashchange|popstate|resize|message)$/.test(type) ? compileHandler(g, type, code) : compileHandler(wrap(el), type, code)); }

// ---- Entry points called from Rust -----------------------------------------------------------------
class DataTransfer {
    constructor(text) { this.$d = new Map(text ? [["text/plain", text]] : []); this.dropEffect = "none"; this.effectAllowed = "all"; this.files = []; this.items = []; }
    get types() { return [...this.$d.keys()]; } getData(k) { return this.$d.get(k === "text" ? "text/plain" : k) ?? ""; } setData(k, v) { this.$d.set(k === "text" ? "text/plain" : k, String(v)); } clearData(k) { k ? this.$d.delete(k) : this.$d.clear(); } setDragImage() {}
}
g.DataTransfer = DataTransfer;
const mods = (e, m) => { e.ctrlKey = !!(m & 1); e.shiftKey = !!(m & 2); e.altKey = !!(m & 4); e.metaKey = !!(m & 8); };
const KINDS = [
    (t) => new Event(t),
    (t, a, s) => {
        const pointer = /^(pointer|got|lost|click|auxclick|contextmenu)/.test(t), touch = t.startsWith("touch");
        const e = new (touch ? TouchEvent : pointer ? PointerEvent : MouseEvent)(t);
        [e.clientX, e.clientY, e.$px, e.$py, e.screenX, e.screenY, e.$ox, e.$oy, e.button, e.buttons] = a;
        mods(e, a[10]); e.detail = /^(click|dblclick|mousedown|mouseup)$/.test(t) ? (t === "dblclick" ? 2 : 1) : 0;
        if (pointer) { e.pointerId = a[11]; e.isPrimary = !!a[12]; e.pressure = a[13]; e.pointerType = s[0]; }
        if (/(over|out|enter|leave)$/.test(t)) e.relatedTarget = wrap(a[14]);
        if (touch) { const p = { identifier: a[11], target: null, clientX: a[0], clientY: a[1], pageX: a[2], pageY: a[3], screenX: a[4], screenY: a[5] }; e.changedTouches = [p]; e.touches = e.targetTouches = /end|cancel/.test(t) ? [] : [p]; }
        return e;
    },
    (t, a, s) => { const e = new KeyboardEvent(t); [e.charCode, e.keyCode, e.location] = a; e.repeat = !!a[3]; e.isComposing = !!a[4]; mods(e, a[5]); [e.key, e.code] = s; return e; },
    (t, a) => { const e = new WheelEvent(t); [e.deltaX, e.deltaY, e.deltaMode, e.clientX, e.clientY, e.$px, e.$py] = a; mods(e, a[7]); return e; },
    (t, a, s) => new AnimationEvent(t, { animationName: s[0], elapsedTime: a[0], pseudoElement: s[1] }),
    (t, a, s) => new TransitionEvent(t, { propertyName: s[0], elapsedTime: a[0], pseudoElement: s[1] }),
    (t, a, s) => new ClipboardEvent(t, { clipboardData: new DataTransfer(s[0]) }),
    (t, a, s) => new CompositionEvent(t, { data: s[0] }),
    (t, a, s) => { const e = new InputEvent(t, { inputType: s[0], isComposing: !!a[0] }); e.data = a[1] ? s[1] : null; return e; },
    (t, a) => new SubmitEvent(t, { submitter: wrap(a[0]) }),
    (t) => new FocusEvent(t),
    (t, a, s) => { const e = new DragEvent(t, { dataTransfer: new DataTransfer(s[0]) }); [e.clientX, e.clientY, e.$px, e.$py] = a; return e; },
    (t, a) => toggleEvent(t, !!a[0]),
];
n.install({
    // Returns bit flags: 1 default prevented, 2 propagation stopped, 4 a listener ran
    dispatch(chain, type, kind, flags, time, nums, strs) {
        // The page itself scrolls: the document is the target, and the event bubbles to the window
        if ((type === "scroll" || type === "scrollend") && chain.length === 1 && chain[0] === document.documentElement?.$) { chain = [document.$]; flags |= 1; }
        if (n.web && type.startsWith("animation") && strs[0].startsWith("palmor-animate-")) return [0, null];
        const e = KINDS[kind](type, nums, strs);
        e.bubbles = !!(flags & 1); e.cancelable = !!(flags & 2); e.isTrusted = !!(flags & 4); e.timeStamp = time;
        e.$t = chain.length ? chain[0] : g;
        // The engine's chain ends at the root element
        if (chain.length && chain.at(-1) !== document.$) chain.push(document.$);
        const ran = dispatchPath(e, [...chain, g]);
        if (!(e.$f & 1) && (type === "keydown" || type === "submit")) defaultAction(e, chain[0]);
        const copied = (type === "copy" || type === "cut") && e.$f & 1 ? e.clipboardData.getData("text/plain") : null;
        return [(e.$f & 1) | (e.$f & 6 ? 2 : 0) | (ran ? 4 : 0), copied];
    },
    documentEvent(type) { const e = new Event(type, { bubbles: true }); document.dispatchEvent(e); },
    scriptEvent(type, id) { wrap(id).dispatchEvent(new Event(type)); },
    windowEvent(type) { g.dispatchEvent(new Event(type)); },
    nativeChanges(removed, inserted) {
        for (const id of removed) detached(null, id, true);
        for (const id of inserted) if (n.connected(id)) parsed(wrap(n.parent(id)), [id]);
    },
    navigate,
    timer: fireTimer, frame: runFrame, canvasFlush: () => n.canvasFlush(), webglShow: () => n.webglShow?.(), mediaChanged, mediaFound, part, afterLayout, resized, settle, receive, checkMedia,
    fail(what, error) { reportError(error); },
    namedGlobals() { for (const id of n.queryAll(document.$, "[id]")) { const k = n.attr(id, "id"); if (k && !(k in g)) Object.defineProperty(g, k, { get: () => document.getElementById(k), set(v) { Object.defineProperty(g, k, { value: v, writable: true, configurable: true, enumerable: true }); }, configurable: true }); } },
});

for (const [name, { value }] of Object.entries(Object.getOwnPropertyDescriptors(g)))
    if (typeof value === "function" && value.prototype && /^[A-Z]/.test(name) && !builtins.has(name) && !Object.hasOwn(value.prototype, Symbol.toStringTag))
        Object.defineProperty(value.prototype, Symbol.toStringTag, { value: name, configurable: true });

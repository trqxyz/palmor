// Node wrappers. A wrapper is `{ $: <node id> }`; the tree itself lives in Rust.
//
// Lifetime: `nodes` holds weak references, `pins` keeps wrappers of nodes that are in the
// document alive (their listeners and expandos must survive). Wrappers of a detached tree
// keep each other alive through $c/$p/$g links, so the whole tree is collected at once and
// the finalizer then lets Rust free the nodes.

const nodes = new Map();
const pins = new Map();
const finalizer = new FinalizationRegistry((id) => {
    if (nodes.get(id)?.deref() === undefined) { nodes.delete(id); n.unwrap(id); }
});
const peek = (id) => pins.get(id) ?? nodes.get(id)?.deref();
const wrap = (id) => {
    if (id < 0) return null;
    const old = pins.get(id) ?? nodes.get(id)?.deref();
    if (old) return old;
    const [type, name, ns, connected] = n.wrap(id);
    switch (type) {
        case 1: return make(id, ns === SVG_NS ? svgClass(name) : htmlClass(name), connected, name, ns);
        case 3: return make(id, Text, connected);
        case 8: return make(id, Comment, connected);
        case 9: return make(id, HTMLDocument, connected);
        case 11: return make(id, DocumentFragment, connected);
        default: return make(id, Node, connected);
    }
};
const htmlClass = (name) => customElementClass(name) ?? TAGS[name] ?? (name.includes("-") ? HTMLElement : HTMLUnknownElement);
// `name` and `ns` are those of an element
const make = (id, Cls, connected, name, ns) => {
    const w = Object.create(Cls.prototype);
    w.$ = id;
    if (name !== undefined) { w.localName = name; w.namespaceURI = ns; }
    register(w, id, connected);
    return w;
};
const register = (w, id, connected) => {
    nodes.set(id, new WeakRef(w));
    finalizer.register(w, id);
    if (connected) pins.set(id, w);
};
const idOf = (node) => {
    const id = node?.$;
    if (typeof id !== "number") throw new TypeError("parameter is not of type 'Node'");
    return id;
};

// ---- Mutation observers -------------------------------------------------------------
const observers = new Set();
let recordsQueued = false;
class MutationObserver {
    constructor(cb) { this.cb = cb; this.targets = new Map(); this.records = []; }
    observe(target, o = {}) {
        const opts = { ...o };
        if (opts.attributes === undefined && (opts.attributeFilter || opts.attributeOldValue)) opts.attributes = true;
        if (opts.characterData === undefined && opts.characterDataOldValue) opts.characterData = true;
        if (!opts.childList && !opts.attributes && !opts.characterData) throw new TypeError("MutationObserver.observe: nothing to observe");
        this.targets.set(target, opts);
        observers.add(this);
    }
    disconnect() { this.targets.clear(); this.records = []; observers.delete(this); }
    takeRecords() { const r = this.records; this.records = []; return r; }
}
g.MutationObserver = MutationObserver;
const EMPTY = Object.freeze([]);
const record = (type, target, extra) => {
    for (const ob of observers) {
        for (const [root, o] of ob.targets) {
            if (!o[type] || (root !== target && !(o.subtree && root.contains(target)))) continue;
            if (type === "attributes" && o.attributeFilter && !o.attributeFilter.includes(extra.attributeName)) continue;
            const r = { type, target, addedNodes: EMPTY, removedNodes: EMPTY, previousSibling: null, nextSibling: null, attributeName: null, attributeNamespace: null, oldValue: null, ...extra };
            if (!(type === "attributes" ? o.attributeOldValue : o.characterDataOldValue)) r.oldValue = null;
            ob.records.push(r);
            if (!recordsQueued) { recordsQueued = true; queueMicrotask(deliverRecords); }
            break;
        }
    }
};
const deliverRecords = () => {
    recordsQueued = false;
    for (const ob of [...observers]) {
        const records = ob.takeRecords();
        if (records.length) try { ob.cb.call(ob, records, ob); } catch (e) { reportError(e); }
    }
};

// ---- Tree mutation ------------------------------------------------------------------
// Called for a child that has just been detached from `parent`
const detached = (parent, child, wasConnected) => {
    const w = peek(child);
    if (w && w.$p) { w.$p.$c?.delete(w); w.$p = null; }
    if (!wasConnected) return;
    const ids = n.wrappedIn(child);
    if (!ids.length) { n.free(child); return; }
    const group = ids.map(peek);
    for (const m of group) { pins.delete(m.$); if (group.length > 1) m.$g = group; }
    // The group must stay reachable from outside until the caller is done with it
    if (customCount) for (const m of group) m.$def && callReaction(m, "disconnectedCallback");
};
const attached = (parent, child, connected) => {
    if (connected) {
        // All of them are pinned before the first link that keeps another alive goes away
        const group = n.wrappedIn(child).map(peek);
        for (const m of group) if (m) pins.set(m.$, m);
        for (const m of group) if (m) unlink(m);
        if (customCount) upgradeTree(child);
        runInsertedScripts(child);
    } else {
        const w = peek(child);
        if (w) link(parent, w);
    }
};
const link = (parent, w) => { w.$p = parent; (parent.$c ??= new Set()).add(w); };
// Nodes in the document are pinned: they need no links
const unlink = (w) => { if (w.$c) w.$c = undefined; if (w.$p) w.$p = undefined; if (w.$g) w.$g = undefined; };
const removeId = (parentId, id) => {
    const connected = n.connected(id);
    const observed = observers.size > 0;
    const target = observed ? wrap(parentId) : null;
    const extra = observed ? { removedNodes: [wrap(id)], previousSibling: wrap(n.prev(id)), nextSibling: wrap(n.next(id)) } : null;
    n.remove(id);
    detached(parentId, id, connected);
    if (observed) record("childList", target, extra);
};
// Insert a node (or a fragment's children) before `ref` (-1: append)
const insert = (parent, child, ref) => {
    const pid = parent.$, cid = idOf(child);
    if (!observers.size) {
        const connected = n.insertNew(pid, cid, ref);
        if (connected === 0) { link(parent, child); return child; }
        if (connected === 1) { attached(parent, cid, true); return child; }
    }
    if (n.contains(cid, pid)) throw new DOMException("The new child is an ancestor of the parent", "HierarchyRequestError");
    const ids = child instanceof DocumentFragment ? n.children(cid) : [cid];
    if (ref === cid) ref = n.next(cid);
    for (const id of ids) { const old = n.parent(id); if (old >= 0) removeId(old, id); }
    if (!ids.length) return child;
    n.insert(pid, ids, ref);
    const connected = n.connected(pid);
    for (const id of ids) attached(parent, id, connected);
    if (observers.size) record("childList", parent, { addedNodes: ids.map(wrap), previousSibling: wrap(n.prev(ids[0])), nextSibling: wrap(ref) });
    return child;
};
const clearChildren = (parent) => { for (const id of n.children(parent.$)) removeId(parent.$, id); };
const toNode = (v) => (v instanceof Node ? v : document.createTextNode(String(v)));
const toFragment = (args) => {
    if (args.length === 1) return toNode(args[0]);
    const f = document.createDocumentFragment();
    for (const a of args) f.appendChild(toNode(a));
    return f;
};

// The result of querySelectorAll is an array with a few extra methods. `liveList` makes the live
// collections: a proxy whose prototype has the same methods.
class NodeList extends Array { item(i) { return this[i] ?? null; } }
class HTMLCollection extends NodeList { namedItem(k) { return this.find((e) => e.id === k || e.getAttribute("name") === k) ?? null; } }
const listOf = (Cls, ids) => { const r = new Cls(); for (let i = 0; i < ids.length; i++) r.push(wrap(ids[i])); return r; };
// `ids()` lists all nodes, `at(i)` finds one without listing the others. The list is kept until
// the tree changes. A loop that changes the tree and reads one item per turn never needs it.
const liveList = (Cls, ids, at, currentVersion = n.treeVersion) => {
    let list = null, version = -1, asked = -1;
    const all = () => {
        const now = currentVersion();
        if (version !== now) { list = ids(); version = now; }
        return list;
    };
    const item = (i) => {
        if (at) {
            const now = currentVersion();
            if (version !== now && asked !== now) { asked = now; return wrap(at(i)); }
        }
        return wrap(all()[i] ?? -1);
    };
    return new Proxy(Object.create(Cls.prototype), {
        get(target, key) {
            if (key === "length") return all().length;
            if (typeof key === "string") {
                const i = +key;
                if (i >= 0 && Number.isInteger(i)) return item(i) ?? undefined;
                if (Cls === HTMLCollection && !(key in target)) return target.namedItem.call(all().map(wrap), key) ?? undefined;
            }
            return Reflect.get(target, key);
        },
        has(target, key) { return typeof key === "string" && /^\d+$/.test(key) ? +key < all().length : key === "length" || key in target; },
        ownKeys() { return all().map((_, i) => String(i)); },
        getOwnPropertyDescriptor(_, key) { const v = typeof key === "string" && /^\d+$/.test(key) ? item(+key) : null; return v ? { value: v, enumerable: true, configurable: true, writable: false } : undefined; },
        set() { return false; },
    });
};
const liveQuery = (root, selector) => liveList(HTMLCollection, () => n.queryAll(root.$, selector) ?? [], undefined, n.matchVersion);
Object.assign(g, { NodeList, HTMLCollection });

class Node extends EventTarget {
    constructor() { super(); throw new TypeError("Illegal constructor"); }
    get nodeType() { return 0; }
    get nodeName() { return ""; }
    get nodeValue() { return null; }
    set nodeValue(_) {}
    get parentNode() { return wrap(n.parent(this.$)); }
    get parentElement() { const p = this.parentNode; return p && p.nodeType === 1 ? p : null; }
    get childNodes() { const id = this.$; return this.$nodes ??= liveList(NodeList, () => n.children(id), (i) => n.childAt(id, i)); }
    get firstChild() { return wrap(n.first(this.$)); }
    get lastChild() { return wrap(n.last(this.$)); }
    get previousSibling() { return wrap(n.prev(this.$)); }
    get nextSibling() { return wrap(n.next(this.$)); }
    get isConnected() { return n.connected(this.$); }
    get ownerDocument() { return document; }
    get baseURI() { return location.href; }
    get textContent() { return n.text(this.$); }
    set textContent(v) {
        v = v == null ? "" : String(v);
        if (!observers.size && n.setSoleText(this.$, v)) return;
        clearChildren(this);
        if (v !== "") insert(this, document.createTextNode(v), -1);
    }
    appendChild(c) { return insert(this, c, -1); }
    insertBefore(c, ref) {
        if (ref == null) return insert(this, c, -1);
        if (n.parent(idOf(ref)) !== this.$) throw new DOMException("The reference node is not a child of this node", "NotFoundError");
        return insert(this, c, ref.$);
    }
    removeChild(c) {
        if (n.parent(idOf(c)) !== this.$) throw new DOMException("The node to be removed is not a child of this node", "NotFoundError");
        removeId(this.$, c.$);
        return c;
    }
    replaceChild(c, old) {
        if (n.parent(idOf(old)) !== this.$) throw new DOMException("The node to be replaced is not a child of this node", "NotFoundError");
        if (c === old) return old;
        const ref = n.next(old.$);
        removeId(this.$, old.$);
        insert(this, c, ref === c.$ ? n.next(c.$) : ref);
        return old;
    }
    hasChildNodes() { return n.first(this.$) >= 0; }
    contains(o) { return o != null && n.contains(this.$, idOf(o)); }
    cloneNode(deep) {
        const w = wrap(n.clone(this.$, !!deep));
        if (customCount) upgradeTree(w.$);
        return w;
    }
    getRootNode() { return wrap(n.root(this.$)); }
    isSameNode(o) { return this === o; }
    isEqualNode(o) { return !!o && this.nodeType === o.nodeType && (this.nodeType === 1 ? this.outerHTML === o.outerHTML : this.nodeValue === o.nodeValue && this.textContent === o.textContent); }
    normalize() {
        for (const id of n.children(this.$)) {
            const c = wrap(id);
            if (c.nodeType === 1) c.normalize();
            else if (c.nodeType === 3) {
                const p = c.previousSibling;
                if (c.data === "") c.remove();
                else if (p?.nodeType === 3) { p.data += c.data; c.remove(); }
            }
        }
    }
    compareDocumentPosition(o) {
        if (this === o) return 0;
        if (n.contains(this.$, idOf(o))) return 20;
        if (n.contains(o.$, this.$)) return 10;
        return n.precedes(this.$, o.$) ? 4 : 2;
    }
    lookupNamespaceURI() { return null; }
    $path() {
        const path = [this];
        for (let id = n.parent(this.$); id >= 0; id = n.parent(id)) path.push(id);
        if (path.length > 1 ? n.connected(this.$) : this === document) path.push(g);
        return path;
    }
}
Object.entries({ ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, CDATA_SECTION_NODE: 4, PROCESSING_INSTRUCTION_NODE: 7, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_TYPE_NODE: 10, DOCUMENT_FRAGMENT_NODE: 11, DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16 })
    .forEach(([k, v]) => { Node[k] = v; Node.prototype[k] = v; });
g.Node = Node;

const mixin = (Cls, src) => Object.defineProperties(Cls.prototype, Object.getOwnPropertyDescriptors(src));
const ChildNode = {
    remove() { const p = n.parent(this.$); if (p >= 0) removeId(p, this.$); },
    before(...a) { this.parentNode?.insertBefore(toFragment(a), this); },
    after(...a) { this.parentNode?.insertBefore(toFragment(a), this.nextSibling); },
    replaceWith(...a) { const p = this.parentNode, next = this.nextSibling; if (!p) return; this.remove(); p.insertBefore(toFragment(a), next?.parentNode === p ? next : null); },
    get nextElementSibling() { let c = this.nextSibling; while (c && c.nodeType !== 1) c = c.nextSibling; return c; },
    get previousElementSibling() { let c = this.previousSibling; while (c && c.nodeType !== 1) c = c.previousSibling; return c; },
};
const query = (f) => { const r = f(); if (r === null) throw new DOMException("The string is not a valid selector", "SyntaxError"); return r; };
const ParentNode = {
    append(...a) { insert(this, toFragment(a), -1); },
    prepend(...a) { insert(this, toFragment(a), n.first(this.$)); },
    replaceChildren(...a) { const f = a.length ? toFragment(a) : null; clearChildren(this); if (f) insert(this, f, -1); },
    get children() { const id = this.$; return this.$kids ??= liveList(HTMLCollection, () => n.elements(id), (i) => n.elementAt(id, i)); },
    get childElementCount() { return n.elements(this.$).length; },
    get firstElementChild() { return wrap(n.elements(this.$)[0] ?? -1); },
    get lastElementChild() { return wrap(n.elements(this.$).at(-1) ?? -1); },
    querySelector(s) { return wrap(query(() => n.query(this.$, String(s)))); },
    querySelectorAll(s) { return listOf(NodeList, query(() => n.queryAll(this.$, String(s)))); },
};

class CharacterData extends Node {
    get data() { return n.data(this.$); }
    set data(v) {
        v = v == null ? "" : String(v);
        const old = observers.size ? this.data : null;
        n.setData(this.$, v);
        if (observers.size) record("characterData", this, { oldValue: old });
    }
    get nodeValue() { return this.data; }
    set nodeValue(v) { this.data = v; }
    get textContent() { return this.data; }
    set textContent(v) { this.data = v; }
    get length() { return this.data.length; }
    substringData(o, c) { return this.data.substr(o, c); }
    appendData(s) { this.data += s; }
    insertData(o, s) { this.replaceData(o, 0, s); }
    deleteData(o, c) { this.replaceData(o, c, ""); }
    replaceData(o, c, s) { const d = this.data; this.data = d.slice(0, o) + s + d.slice(o + c); }
}
mixin(CharacterData, ChildNode);
class Text extends CharacterData {
    constructor(data = "") { return document.createTextNode(data); }
    get nodeType() { return 3; }
    get nodeName() { return "#text"; }
    get wholeText() { return this.data; }
    splitText(o) { const t = document.createTextNode(this.data.slice(o)); this.data = this.data.slice(0, o); this.after(t); return t; }
}
class Comment extends CharacterData {
    constructor(data = "") { return document.createComment(data); }
    get nodeType() { return 8; }
    get nodeName() { return "#comment"; }
}
class DocumentFragment extends Node {
    constructor() { return document.createDocumentFragment(); }
    get nodeType() { return 11; }
    get nodeName() { return "#document-fragment"; }
    getElementById(id) { return this.querySelector("#" + CSS.escape(id)); }
}
mixin(DocumentFragment, ParentNode);
Object.assign(g, { CharacterData, Text, Comment, DocumentFragment });

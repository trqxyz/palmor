// Element, HTMLElement and the per-tag interfaces.

const HTML_NS = "http://www.w3.org/1999/xhtml", SVG_NS = "http://www.w3.org/2000/svg";

class DOMTokenList {
    #el; #attr;
    constructor(el, attr) { this.#el = el; this.#attr = attr; }
    #get() { return (this.#el.getAttribute(this.#attr) ?? "").split(/\s+/).filter(Boolean); }
    #set(list) { this.#el.setAttribute(this.#attr, list.join(" ")); }
    #check(t) { t = String(t); if (t === "") throw new DOMException("The token must not be empty", "SyntaxError"); if (/\s/.test(t)) throw new DOMException("The token must not contain whitespace", "InvalidCharacterError"); return t; }
    get length() { return this.#get().length; }
    get value() { return this.#el.getAttribute(this.#attr) ?? ""; }
    set value(v) { this.#el.setAttribute(this.#attr, v); }
    item(i) { return this.#get()[i] ?? null; }
    contains(t) { return this.#get().includes(String(t)); }
    add(...ts) { const l = this.#get(), len = l.length; for (const t of ts) { this.#check(t); if (!l.includes(String(t))) l.push(String(t)); } if (l.length !== len) this.#set(l); }
    remove(...ts) { const l = this.#get(); ts.forEach((t) => this.#check(t)); const r = l.filter((t) => !ts.includes(t)); if (r.length !== l.length) this.#set(r); }
    toggle(t, force) { t = this.#check(t); const has = this.contains(t); if (has ? force === true : force === false) return has; has ? this.remove(t) : this.add(t); return !has; }
    replace(a, b) { const l = this.#get(), i = l.indexOf(this.#check(a)); if (i < 0) return false; l[i] = this.#check(b); this.#set([...new Set(l)]); return true; }
    supports() { return true; }
    forEach(f, t) { this.#get().forEach((v, i) => f.call(t, v, i, this)); }
    keys() { return this.#get().keys(); }
    values() { return this.#get().values(); }
    entries() { return this.#get().entries(); }
    [Symbol.iterator]() { return this.values(); }
    toString() { return this.value; }
}
g.DOMTokenList = DOMTokenList;

const kebab = (p) => {
    if (p === "cssFloat") return "float";
    const k = p.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    return /^(webkit|moz|ms)-/.test(k) ? "-" + k : k;
};
class CSSStyleDeclaration {
    get length() { return this.$names().length; }
    item(i) { return this.$names()[i] ?? ""; }
    [Symbol.iterator]() { return this.$names()[Symbol.iterator](); }
}
class InlineStyle extends CSSStyleDeclaration {
    constructor(el) { super(); this.$el = el; }
    get cssText() { return n.styleText(this.$el.$); }
    set cssText(v) { this.$el.setAttribute("style", n.cssNormalize(String(v))); }
    getPropertyValue(k) { return n.styleGet(this.$el.$, String(k)); }
    getPropertyPriority(k) { return new RegExp(`(?:^|;)\\s*${String(k)}\\s*:[^;]*!\\s*important`, "i").test(this.cssText) ? "important" : ""; }
    setProperty(k, v, priority) {
        const old = observers.size ? this.$el.getAttribute("style") : null;
        n.styleSet(this.$el.$, String(k), v == null ? "" : String(v), String(priority ?? "").toLowerCase() === "important");
        if (observers.size) record("attributes", this.$el, { attributeName: "style", oldValue: old });
    }
    removeProperty(k) { const old = this.getPropertyValue(k); if (old !== "") this.setProperty(k, ""); return old; }
    $names() { return this.cssText.split(/;\s*(?![^(]*\))/).map((d) => d.split(":")[0].trim()).filter(Boolean); }
}
class ComputedStyle extends CSSStyleDeclaration {
    constructor(id, pseudo) { super(); this.$id = id; this.$pseudo = pseudo; }
    get cssText() { return ""; }
    getPropertyValue(k) { return n.computed(this.$id, this.$pseudo, String(k).trim().toLowerCase()); }
    getPropertyPriority() { return ""; }
    setProperty() { throw new DOMException("Computed styles are read-only", "NoModificationAllowedError"); }
    removeProperty() { this.setProperty(); }
    $names() { return n.computedNames(); }
}
// One accessor per supported property, in both spellings: `"gridArea" in style` must work
for (const name of n.cssNames()) {
    const camel = name.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
    const d = { get() { return this.getPropertyValue(name); }, set(v) { this.setProperty(name, v); }, configurable: true, enumerable: true };
    const p = CSSStyleDeclaration.prototype;
    Object.defineProperty(p, name, d);
    if (camel !== name) Object.defineProperty(p, camel, d);
    if (name.startsWith("-webkit-")) Object.defineProperty(p, "w" + camel.slice(1), d);
    if (name === "float") Object.defineProperty(p, "cssFloat", d);
}
g.CSSStyleDeclaration = CSSStyleDeclaration;

const dataKey = (p) => "data-" + String(p).replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
const datasetOf = (el) => new Proxy({}, {
    get: (_, p) => (typeof p === "string" ? el.getAttribute(dataKey(p)) ?? undefined : undefined),
    set: (_, p, v) => (el.setAttribute(dataKey(p), v), true),
    has: (_, p) => el.hasAttribute(dataKey(p)),
    deleteProperty: (_, p) => (el.removeAttribute(dataKey(p)), true),
    ownKeys: () => el.getAttributeNames().filter((k) => k.startsWith("data-")).map((k) => k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase())),
    getOwnPropertyDescriptor: (_, p) => (el.hasAttribute(dataKey(p)) ? { value: el.getAttribute(dataKey(p)), enumerable: true, configurable: true, writable: true } : undefined),
});

const compileHandler = (el, type, code) => {
    try { el["on" + type] = new Function("event", code); } catch (e) { reportError(e); }
};
const scrollArgs = (a, b) => (typeof a === "object" && a !== null ? [a.left ?? NaN, a.top ?? NaN, a.behavior ?? "auto"] : [Number(a), Number(b), "auto"]);
const rectOf = (r) => ({ x: r[0], y: r[1], width: r[2], height: r[3], left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3], toJSON() { const { toJSON, ...o } = this; return o; } });

class Element extends Node {
    get nodeType() { return 1; }
    get tagName() { return this.namespaceURI === HTML_NS ? this.localName.toUpperCase() : this.localName; }
    get nodeName() { return this.tagName; }
    get prefix() { return null; }
    getAttribute(k) { return n.attr(this.$, this.$attr(k)); }
    getAttributeNS(_, k) { return n.attr(this.$, String(k)); }
    hasAttribute(k) { return this.getAttribute(k) !== null; }
    hasAttributes() { return n.attrs(this.$).length > 0; }
    $attr(k) { k = String(k); return this.namespaceURI === HTML_NS ? k.toLowerCase() : k; }
    setAttribute(k, v) {
        k = this.$attr(k); v = String(v);
        const old = observers.size || this.$def ? n.attr(this.$, k) : null;
        n.setAttr(this.$, k, v);
        if (k.length > 2 && k[0] === "o" && k[1] === "n") compileHandler(this, k.slice(2), v);
        if (observers.size) record("attributes", this, { attributeName: k, oldValue: old });
        if (this.$def) attributeReaction(this, k, old, v);
    }
    setAttributeNS(_, k, v) { this.setAttribute(String(k).replace(/^xlink:/, ""), v); }
    removeAttribute(k) {
        k = this.$attr(k);
        const old = n.attr(this.$, k);
        if (old === null) return;
        n.removeAttr(this.$, k);
        if (k.startsWith("on")) setHandler(this, k.slice(2), null);
        if (observers.size) record("attributes", this, { attributeName: k, oldValue: old });
        if (this.$def) attributeReaction(this, k, old, null);
    }
    removeAttributeNS(_, k) { this.removeAttribute(k); }
    toggleAttribute(k, force) { const has = this.hasAttribute(k); if (force ?? !has) { if (!has) this.setAttribute(k, ""); return true; } if (has) this.removeAttribute(k); return false; }
    getAttributeNames() { return n.attrs(this.$).filter((_, i) => i % 2 === 0); }
    get attributes() {
        const flat = n.attrs(this.$), r = [];
        for (let i = 0; i < flat.length; i += 2) r.push({ name: flat[i], localName: flat[i], nodeName: flat[i], value: flat[i + 1], nodeValue: flat[i + 1], specified: true, ownerElement: this });
        r.item = (i) => r[i] ?? null;
        r.getNamedItem = (k) => r.find((a) => a.name === k) ?? null;
        return r;
    }
    getAttributeNode(k) { return this.attributes.getNamedItem(k); }
    get classList() { return (this.$cl ??= new DOMTokenList(this, "class")); }
    set classList(v) { this.className = v; }
    get className() { return this.getAttribute("class") ?? ""; }
    set className(v) { this.setAttribute("class", v); }
    matches(s) { return query(() => n.matches(this.$, String(s))); }
    closest(s) { return wrap(query(() => n.closest(this.$, String(s)))); }
    getElementsByTagName(t) { return liveQuery(this, t === "*" ? "*" : CSS.escape(t)); }
    getElementsByClassName(c) { return liveQuery(this, String(c).trim().split(/\s+/).map((x) => "." + CSS.escape(x)).join("")); }
    get innerHTML() { return n.html(this.$); }
    set innerHTML(v) {
        clearChildren(this);
        v = v == null ? "" : String(v);
        if (v === "") return;
        n.setHtml(this.$, v);
        parsed(this, n.children(this.$));
    }
    get outerHTML() { return n.outerHtml(this.$); }
    set outerHTML(v) { const t = document.createElement("template"); t.innerHTML = v; this.replaceWith(t.content); }
    insertAdjacentHTML(pos, html) { const t = document.createElement("template"); t.innerHTML = html; this.insertAdjacentElement(pos, t.content); }
    insertAdjacentText(pos, s) { this.insertAdjacentElement(pos, document.createTextNode(s)); }
    insertAdjacentElement(pos, e) {
        switch (String(pos).toLowerCase()) {
            case "beforebegin": this.before(e); break;
            case "afterbegin": this.insertBefore(e, this.firstChild); break;
            case "beforeend": this.appendChild(e); break;
            case "afterend": this.after(e); break;
            default: throw new DOMException("Invalid position", "SyntaxError");
        }
        return e;
    }
    getBoundingClientRect() { return rectOf(n.rect(this.$)); }
    getClientRects() { return n.rects(this.$).map(rectOf); }
    get clientWidth() { return n.client(this.$)[0]; }
    get clientHeight() { return n.client(this.$)[1]; }
    get clientLeft() { return n.client(this.$)[2]; }
    get clientTop() { return n.client(this.$)[3]; }
    get scrollWidth() { return n.scrollInfo(this.$)[2]; }
    get scrollHeight() { return n.scrollInfo(this.$)[3]; }
    get scrollLeft() { return n.scrollInfo(this.$)[0]; }
    set scrollLeft(v) { n.scrollTo(this.$, Number(v) || 0, NaN, "auto"); }
    get scrollTop() { return n.scrollInfo(this.$)[1]; }
    set scrollTop(v) { n.scrollTo(this.$, NaN, Number(v) || 0, "auto"); }
    scrollTo(a, b) { n.scrollTo(this.$, ...scrollArgs(a, b)); }
    scroll(a, b) { this.scrollTo(a, b); }
    scrollBy(a, b) { const [x, y, mode] = scrollArgs(a, b); n.scrollTo(this.$, this.scrollLeft + (x || 0), this.scrollTop + (y || 0), mode); }
    scrollIntoView(o) { const d = typeof o === "object" && o ? o : { block: o === false ? "end" : "start" }; n.scrollIntoView(this.$, d.behavior ?? "auto", d.block ?? "start", d.inline ?? "nearest"); }
    setPointerCapture(p) { if (!n.capture(this.$, p)) throw new DOMException("No active pointer with the given id", "NotFoundError"); }
    releasePointerCapture(p) { n.releaseCapture(this.$, p); }
    hasPointerCapture(p) { return n.hasCapture(this.$, p); }
    checkVisibility() { return n.rects(this.$).length > 0 && getComputedStyle(this).visibility === "visible"; }
    get shadowRoot() { return null; }
    get assignedSlot() { return null; }
}
mixin(Element, ChildNode);
mixin(Element, ParentNode);
g.Element = Element;

// IDL attributes that reflect content attributes
const reflect = (Cls, { str = [], bool = [], num = [], names = {} }) => {
    const def = (k, get, set) => Object.defineProperty(Cls.prototype, k, { get, set, configurable: true, enumerable: true });
    const attr = (k) => names[k] ?? k.toLowerCase();
    for (const k of str) { const a = attr(k); def(k, function () { return this.getAttribute(a) ?? ""; }, function (v) { this.setAttribute(a, v); }); }
    for (const k of bool) { const a = attr(k); def(k, function () { return this.hasAttribute(a); }, function (v) { v ? this.setAttribute(a, "") : this.removeAttribute(a); }); }
    for (const [k, dflt] of num) { const a = attr(k); def(k, function () { const v = parseInt(this.getAttribute(a), 10); return Number.isNaN(v) ? dflt : v; }, function (v) { this.setAttribute(a, Math.trunc(Number(v)) || 0); }); }
};
const ARIA = ["ariaActiveDescendant", "ariaAtomic", "ariaBusy", "ariaChecked", "ariaCurrent", "ariaDescription", "ariaDisabled", "ariaExpanded", "ariaHasPopup", "ariaHidden", "ariaInvalid", "ariaLabel", "ariaLevel", "ariaLive", "ariaModal", "ariaOrientation", "ariaPressed", "ariaReadOnly", "ariaRequired", "ariaRoleDescription", "ariaSelected", "ariaSort", "ariaValueMax", "ariaValueMin", "ariaValueNow", "ariaValueText"];
for (const k of ["role", ...ARIA]) {
    const a = k === "role" ? k : "aria-" + k.slice(4).toLowerCase();
    Object.defineProperty(Element.prototype, k, { get() { return this.getAttribute(a); }, set(v) { v == null ? this.removeAttribute(a) : this.setAttribute(a, v); }, configurable: true, enumerable: true });
}
reflect(Element, { str: ["id", "slot"] });

const HANDLERS = "abort animationcancel animationend animationiteration animationstart auxclick beforeinput beforetoggle blur cancel change click close contextmenu copy cut dblclick drag dragend dragenter dragleave dragover dragstart drop error focus focusin focusout gotpointercapture input invalid keydown keypress keyup load lostpointercapture mousedown mouseenter mouseleave mousemove mouseout mouseover mouseup paste pointercancel pointerdown pointerenter pointerleave pointermove pointerout pointerover pointerup reset resize scroll scrollend select selectionchange selectstart submit toggle touchcancel touchend touchmove touchstart transitioncancel transitionend transitionrun transitionstart wheel".split(" ");
const htmlOrSvg = {
    get style() { return (this.$st ??= new InlineStyle(this)); },
    set style(v) { this.style.cssText = v; },
    get dataset() { return (this.$ds ??= datasetOf(this)); },
    get tabIndex() { const v = parseInt(this.getAttribute("tabindex"), 10); return Number.isNaN(v) ? (/^(a|button|input|select|textarea|summary)$/.test(this.localName) ? 0 : -1) : v; },
    set tabIndex(v) { this.setAttribute("tabindex", v); },
    focus(o) { n.focus(this.$, !!o?.preventScroll, o?.focusVisible === undefined ? null : !!o.focusVisible); },
    blur() { if (n.active() === this.$) n.blur(); },
    get nonce() { return ""; },
};

class HTMLElement extends Element {
    constructor() {
        // `new MyElement()` for a registered custom element
        const def = definitions.get(new.target);
        if (!def) throw new TypeError("Illegal constructor");
        if (upgrading) { const el = upgrading; upgrading = null; return el; }
        const id = n.createElement(def.name, HTML_NS);
        const w = Object.create(new.target.prototype);
        n.wrap(id);
        w.$ = id; w.localName = def.name; w.namespaceURI = HTML_NS; w.$def = def;
        register(w, id, false);
        return w;
    }
    get innerText() { return n.innerText(this.$); }
    set innerText(v) { this.textContent = v; }
    get outerText() { return this.innerText; }
    get offsetWidth() { return n.offset(this.$)[2]; }
    get offsetHeight() { return n.offset(this.$)[3]; }
    get offsetLeft() { return n.offset(this.$)[0]; }
    get offsetTop() { return n.offset(this.$)[1]; }
    get offsetParent() { return wrap(n.offsetParent(this.$)); }
    get isContentEditable() { return false; }
    get contentEditable() { return this.getAttribute("contenteditable") ?? "inherit"; }
    set contentEditable(v) { this.setAttribute("contenteditable", v); }
    get draggable() { return this.getAttribute("draggable") === "true"; }
    set draggable(v) { this.setAttribute("draggable", !!v); }
    click() { if (!this.disabled) n.click(this.$); }
    attachInternals() { return { setFormValue() {}, setValidity() {}, states: new Set() }; }
}
mixin(HTMLElement, htmlOrSvg);
reflect(HTMLElement, { str: ["title", "lang", "dir", "accessKey", "autocapitalize", "enterKeyHint", "inputMode", "popover"], bool: ["hidden", "inert", "autofocus"] });
defineHandlers(HTMLElement.prototype, HANDLERS);
class HTMLUnknownElement extends HTMLElement {}
Object.assign(g, { HTMLElement, HTMLUnknownElement });

const TAGS = Object.create(null);
const tag = (name, tags, body, refl) => {
    const Cls = { [name]: class extends HTMLElement {} }[name];
    if (body) mixin(Cls, body);
    if (refl) reflect(Cls, refl);
    for (const t of tags.split(" ")) if (t) TAGS[t] = Cls;
    return (g[name] = Cls);
};
const formOf = { get form() { const id = this.getAttribute("form"); return id ? document.getElementById(id) : this.closest("form"); }, get labels() { return listOf(NodeList, this.id ? n.queryAll(document.$, `label[for="${CSS.escape(this.id)}"]`) : []).concat(this.closest("label") ?? []); } };
const validity = {
    get validity() { const valueMissing = this.required && !this.disabled && (this.type === "checkbox" ? !this.checked : !this.value); const customError = !!this.$err; return { valueMissing, customError, valid: !valueMissing && !customError }; },
    get validationMessage() { return this.$err || (this.validity.valueMissing ? "Please fill out this field." : ""); },
    get willValidate() { return !this.disabled; },
    setCustomValidity(m) { this.$err = String(m); },
    checkValidity() { if (this.validity.valid) return true; this.dispatchEvent(new Event("invalid", { cancelable: true })); return false; },
    reportValidity() { return this.checkValidity(); },
};
const selection = {
    get selectionStart() { return n.selection(this.$)[0] ?? null; },
    set selectionStart(v) { this.setSelectionRange(v, Math.max(v, this.selectionEnd ?? v)); },
    get selectionEnd() { return n.selection(this.$)[1] ?? null; },
    set selectionEnd(v) { this.setSelectionRange(Math.min(v, this.selectionStart ?? v), v); },
    get selectionDirection() { return "none"; },
    setSelectionRange(a, b) { n.setSelection(this.$, a ?? 0, b ?? 0); },
    select() { this.focus(); n.setSelection(this.$, 0, 4294967295); },
    setRangeText(s, a = this.selectionStart, b = this.selectionEnd) { const v = this.value; this.value = v.slice(0, a) + s + v.slice(b); },
};
tag("HTMLHtmlElement", "html"); tag("HTMLHeadElement", "head"); tag("HTMLTitleElement", "title", { get text() { return this.textContent; }, set text(v) { this.textContent = v; } });
tag("HTMLBodyElement", "body"); tag("HTMLDivElement", "div"); tag("HTMLSpanElement", "span"); tag("HTMLParagraphElement", "p"); tag("HTMLHeadingElement", "h1 h2 h3 h4 h5 h6");
tag("HTMLUListElement", "ul"); tag("HTMLOListElement", "ol"); tag("HTMLLIElement", "li", null, { num: [["value", 0]] }); tag("HTMLDListElement", "dl"); tag("HTMLPreElement", "pre"); tag("HTMLBRElement", "br"); tag("HTMLHRElement", "hr"); tag("HTMLQuoteElement", "q blockquote"); tag("HTMLModElement", "ins del");
for (const t of "abbr address article aside b bdi bdo cite code dd dfn dt em figcaption figure footer header hgroup i kbd main mark nav noscript rp rt ruby s samp search section small strong sub summary sup u var wbr".split(" ")) TAGS[t] = HTMLElement;
const urlParts = {};
for (const k of ["protocol", "host", "hostname", "port", "pathname", "search", "hash", "origin"]) Object.defineProperty(urlParts, k, { get() { try { return new URL(this.href)[k]; } catch { return ""; } }, enumerable: true, configurable: true });
Object.defineProperty(urlParts, "href", { get() { const h = this.getAttribute("href"); if (h === null) return ""; try { return new URL(h, location.href).href; } catch { return h; } }, set(v) { this.setAttribute("href", v); }, configurable: true });
urlParts.toString = function () { return this.href; };
tag("HTMLAnchorElement", "a area", urlParts, { str: ["target", "rel", "download", "type", "hreflang"] });
tag("HTMLButtonElement", "button", { get type() { const t = this.getAttribute("type"); return t === "button" || t === "reset" ? t : "submit"; }, set type(v) { this.setAttribute("type", v); } }, { str: ["value", "name"], bool: ["disabled"] });
mixin(g.HTMLButtonElement, formOf); mixin(g.HTMLButtonElement, validity);
tag("HTMLInputElement", "input", {
    get type() { return (this.getAttribute("type") || "text").toLowerCase(); }, set type(v) { this.setAttribute("type", v); },
    get value() { if (this.type === "file") { const f = this.files[0]; return f ? "C:\\fakepath\\" + f.name : ""; } const v = n.value(this.$); return v === "" && /^(checkbox|radio)$/.test(this.type) && !this.hasAttribute("value") ? "on" : v; }, set value(v) { n.setValue(this.$, v == null ? "" : String(v)); },
    get valueAsNumber() { return this.value === "" ? NaN : Number(this.value); }, set valueAsNumber(v) { this.value = v; },
    get checked() { return n.checked(this.$); }, set checked(v) { n.setChecked(this.$, !!v); },
    get indeterminate() { return n.indeterminate(this.$); }, set indeterminate(v) { n.setIndeterminate(this.$, !!v); },
    get defaultValue() { return this.getAttribute("value") ?? ""; }, set defaultValue(v) { const cur = n.value(this.$), dirty = cur !== this.defaultValue; this.setAttribute("value", v); if (dirty) n.setValue(this.$, cur); },
    get defaultChecked() { return this.hasAttribute("checked"); }, set defaultChecked(v) { const c = this.checked; this.toggleAttribute("checked", !!v); n.setChecked(this.$, c); },
    get files() {
        if (this.type !== "file") return null;
        const now = n.files(this.$), key = JSON.stringify(now);
        // The same files are the same objects
        if (!this.$files || this.$files[0] !== key) this.$files = [key, new FileList(now.map(([path, size, lastModified]) => File.$chosen(path, size, lastModified)))];
        return this.$files[1];
    },
}, { str: ["name", "placeholder", "min", "max", "step", "pattern", "accept", "autocomplete", "src", "alt"], bool: ["disabled", "required", "readOnly", "multiple"], num: [["maxLength", -1], ["minLength", -1], ["size", 20]] });
tag("HTMLTextAreaElement", "textarea", {
    get type() { return "textarea"; },
    get value() { return n.value(this.$); }, set value(v) { n.setValue(this.$, v == null ? "" : String(v)); },
    get defaultValue() { return this.textContent; }, set defaultValue(v) { this.textContent = v; },
    get textLength() { return this.value.length; },
}, { str: ["name", "placeholder", "autocomplete", "wrap"], bool: ["disabled", "required", "readOnly"], num: [["rows", 2], ["cols", 20], ["maxLength", -1], ["minLength", -1]] });
for (const C of [g.HTMLInputElement, g.HTMLTextAreaElement]) { mixin(C, formOf); mixin(C, validity); mixin(C, selection); }
tag("HTMLSelectElement", "select", {
    get type() { return this.multiple ? "select-multiple" : "select-one"; },
    get options() { return this.$options ??= liveQuery(this, "option"); },
    get length() { return this.options.length; },
    get selectedOptions() { return this.options.filter((o) => o.selected); },
    get selectedIndex() { return this.options.findIndex((o) => o.selected); }, set selectedIndex(i) { n.clearSelect(this.$); const o = this.options[i]; if (o) n.setSelected(o.$, true); },
    get value() { return this.options[this.selectedIndex]?.value ?? ""; }, set value(v) { this.selectedIndex = this.options.findIndex((o) => o.value === String(v)); },
    add(o, before) { this.insertBefore(o, before ?? null); }, item(i) { return this.options[i] ?? null; },
}, { str: ["name", "autocomplete"], bool: ["disabled", "required", "multiple"], num: [["size", 0]] });
mixin(g.HTMLSelectElement, formOf); mixin(g.HTMLSelectElement, validity);
tag("HTMLOptionElement", "option", {
    get value() { return this.getAttribute("value") ?? this.text; }, set value(v) { this.setAttribute("value", v); },
    get text() { return this.textContent.trim().replace(/\s+/g, " "); }, set text(v) { this.textContent = v; },
    get label() { return this.getAttribute("label") ?? this.text; }, set label(v) { this.setAttribute("label", v); },
    get index() { return this.closest("select")?.options.indexOf(this) ?? 0; },
    get selected() { return n.selected(this.closest("select")?.$ ?? null, this.$); }, set selected(v) { n.setSelected(this.$, !!v); },
    get defaultSelected() { return this.hasAttribute("selected"); }, set defaultSelected(v) { this.toggleAttribute("selected", !!v); },
    get form() { return this.closest("select")?.form ?? null; },
}, { bool: ["disabled"] });
tag("HTMLOptGroupElement", "optgroup", null, { str: ["label"], bool: ["disabled"] });
tag("HTMLLabelElement", "label", { get control() { return this.htmlFor ? document.getElementById(this.htmlFor) : this.querySelector("input,select,textarea,button"); } }, { str: ["htmlFor"], names: { htmlFor: "for" } });
tag("HTMLFormElement", "form", {
    get elements() { return this.$elements ??= liveQuery(this, "button,input,select,textarea,fieldset,output"); },
    get length() { return this.elements.length; },
    submit() { n.submit(this.$); },
    requestSubmit(by) { if (this.checkValidity() && this.dispatchEvent(new SubmitEvent("submit", { bubbles: true, cancelable: true, submitter: by ?? null }))) this.submit(); },
    reset() { if (!this.dispatchEvent(new Event("reset", { bubbles: true, cancelable: true }))) return; for (const e of this.elements) { if ("defaultChecked" in e && /^(checkbox|radio)$/.test(e.type)) e.checked = e.defaultChecked; else if ("defaultValue" in e) e.value = e.defaultValue; } },
    checkValidity() { return this.elements.every((e) => e.checkValidity?.() ?? true); }, reportValidity() { return this.checkValidity(); },
}, { str: ["action", "method", "target", "name", "enctype"], bool: ["noValidate"] });
tag("HTMLFieldSetElement", "fieldset", formOf, { str: ["name"], bool: ["disabled"] }); tag("HTMLLegendElement", "legend");
tag("HTMLOutputElement", "output", { get value() { return this.textContent; }, set value(v) { this.textContent = v; } }, { str: ["name"] });
tag("HTMLProgressElement", "progress", { get max() { return parseFloat(this.getAttribute("max")) || 1; }, set max(v) { this.setAttribute("max", v); }, get value() { return parseFloat(this.getAttribute("value")) || 0; }, set value(v) { this.setAttribute("value", v); }, get position() { return this.hasAttribute("value") ? this.value / this.max : -1; } });
tag("HTMLMeterElement", "meter", null, { num: [["value", 0], ["min", 0], ["max", 1]] });
const mediaSize = { get width() { return parseInt(this.getAttribute("width"), 10) || Math.round(n.rect(this.$)[2]); }, set width(v) { this.setAttribute("width", v); }, get height() { return parseInt(this.getAttribute("height"), 10) || Math.round(n.rect(this.$)[3]); }, set height(v) { this.setAttribute("height", v); } };
const srcAttr = { get src() { const s = this.getAttribute("src"); if (!s) return ""; try { return new URL(s, location.href).href; } catch { return s; } }, set src(v) { this.setAttribute("src", v); } };
tag("HTMLImageElement", "img", {
    get naturalWidth() { return n.imageSize(this.$)[0]; }, get naturalHeight() { return n.imageSize(this.$)[1]; },
    get complete() { return !this.hasAttribute("src") || n.imageSize(this.$)[0] > 0; }, get currentSrc() { return this.src; },
    decode() { return this.complete ? Promise.resolve() : new Promise((ok, no) => { this.addEventListener("load", () => ok(), { once: true }); this.addEventListener("error", () => no(new DOMException("The image could not be decoded", "EncodingError")), { once: true }); }); },
}, { str: ["alt", "srcset", "sizes", "loading", "decoding", "crossOrigin", "referrerPolicy", "fetchPriority"] });
// The size on the page, or that of the picture when it is not there
mixin(g.HTMLImageElement, { get width() { return this.isConnected ? Math.round(n.rect(this.$)[2]) : parseInt(this.getAttribute("width"), 10) || this.naturalWidth; }, set width(v) { this.setAttribute("width", v); }, get height() { return this.isConnected ? Math.round(n.rect(this.$)[3]) : parseInt(this.getAttribute("height"), 10) || this.naturalHeight; }, set height(v) { this.setAttribute("height", v); } }); mixin(g.HTMLImageElement, srcAttr);
// The engine loads the images of the document. One outside of it loads when the script that set
// its attributes is done, and stays alive until then.
const loading = new Set();
const loadOutside = (img) => {
    if (loading.has(img) || img.isConnected) return;
    loading.add(img);
    queueMicrotask(() => {
        if (img.isConnected) return void loading.delete(img);
        const end = () => { loading.delete(img); img.removeEventListener("load", end); img.removeEventListener("error", end); };
        img.addEventListener("load", end); img.addEventListener("error", end);
        n.loadImage(img.$);
    });
};
g.HTMLImageElement.prototype.setAttribute = function (k, v) { HTMLElement.prototype.setAttribute.call(this, k, v); if (/^(src|srcset|sizes)$/i.test(k)) loadOutside(this); };
g.Image = function (w, h) { const i = document.createElement("img"); if (w !== undefined) i.width = w; if (h !== undefined) i.height = h; return i; };
g.Image.prototype = g.HTMLImageElement.prototype;
const canvasSize = (name, start) => ({ get() { const v = this.getAttribute(name), i = /^\s*\+?\d+/.test(v ?? "") ? parseInt(v, 10) : start; return i; }, set(v) { this.setAttribute(name, Math.max(0, Math.trunc(v) || 0)); }, enumerable: true, configurable: true });
// The pixels of a canvas are about to be read, whatever draws to it
const canvasReady = (el) => { if (!el.$context) el.getContext("2d"); n.canvasFlush(); if (el.$kind) n.webglCopied(el); };
tag("HTMLCanvasElement", "canvas", {
    getContext(kind, options) {
        const version = { "2d": 0, webgl: 1, "experimental-webgl": 1, webgl2: 2 }[kind];
        if (this.$context) return this.$kind === version ? this.$context : null;
        if (version === undefined || (version && !n.hasWebgl())) { n.warnOnce(`canvas.getContext("${kind}") returns null: ${version ? "this app is built without the `webgl` feature of palmor" : "it is not supported"}`); return null; }
        if (!version) { this.$kind = 0; return (this.$context = new g.CanvasRenderingContext2D(this, options)); }
        g.WebGLRenderingContext; const context = n.webglOpen(this, version, options);
        if (typeof context === "string") { n.warnOnce(`canvas.getContext("${kind}") returns null: ${context}`); return null; }
        this.$kind = version; return (this.$context = context);
    },
    // A new size clears the canvas, also if it is the same as before
    setAttribute(name, value) { g.HTMLElement.prototype.setAttribute.call(this, name, value); if (/^(width|height)$/i.test(name)) this.$context?.reset(); },
    toDataURL() { return this.width && this.height ? (canvasReady(this), n.blobUrl("image/png", n.canvasPng(this.$))) : "data:,"; },
    toBlob(f) { const b = this.width && this.height ? (canvasReady(this), new g.Blob([n.canvasPng(this.$)], { type: "image/png" })) : null; setTimeout(() => f(b), 0); },
});
Object.defineProperties(g.HTMLCanvasElement.prototype, { width: canvasSize("width", 300), height: canvasSize("height", 150) });
tag("HTMLIFrameElement", "iframe", { get contentWindow() { return null; }, get contentDocument() { return null; } }, { str: ["name", "srcdoc", "allow"] }); mixin(g.HTMLIFrameElement, srcAttr);
// ---- Sound and video. Rust plays (the `media` feature), this keeps the state ----
class MediaError { constructor(code, message) { this.code = code; this.message = message; } }
Object.assign(MediaError, { MEDIA_ERR_ABORTED: 1, MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 }); g.MediaError = MediaError;
class TimeRanges { constructor(end) { this.$end = end; } get length() { return this.$end > 0 ? 1 : 0; } start() { return 0; } end() { return this.$end; } }
const PLAYS = /^(audio\/(mpeg|mp3|mp4|x-m4a|aac|flac|x-flac|ogg|wav|wave|x-wav|webm)|video\/mp4)\b/i;
// The state of an element that has asked for a file
const media = (el) => el.$media ??= { load: 0, state: 0, network: 0, error: null, paused: true, volume: 1, muted: null, rate: 1, seeking: false, waiting: [], timer: 0, info: null };
const mediaEvent = (el, ...names) => { for (const name of names) el.dispatchEvent(new Event(name)); };
const loadMedia = (el) => {
    const m = media(el), load = ++m.load;
    n.mediaClose?.(el.$); clearInterval(m.timer); m.state = 0; m.error = null; m.info = null; m.last = 0;
    const all = [el.getAttribute("src"), ...el.querySelectorAll("source").filter((s) => !s.type || PLAYS.test(s.type)).map((s) => s.getAttribute("src"))].filter(Boolean);
    const fail = (code, message) => { m.network = 3; m.error = new MediaError(code, message); m.paused = true; const w = m.waiting; m.waiting = []; for (const [, no] of w) no(new DOMException(message, "NotSupportedError")); mediaEvent(el, "error"); console.warn(`<${el.localName}>: ${message}`); };
    if (!all.length) { m.network = 0; return; }
    m.network = 2; m.src = new URL(all[0], location.href).href; setTimeout(() => mediaEvent(el, "loadstart"), 0);
    if (!n.mediaOpen) { setTimeout(() => load === m.load && fail(4, "this app is built without the `media` feature of palmor"), 0); return; }
    fetch(m.src).then((r) => { if (!r.ok) throw new Error(`${r.status} ${r.statusText}`); return r.arrayBuffer(); }).then((data) => {
        if (load !== m.load) return;
        const wrong = n.mediaOpen(el.$, data); if (wrong) return fail(4, wrong);
        m.info = n.mediaInfo(el.$); m.state = 4; m.network = 1; applyMedia(el);
        mediaEvent(el, "durationchange", "loadedmetadata", "loadeddata", "canplay", "canplaythrough");
        if (load === m.load && (!m.paused || el.autoplay)) startMedia(el);
    }, (e) => load === m.load && fail(2, String(e.message ?? e)));
};
const applyMedia = (el) => { const m = media(el); if (!m.info) return; n.mediaSet(el.$, "volume", el.muted ? 0 : m.volume); n.mediaSet(el.$, "loop", el.loop ? 1 : 0); if (m.rate !== 1) n.mediaSet(el.$, "rate", m.rate); if (m.start) { n.mediaSet(el.$, "seek", m.start); m.start = 0; } };
const startMedia = (el) => {
    const m = media(el); if (m.paused) { m.paused = false; mediaEvent(el, "play"); }
    applyMedia(el); n.mediaSet(el.$, "play", 0); mediaEvent(el, "playing"); clearInterval(m.timer);
    m.timer = setInterval(() => { const now = el.currentTime; if (now < m.last && el.loop) mediaEvent(el, "seeking", "seeked"); m.last = now; mediaEvent(el, "timeupdate"); }, 250);
    const w = m.waiting; m.waiting = []; for (const [ok] of w) ok();
};
const mediaChanged = ([id, ended]) => {
    const el = wrap(id), m = el?.$media; if (!m) return;
    if (ended && !m.paused) { m.paused = true; clearInterval(m.timer); mediaEvent(el, "timeupdate", "pause", "ended"); }
};
const mediaFound = (id) => { const el = wrap(id); if (el instanceof HTMLMediaElement && !el.$media?.load && (el.hasAttribute("src") || el.querySelector("source"))) loadMedia(el); };
const HTMLMediaElement = tag("HTMLMediaElement", "", {
    load() { loadMedia(this); }, canPlayType(type) { return n.mediaOpen && PLAYS.test(type) && !/codecs="?(?!avc1|mp4a|mp3|flac|vorbis|1)/i.test(type) ? (/codecs/.test(type) ? "probably" : "maybe") : ""; },
    play() {
        const m = media(this); if (!m.load) loadMedia(this);
        if (m.error) return Promise.reject(new DOMException(m.error.message, "NotSupportedError"));
        if (m.info) { startMedia(this); return Promise.resolve(); }
        if (m.paused) { m.paused = false; mediaEvent(this, "play"); }
        return new Promise((ok, no) => m.waiting.push([ok, no]));
    },
    pause() { const m = media(this); if (m.paused) return; m.paused = true; clearInterval(m.timer); n.mediaSet?.(this.$, "pause", 0); const w = m.waiting; m.waiting = []; for (const [, no] of w) no(new DOMException("The play() request was interrupted by a call to pause().", "AbortError")); mediaEvent(this, "timeupdate", "pause"); },
    get paused() { return this.$media?.paused ?? true; }, get ended() { return !!n.mediaInfo?.(this.$)?.[4]; }, get error() { return this.$media?.error ?? null; }, get seeking() { return false; },
    get duration() { return this.$media?.info?.[1] ?? NaN; }, get currentTime() { return n.mediaInfo?.(this.$)?.[0] ?? this.$media?.start ?? 0; },
    set currentTime(v) { v = +v; if (!Number.isFinite(v)) throw new TypeError("The provided double value is non-finite."); const m = media(this); if (!m.info) { m.start = v; return; } n.mediaSet(this.$, "seek", v); m.last = v; mediaEvent(this, "seeking"); setTimeout(() => mediaEvent(this, "timeupdate", "seeked"), 0); },
    get volume() { return this.$media?.volume ?? 1; }, set volume(v) { v = +v; if (!(v >= 0 && v <= 1)) throw new DOMException(`The volume provided (${v}) is outside the range [0, 1].`, "IndexSizeError"); media(this).volume = v; applyMedia(this); mediaEvent(this, "volumechange"); },
    get muted() { return this.$media?.muted ?? this.hasAttribute("muted"); }, set muted(v) { media(this).muted = !!v; applyMedia(this); mediaEvent(this, "volumechange"); },
    get playbackRate() { return this.$media?.rate ?? 1; }, set playbackRate(v) { media(this).rate = +v || 1; if (this.$media.info) n.mediaSet(this.$, "rate", this.$media.rate); mediaEvent(this, "ratechange"); },
    get readyState() { return this.$media?.state ?? 0; }, get networkState() { return this.$media?.network ?? 0; }, get currentSrc() { return this.$media?.src ?? ""; },
    get buffered() { return new TimeRanges(this.duration || 0); }, get seekable() { return new TimeRanges(this.duration || 0); }, get played() { return new TimeRanges(this.currentTime); },
    setAttribute(name, value) { g.HTMLElement.prototype.setAttribute.call(this, name, value); if (/^src$/i.test(name)) loadMedia(this); else if (/^loop$/i.test(name)) applyMedia(this); },
}, { bool: ["autoplay", "loop", "controls"], str: ["preload", "crossOrigin"] });
Object.assign(HTMLMediaElement, { HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4 }); mixin(HTMLMediaElement, srcAttr);
g.HTMLVideoElement = TAGS.video = class HTMLVideoElement extends HTMLMediaElement { get videoWidth() { return this.$media?.info?.[2] ?? 0; } get videoHeight() { return this.$media?.info?.[3] ?? 0; } get poster() { return this.getAttribute("poster") ?? ""; } set poster(v) { this.setAttribute("poster", v); } };
g.HTMLAudioElement = TAGS.audio = class HTMLAudioElement extends HTMLMediaElement {}; mixin(g.HTMLVideoElement, mediaSize);
g.Audio = function (src) { const a = document.createElement("audio"); a.preload = "auto"; if (src !== undefined) a.src = src; return a; }; g.Audio.prototype = g.HTMLAudioElement.prototype;
tag("HTMLSourceElement", "source", null, { str: ["src", "srcset", "type", "media", "sizes"] }); tag("HTMLPictureElement", "picture");
tag("HTMLTableElement", "table", { get rows() { return this.$rows ??= liveQuery(this, "tr"); }, get tBodies() { return this.children.filter((c) => c.localName === "tbody"); }, get tHead() { return this.children.find((c) => c.localName === "thead") ?? null; }, insertRow(i = -1) { const b = this.tBodies.at(-1) ?? this.appendChild(document.createElement("tbody")); return b.insertRow(i); } });
tag("HTMLTableSectionElement", "tbody thead tfoot", { get rows() { return this.children; }, insertRow(i = -1) { return this.insertBefore(document.createElement("tr"), this.children[i] ?? null); }, deleteRow(i) { this.children.at(i)?.remove(); } });
tag("HTMLTableRowElement", "tr", { get cells() { return this.children; }, get rowIndex() { return this.closest("table")?.rows.indexOf(this) ?? -1; }, insertCell(i = -1) { return this.insertBefore(document.createElement("td"), this.children[i] ?? null); } });
tag("HTMLTableCellElement", "td th", { get cellIndex() { return this.parentNode?.children.indexOf(this) ?? -1; } }, { num: [["colSpan", 1], ["rowSpan", 1]] }); tag("HTMLTableColElement", "col colgroup"); tag("HTMLTableCaptionElement", "caption");
const sheetOf = { get sheet() { return cssom().sheetForNode(this); } };
tag("HTMLStyleElement", "style", sheetOf, { str: ["media", "type"] }); tag("HTMLLinkElement", "link", null, { str: ["rel", "media", "type", "as", "crossOrigin"], bool: ["disabled"] }); mixin(g.HTMLLinkElement, urlParts); mixin(g.HTMLLinkElement, sheetOf);
tag("HTMLScriptElement", "script", { get text() { return this.textContent; }, set text(v) { this.textContent = v; } }, { str: ["type", "charset"], bool: ["async", "defer", "noModule"] }); mixin(g.HTMLScriptElement, srcAttr);
tag("HTMLMetaElement", "meta", null, { str: ["name", "content", "httpEquiv"], names: { httpEquiv: "http-equiv" } }); tag("HTMLBaseElement", "base", null, { str: ["href", "target"] });
tag("HTMLTemplateElement", "template", {
    // The two keep each other alive: neither is a child of the other, so the tree does not
    get content() { if (!this.$tc) { this.$tc = wrap(n.template(this.$)); this.$tc.$owner = this; } return this.$tc; },
    get innerHTML() { return n.html(n.template(this.$)); }, set innerHTML(v) { const c = this.content; clearChildren(c); n.setHtml(this.$, String(v)); const ids = n.children(this.$); for (const id of ids) n.remove(id); n.insert(c.$, ids, -1); } });
tag("HTMLSlotElement", "slot", { assignedNodes() { return []; }, assignedElements() { return []; } }, { str: ["name"] });
tag("HTMLDetailsElement", "details", null, { bool: ["open"], str: ["name"] });
const modals = [];
tag("HTMLDialogElement", "dialog", {
    get returnValue() { return this.$rv ?? ""; }, set returnValue(v) { this.$rv = String(v); },
    show() { listen("submit"); this.setAttribute("open", ""); },
    showModal() {
        if (this.hasAttribute("open")) throw new DOMException("The dialog is already open", "InvalidStateError");
        if (!this.isConnected) throw new DOMException("The dialog is not in a document", "InvalidStateError");
        listen("keydown"); listen("submit");
        this.$before = document.activeElement;
        this.setAttribute("open", ""); modals.push(this); n.setModal(this.$, true);
        const f = this.querySelector("[autofocus]") ?? this.querySelector("button:enabled,input:enabled,select:enabled,textarea:enabled,a[href],[tabindex]"); f ? f.focus() : this.$before?.blur?.();
    },
    close(v) {
        if (!this.hasAttribute("open")) return;
        this.removeAttribute("open");
        const at = modals.indexOf(this);
        if (at >= 0) { modals.splice(at, 1); n.setModal(this.$, false); const f = this.$before; this.$before = null; if (f?.isConnected && f !== document.body) f.focus({ preventScroll: true }); }
        if (v !== undefined) this.returnValue = v;
        queueMicrotask(() => this.dispatchEvent(new Event("close")));
    },
    requestClose(v) { if (this.hasAttribute("open") && this.dispatchEvent(new Event("cancel", { cancelable: true }))) this.close(v); },
}, { bool: ["open"] });

// What the browser does itself after an event that nobody prevented
const defaultAction = (e, target) => {
    // A popover above the dialog is closed first, by the engine
    if (e.type === "keydown" && e.key === "Escape") document.querySelector('[popover]:popover-open:not([popover="manual" i])') || modals.findLast((d) => d.isConnected && d.hasAttribute("open"))?.requestClose();
    else if (e.type === "submit") {
        const form = wrap(target), method = e.submitter?.getAttribute("formmethod") ?? form?.getAttribute("method");
        if (method?.toLowerCase() === "dialog") form.closest("dialog")?.close(e.submitter?.getAttribute("value") ?? undefined);
    }
};
const toggleEvent = (type, on, cancelable = false) => new ToggleEvent(type, { oldState: on ? "closed" : "open", newState: on ? "open" : "closed", cancelable });
const popover = (el, on) => {
    if (!el.hasAttribute("popover")) throw new DOMException("The element is not a popover", "NotSupportedError");
    if (el.matches(":popover-open") === on) return;
    if (!el.dispatchEvent(toggleEvent("beforetoggle", on, on)) && on) return;
    // The engine sends `toggle`
    n.setPopover(el.$, on);
};
mixin(HTMLElement, { showPopover() { popover(this, true); }, hidePopover() { popover(this, false); }, togglePopover(force) { const on = force ?? !this.matches(":popover-open"); popover(this, on); return on; } });

class SVGElement extends Element { get ownerSVGElement() { return this.parentNode?.closest?.("svg") ?? null; } get className() { return { baseVal: this.getAttribute("class") ?? "", animVal: this.getAttribute("class") ?? "" }; } set className(v) { this.setAttribute("class", v); } }
mixin(SVGElement, htmlOrSvg);
defineHandlers(SVGElement.prototype, HANDLERS);
class SVGGraphicsElement extends SVGElement {
  getBBox() { const [x, y, width, height] = n.svgBox(this.$); return new DOMRect(x, y, width, height); }
  getScreenCTM() { return new DOMMatrix(n.svgMatrix(this.$)); }
  getCTM() { const root = outerSvg(this); const r = n.rect(root.$); return new DOMMatrix([1, 0, 0, 1, -r[0], -r[1]]).multiply(this.getScreenCTM()); }
}
const outerSvg = (el) => { let svg = el; for (let up = el; up; up = up.ownerSVGElement) svg = up; return svg; };
class SVGSVGElement extends SVGGraphicsElement {}
class SVGGeometryElement extends SVGGraphicsElement { getTotalLength() { return n.pathLength(this.$); } getPointAtLength(d) { const [x, y] = n.pathPoint(this.$, Number(d)); return { x, y }; } }
class SVGPathElement extends SVGGeometryElement {}
Object.assign(g, { SVGElement, SVGGraphicsElement, SVGSVGElement, SVGGeometryElement, SVGPathElement });
const svgClass = (name) => (name === "svg" ? SVGSVGElement : name === "path" ? SVGPathElement : /^(rect|circle|ellipse|line|polyline|polygon)$/.test(name) ? SVGGeometryElement : /^(g|text|use|image|tspan)$/.test(name) ? SVGGraphicsElement : SVGElement);

// ---- Custom elements ------------------------------------------------------------------
const definitions = new Map(); // constructor -> definition
const byName = new Map();
let customCount = 0, upgrading = null;
const customElementClass = (name) => (customCount && name.includes("-") && byName.has(name) ? HTMLElement : undefined);
const callReaction = (el, name, ...args) => { try { el[name]?.(...args); } catch (e) { reportError(e); } };
const attributeReaction = (el, k, old, v) => { if (el.$def.observed.has(k)) callReaction(el, "attributeChangedCallback", k, old, v, null); };
const upgrade = (el) => {
    if (el.$def) return;
    const def = byName.get(el.localName);
    if (!def) return;
    Object.setPrototypeOf(el, def.ctor.prototype);
    el.$def = def;
    upgrading = el;
    try { new def.ctor(); } catch (e) { reportError(e); } finally { upgrading = null; }
    for (const k of el.getAttributeNames()) attributeReaction(el, k, null, el.getAttribute(k));
};
// Upgrade custom elements under `root` and run connectedCallback for connected ones
const upgradeTree = (root) => {
    const connected = n.connected(root);
    const ids = n.customIn(root);
    for (const id of ids) {
        const el = wrap(id);
        upgrade(el);
        if (connected && el.$def) callReaction(el, "connectedCallback");
    }
};
g.customElements = {
    define(name, ctor) {
        if (!/^[a-z][^A-Z\s]*-[^A-Z\s]*$/.test(name)) throw new DOMException(`"${name}" is not a valid custom element name`, "SyntaxError");
        if (byName.has(name) || definitions.has(ctor)) throw new DOMException(`"${name}" has already been defined`, "NotSupportedError");
        const def = { name, ctor, observed: new Set(ctor.observedAttributes ?? []) };
        definitions.set(ctor, def); byName.set(name, def); customCount++;
        for (const id of n.queryAll(document.$, name)) { const el = wrap(id); upgrade(el); callReaction(el, "connectedCallback"); }
        waiting.get(name)?.forEach((f) => f(ctor)); waiting.delete(name);
    },
    get(name) { return byName.get(name)?.ctor; },
    getName(ctor) { return definitions.get(ctor)?.name ?? null; },
    whenDefined(name) { return byName.has(name) ? Promise.resolve(byName.get(name).ctor) : new Promise((r) => waiting.set(name, [...(waiting.get(name) ?? []), r])); },
    upgrade(root) { upgradeTree(root.$); },
};
const waiting = new Map();

// Children were created by the HTML parser: hook up what the parser cannot
const parsed = (parent, ids) => {
    for (const id of ids) {
        for (const [el, type, code] of n.inlineHandlers(id)) compileHandler(wrap(el), type, code);
        if (customCount) upgradeTree(id);
    }
    if (observers.size) record("childList", parent, { addedNodes: ids.map(wrap) });
};
// <script> elements created and inserted by scripts run; ones made by innerHTML do not
const runInsertedScripts = (id) => {
    const w = peek(id);
    if (w?.localName === "script" && w.$made && !w.$ran) { w.$ran = true; n.runScript(id); }
};

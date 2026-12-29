// A tiny DOM stub in plain JS, so UI libraries run the same code in every engine
// and only the engine itself is measured.
class Node {
  constructor(type, name) { this.nodeType = type; this.nodeName = name; this.childNodes = []; this.parentNode = null; this.ownerDocument = null; }
  get firstChild() { return this.childNodes[0] || null; }
  get lastChild() { return this.childNodes[this.childNodes.length - 1] || null; }
  get nextSibling() { const p = this.parentNode; return p ? p.childNodes[p.childNodes.indexOf(this) + 1] || null : null; }
  insertBefore(c, ref) { c.remove(); const i = ref ? this.childNodes.indexOf(ref) : -1; if (i < 0) this.childNodes.push(c); else this.childNodes.splice(i, 0, c); c.parentNode = this; return c; }
  appendChild(c) { return this.insertBefore(c, null); }
  removeChild(c) { const i = this.childNodes.indexOf(c); if (i >= 0) this.childNodes.splice(i, 1); c.parentNode = null; return c; }
  remove() { if (this.parentNode) this.parentNode.removeChild(this); }
  contains(n) { while (n) { if (n === this) return true; n = n.parentNode; } return false; }
  addEventListener() {} removeEventListener() {} dispatchEvent() { return true; }
}
class Element extends Node {
  constructor(name) { super(1, name.toUpperCase()); this.localName = name; this.namespaceURI = "http://www.w3.org/1999/xhtml"; this.attributes = {}; this.style = {}; this.tagName = this.nodeName; }
  setAttribute(k, v) { this.attributes[k] = String(v); } getAttribute(k) { return this.attributes[k] ?? null; } removeAttribute(k) { delete this.attributes[k]; } hasAttribute(k) { return k in this.attributes; }
  set textContent(v) { this.childNodes = v === "" ? [] : [Object.assign(new Node(3, "#text"), { data: String(v), parentNode: this })]; }
  get textContent() { return this.childNodes.map((c) => c.nodeType === 3 ? c.data ?? c.nodeValue : c.textContent).join(""); }
}
const document = new Node(9, "#document");
document.createElement = (n) => Object.assign(new Element(n), { ownerDocument: document });
document.createElementNS = (ns, n) => document.createElement(n);
document.createTextNode = (d) => Object.assign(new Node(3, "#text"), { data: d, nodeValue: d, ownerDocument: document });
document.createComment = (d) => Object.assign(new Node(8, "#comment"), { data: d });
document.documentElement = document.appendChild(document.createElement("html"));
document.body = document.documentElement.appendChild(document.createElement("body"));
document.activeElement = document.body;
document.defaultView = globalThis;
globalThis.window ??= globalThis; globalThis.document = document; globalThis.Node = Node; globalThis.Element = Element; globalThis.HTMLElement = Element; globalThis.HTMLIFrameElement = class {};
globalThis.addEventListener ??= () => {}; globalThis.removeEventListener ??= () => {};
if (!("navigator" in globalThis)) globalThis.navigator = { userAgent: "x", platform: "x" };
globalThis.console ??= { log() {}, error() {}, warn() {} };
// Schedulers drain synchronously: the harness calls __drain()
const q = [];
globalThis.setTimeout = (f) => (q.push(f), q.length); globalThis.clearTimeout = () => {};
globalThis.queueMicrotask ??= (f) => Promise.resolve().then(f);
delete globalThis.setImmediate; globalThis.MessageChannel = class { constructor() { this.port1 = { onmessage: null }; this.port2 = { postMessage: () => q.push(() => this.port1.onmessage({})) }; } };
globalThis.performance ??= { now: () => Date.now() };
globalThis.__drain = () => { while (q.length) q.shift()(); };

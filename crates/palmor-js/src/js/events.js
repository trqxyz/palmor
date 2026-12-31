// Events and EventTarget. `n` is the table of native functions, `g` the global object.
// Listener storage lives on the target itself: target.$l = Map<type, Listener[]>.

const known = new Set();
// Tell Rust which event types have listeners, so that it can skip everything else
const listen = (type) => { if (!known.has(type)) { known.add(type); n.listen(type); } };

class Event {
    constructor(type, init) {
        this.type = String(type);
        this.bubbles = !!init?.bubbles;
        this.cancelable = !!init?.cancelable;
        this.composed = !!init?.composed;
        this.timeStamp = performance.now();
        this.isTrusted = false;
        this.eventPhase = 0;
        this.currentTarget = null;
        this.$t = null;
        this.$f = 0; // 1 prevented, 2 stopped, 4 stopped immediately, 8 passive listener
        this.$path = null;
    }
    // Resolved lazily: most native events never read their target's wrapper
    get target() { return typeof this.$t === "number" ? (this.$t = wrap(this.$t)) : this.$t; }
    get srcElement() { return this.target; }
    get defaultPrevented() { return (this.$f & 1) !== 0; }
    get returnValue() { return !this.defaultPrevented; }
    set returnValue(v) { if (!v) this.preventDefault(); }
    get cancelBubble() { return (this.$f & 2) !== 0; }
    set cancelBubble(v) { if (v) this.$f |= 2; }
    preventDefault() { if (this.cancelable && !(this.$f & 8)) this.$f |= 1; }
    stopPropagation() { this.$f |= 2; }
    stopImmediatePropagation() { this.$f |= 6; }
    composedPath() { return (this.$path || []).map((t) => (typeof t === "number" ? wrap(t) : t)); }
    initEvent(type, bubbles, cancelable) { this.type = String(type); this.bubbles = !!bubbles; this.cancelable = !!cancelable; }
}
Object.assign(Event, { NONE: 0, CAPTURING_PHASE: 1, AT_TARGET: 2, BUBBLING_PHASE: 3 });
Object.assign(Event.prototype, { NONE: 0, CAPTURING_PHASE: 1, AT_TARGET: 2, BUBBLING_PHASE: 3 });

// Declare an Event subclass whose init dictionary members have the given defaults
const eventClass = (name, Base, defaults) => {
    const keys = Object.keys(defaults);
    const Cls = { [name]: class extends Base {
        constructor(type, init) {
            super(type, init);
            for (const k of keys) { const v = init?.[k]; this[k] = v === undefined ? defaults[k] : v; }
        }
    } }[name];
    g[name] = Cls;
    return Cls;
};
g.Event = Event;
const CustomEvent = eventClass("CustomEvent", Event, { detail: null });
CustomEvent.prototype.initCustomEvent = function (t, b, c, d) { this.initEvent(t, b, c); this.detail = d; };
const UIEvent = eventClass("UIEvent", Event, { view: null, detail: 0 });
const MODS = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
const MouseEvent = eventClass("MouseEvent", UIEvent, {
    screenX: 0, screenY: 0, clientX: 0, clientY: 0, movementX: 0, movementY: 0,
    button: 0, buttons: 0, relatedTarget: null, ...MODS,
});
const modifierState = function (key) {
    return !!this[{ Control: "ctrlKey", Shift: "shiftKey", Alt: "altKey", Meta: "metaKey" }[key]];
};
MouseEvent.prototype.getModifierState = modifierState;
for (const [k, f] of Object.entries({
    x: (e) => e.clientX, y: (e) => e.clientY,
    pageX: (e) => e.$px ?? e.clientX + g.scrollX, pageY: (e) => e.$py ?? e.clientY + g.scrollY,
    offsetX: (e) => e.$ox ?? e.clientX - (e.target?.getBoundingClientRect?.().left ?? 0),
    offsetY: (e) => e.$oy ?? e.clientY - (e.target?.getBoundingClientRect?.().top ?? 0),
    which: (e) => e.button + 1,
})) Object.defineProperty(MouseEvent.prototype, k, { get() { return f(this); }, configurable: true });
const PointerEvent = eventClass("PointerEvent", MouseEvent, {
    pointerId: 0, width: 1, height: 1, pressure: 0, tangentialPressure: 0, tiltX: 0, tiltY: 0,
    twist: 0, pointerType: "", isPrimary: false,
});
PointerEvent.prototype.getCoalescedEvents = function () { return [this]; };
PointerEvent.prototype.getPredictedEvents = () => [];
const WheelEvent = eventClass("WheelEvent", MouseEvent, { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 });
Object.assign(WheelEvent, { DOM_DELTA_PIXEL: 0, DOM_DELTA_LINE: 1, DOM_DELTA_PAGE: 2 });
const KeyboardEvent = eventClass("KeyboardEvent", UIEvent, {
    key: "", code: "", location: 0, repeat: false, isComposing: false, charCode: 0, keyCode: 0, ...MODS,
});
KeyboardEvent.prototype.getModifierState = modifierState;
Object.defineProperty(KeyboardEvent.prototype, "which", { get() { return this.keyCode; }, configurable: true });
const FocusEvent = eventClass("FocusEvent", UIEvent, { relatedTarget: null });
const InputEvent = eventClass("InputEvent", UIEvent, { data: null, inputType: "", isComposing: false, dataTransfer: null });
InputEvent.prototype.getTargetRanges = () => [];
const CompositionEvent = eventClass("CompositionEvent", UIEvent, { data: "" });
const TouchEvent = eventClass("TouchEvent", UIEvent, { touches: [], targetTouches: [], changedTouches: [], ...MODS });
const DragEvent = eventClass("DragEvent", MouseEvent, { dataTransfer: null });
const ClipboardEvent = eventClass("ClipboardEvent", Event, { clipboardData: null });
const AnimationEvent = eventClass("AnimationEvent", Event, { animationName: "", elapsedTime: 0, pseudoElement: "" });
const ToggleEvent = eventClass("ToggleEvent", Event, { oldState: "", newState: "" });
const TransitionEvent = eventClass("TransitionEvent", Event, { propertyName: "", elapsedTime: 0, pseudoElement: "" });
const SubmitEvent = eventClass("SubmitEvent", Event, { submitter: null });
const ErrorEvent = eventClass("ErrorEvent", Event, { message: "", filename: "", lineno: 0, colno: 0, error: null });
const MessageEvent = eventClass("MessageEvent", Event, { data: null, origin: "", lastEventId: "", source: null, ports: [] });
eventClass("PromiseRejectionEvent", Event, { promise: null, reason: undefined });
eventClass("StorageEvent", Event, { key: null, oldValue: null, newValue: null, url: "", storageArea: null });
eventClass("HashChangeEvent", Event, { oldURL: "", newURL: "" });
eventClass("PopStateEvent", Event, { state: null });
eventClass("ProgressEvent", Event, { lengthComputable: false, loaded: 0, total: 0 });
const MediaQueryListEvent = eventClass("MediaQueryListEvent", Event, { media: "", matches: false });

const invokeListener = (cb, target, event) => {
    try {
        if (typeof cb === "function") cb.call(target, event);
        else if (typeof cb.handleEvent === "function") cb.handleEvent(event);
    } catch (error) { reportError(error); }
};

// An `on<type>` handler: returning false cancels the event
const invokeHandler = (cb, target, event) => {
    try {
        const r = event.type === "error" && target === g
            ? cb.call(target, event.message, event.filename, event.lineno, event.colno, event.error)
            : cb.call(target, event);
        if (r === (event.type === "error" && target === g)) event.preventDefault();
    } catch (error) { reportError(error); }
};

// Run the listeners of one target for one phase. Returns whether any ran.
const runListeners = (target, event, capture) => {
    let ran = false;
    const list = target.$l?.get(event.type);
    if (list) {
        for (const l of list.slice()) {
            if (l.removed || l.capture !== capture) continue;
            if (l.once) removeListener(target, event.type, l);
            event.currentTarget = target;
            if (l.passive) event.$f |= 8;
            if (l.handler) invokeHandler(l.cb, target, event); else invokeListener(l.cb, target, event);
            event.$f &= ~8;
            ran = true;
            if (event.$f & 4) return ran;
        }
    }
    return ran;
};
const removeListener = (target, type, l) => {
    const list = target.$l?.get(type);
    const i = list ? list.indexOf(l) : -1;
    if (i >= 0) { l.removed = true; list.splice(i, 1); }
};

// Dispatch along `path` (target first). Entries are targets or ids of nodes; an id
// without a wrapper cannot have listeners, so it is skipped without creating one.
const dispatchPath = (event, path) => {
    event.$path = path;
    let ran = false;
    const at = (i) => (typeof path[i] === "number" ? peek(path[i]) : path[i]);
    const has = (t) => t && t.$l !== undefined;
    const saved = g.event;
    g.event = event;
    for (let i = path.length - 1; i >= 0 && !(event.$f & 2); i--) {
        const t = at(i);
        if (!has(t)) continue;
        event.eventPhase = i ? 1 : 2;
        ran = runListeners(t, event, true) || ran;
    }
    const last = event.bubbles ? path.length : 1;
    for (let i = 0; i < last && !(event.$f & 2); i++) {
        const t = at(i);
        if (!has(t)) continue;
        event.eventPhase = i ? 3 : 2;
        ran = runListeners(t, event, false) || ran;
    }
    event.eventPhase = 0;
    event.currentTarget = null;
    g.event = saved;
    return ran;
};

class EventTarget {
    addEventListener(type, cb, options) {
        if (cb == null) return;
        type = String(type);
        const o = typeof options === "object" && options !== null ? options : { capture: options };
        const capture = !!o.capture;
        if (o.signal?.aborted) return;
        const target = this ?? g; // a bare call in a module
        const map = (target.$l ??= new Map());
        let list = map.get(type);
        if (!list) map.set(type, (list = []));
        if (list.some((l) => !l.handler && l.cb === cb && l.capture === capture)) return;
        const l = { cb, capture, once: !!o.once, passive: !!o.passive, removed: false };
        list.push(l);
        o.signal?.addEventListener("abort", () => removeListener(target, type, l), { once: true });
        listen(type);
    }
    removeEventListener(type, cb, options) {
        const capture = typeof options === "object" && options !== null ? !!options.capture : !!options;
        const l = (this ?? g).$l?.get(String(type))?.find((l) => !l.handler && l.cb === cb && l.capture === capture);
        if (l) removeListener(this ?? g, String(type), l);
    }
    dispatchEvent(event) {
        if (!(event instanceof Event)) throw new TypeError("dispatchEvent: argument is not an Event");
        const target = this ?? g;
        event.$t = target;
        event.$f &= 1;
        dispatchPath(event, target.$path ? target.$path() : [target]);
        return !event.defaultPrevented;
    }
}
g.EventTarget = EventTarget;

// A handler is one listener that keeps its place in the order while it is replaced
const handlerOf = (t, type) => t.$l?.get(type)?.find((l) => l.handler);
const setHandler = (t, type, v) => {
    const old = handlerOf(t, type);
    if (typeof v !== "function") { if (old) removeListener(t, type, old); return; }
    if (old) { old.cb = v; return; }
    const map = (t.$l ??= new Map());
    if (!map.has(type)) map.set(type, []);
    map.get(type).push({ cb: v, handler: true, capture: false, once: false, passive: false, removed: false });
    listen(type);
};

// Define `on<type>` IDL attributes
const defineHandlers = (proto, types, forward) => {
    for (const type of types) {
        Object.defineProperty(proto, "on" + type, {
            get() { return handlerOf(forward ? forward(this) : this ?? g, type)?.cb ?? null; },
            set(v) { setHandler(forward ? forward(this) : this ?? g, type, v); },
            configurable: true, enumerable: true,
        });
    }
};

class AbortSignal extends EventTarget {
    constructor() { super(); this.aborted = false; this.reason = undefined; }
    throwIfAborted() { if (this.aborted) throw this.reason; }
    static abort(reason) { const c = new AbortController(); c.abort(reason); return c.signal; }
    static timeout(ms) { const c = new AbortController(); setTimeout(() => c.abort(new DOMException("The operation timed out.", "TimeoutError")), ms); return c.signal; }
    static any(signals) {
        const c = new AbortController();
        for (const s of signals) { if (s.aborted) { c.abort(s.reason); break; } s.addEventListener("abort", () => c.abort(s.reason), { once: true }); }
        return c.signal;
    }
}
defineHandlers(AbortSignal.prototype, ["abort"]);
class AbortController {
    constructor() { this.signal = new AbortSignal(); }
    abort(reason) {
        const s = this.signal;
        if (s.aborted) return;
        s.aborted = true;
        s.reason = reason === undefined ? new DOMException("The operation was aborted.", "AbortError") : reason;
        s.dispatchEvent(new Event("abort"));
    }
}
Object.assign(g, { AbortSignal, AbortController });

const DOM_ERRORS = { IndexSizeError: 1, HierarchyRequestError: 3, InvalidCharacterError: 5, NotFoundError: 8, NotSupportedError: 9, InvalidStateError: 11, SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14, SecurityError: 18, NetworkError: 19, AbortError: 20, QuotaExceededError: 22, TimeoutError: 23, DataCloneError: 25 };
class DOMException extends Error {
    #name;
    constructor(message = "", name = "Error") { super(message); this.#name = String(name); }
    get name() { return this.#name; }
    get code() { return DOM_ERRORS[this.#name] ?? 0; }
}
g.DOMException = DOMException;

let reporting = false;
const reportError = (error) => {
    n.report(error instanceof Error ? `${error.name}: ${error.message}\n${error.stack ?? ""}`.trimEnd() : `Uncaught ${String(error)}`);
    if (reporting) return;
    reporting = true;
    try {
        const e = new ErrorEvent("error", { cancelable: true, message: `Uncaught ${error instanceof Error ? `${error.name}: ${error.message}` : error}`, error });
        e.$t = g;
        dispatchPath(e, [g]);
    } finally { reporting = false; }
};
g.reportError = reportError;

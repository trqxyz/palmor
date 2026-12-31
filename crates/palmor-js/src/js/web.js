// Parts of the web platform that few pages use, loaded with the first use: `element.animate`, XMLHttpRequest
(function () {
    const n = globalThis.__blitz_web, { EventTarget, ProgressEvent, Event, defineHandlers } = n.webParts;

    // ---- Animations from scripts: a rule @keyframes and the property `animation` of the element ----

    const kebab = (p) => p === "cssFloat" ? "float" : p === "cssOffset" ? "offset" : p.startsWith("--") ? p : p.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase()), OWN = /^(offset|easing|composite|computedOffset)$/;
    // [{ offset, easing, values: { property: value } }], from either way of writing them
    const keyframes = (input) => {
        if (input == null) return [];
        let list;
        if (typeof input[Symbol.iterator] === "function") list = [...input].map((k) => ({ offset: k.offset ?? null, easing: k.easing, values: Object.fromEntries(Object.entries(k).filter(([p, v]) => !OWN.test(p) && v != null).map(([p, v]) => [kebab(p), String(v)])) }));
        else {
            const at = new Map(), all = (v) => (Array.isArray(v) ? v : [v]), offsets = input.offset === undefined ? [] : all(input.offset), easings = input.easing === undefined ? [] : all(input.easing);
            for (const [p, v] of Object.entries(input)) { if (OWN.test(p)) continue; const values = all(v); values.forEach((value, i) => { if (value == null) return; const o = offsets[i] ?? (values.length === 1 ? 1 : i / (values.length - 1)); if (!at.has(o)) at.set(o, { offset: o, easing: easings.length ? easings[i % easings.length] : undefined, values: {} }); at.get(o).values[kebab(p)] = String(value); }); }
            list = [...at.values()].sort((a, b) => a.offset - b.offset);
        }
        if (!list.length) return list;
        if (list.at(-1).offset === null) list.at(-1).offset = 1;
        if (list.length > 1 && list[0].offset === null) list[0].offset = 0;
        for (let i = 0; i < list.length; i++) if (list[i].offset === null) { let j = i; while (list[j].offset === null) j++; const from = list[i - 1].offset, step = (list[j].offset - from) / (j - i + 1); for (let k = i; k < j; k++) list[k].offset = from + step * (k - i + 1); }
        return list;
    };
    class KeyframeEffect {
        constructor(target, frames, o) { this.target = target; this.$k = keyframes(frames); this.$t = { delay: 0, endDelay: 0, fill: "auto", iterationStart: 0, iterations: 1, duration: "auto", direction: "normal", easing: "linear", ...(typeof o === "object" ? o : { duration: o ?? "auto" }) }; this.pseudoElement = o?.pseudoElement ?? null; this.composite = "replace"; }
        get $once() { return Number(this.$t.duration) || 0; }
        getTiming() { return { ...this.$t }; }
        getComputedTiming() { const t = this.$t, now = this.$a?.currentTime ?? null, active = this.$once * t.iterations, p = now === null ? null : Math.min(Math.max(now - t.delay, 0), active) / (this.$once || 1); return { ...t, duration: this.$once, fill: t.fill === "auto" ? "none" : t.fill, activeDuration: active, endTime: t.delay + active + t.endDelay, localTime: now, currentIteration: p === null ? null : Math.min(Math.floor(p), t.iterations - 1), progress: p === null ? null : p >= t.iterations ? 1 : p % 1 }; }
        updateTiming(o = {}) { Object.assign(this.$t, o); this.$a?.$apply(); }
        getKeyframes() { return this.$k.map((k) => ({ offset: k.offset, computedOffset: k.offset, easing: k.easing ?? "linear", composite: "auto", ...k.values })); }
        setKeyframes(k) { this.$k = keyframes(k); this.$a?.$apply(); }
    }
    let seq = 0;
    const running = new Set(), LISTS = ["name", "duration", "timing-function", "delay", "iteration-count", "direction", "fill-mode", "play-state"];
    // All animations of an element go into its one `animation`, after those of its style sheets
    const show = (el) => {
        const mine = [...running].filter((a) => a.effect.target === el && a.$css);
        for (const p of LISTS) el.style.removeProperty(`animation-${p}`);
        if (!mine.length) return;
        const cs = getComputedStyle(el), own = cs.animationName !== "none";
        const lists = LISTS.map((p, i) => [...(own ? [cs.getPropertyValue(`animation-${p}`)] : []), ...mine.map((a) => a.$css[i])].join(", "));
        LISTS.forEach((p, i) => el.style.setProperty(`animation-${p}`, lists[i]));
    };
    class Animation extends EventTarget {
        #start = null; #held = 0; #rate = 1; #state = "idle"; #timer = 0; #style = null; #ok; #no;
        constructor(effect = null) { super(); this.effect = effect; if (effect) effect.$a = this; this.id = ""; this.timeline = document.timeline ?? null; this.replaceState = "active"; this.pending = false; this.#promise(); this.ready = Promise.resolve(this); }
        #promise() { this.finished = new Promise((ok, no) => { this.#ok = ok; this.#no = no; }); this.finished.catch(() => {}); }
        get #end() { const t = this.effect?.$t; return t ? Math.max(0, t.delay + this.effect.$once * t.iterations + t.endDelay) : 0; }
        get playState() { return this.#state; }
        get startTime() { return this.#state === "running" || this.#state === "finished" ? this.#start - this.#held / (this.#rate || 1) * (this.#state === "running") : null; }
        // Also starts it, or stops it with `null`
        set startTime(v) {
            if (v === null) { if (this.#state !== "idle") this.pause(); return; }
            if (this.#state === "finished") this.#promise(); this.#start = Number(v); this.#held = 0; this.#state = "running"; this.$apply();
        }
        get currentTime() { return this.#state === "idle" ? null : this.#state === "running" ? Math.min((performance.now() - this.#start) * this.#rate + this.#held, this.#rate < 0 ? Infinity : this.#end) : this.#held; }
        set currentTime(v) { if (v === null) return; this.#held = Number(v); this.#start = performance.now(); if (this.#state === "idle") this.#state = "paused"; if (this.#state === "finished" && this.#held < this.#end) { this.#state = "running"; this.#promise(); } this.$apply(); }
        get playbackRate() { return this.#rate; } set playbackRate(v) { const now = this.currentTime; this.#rate = Number(v); if (now !== null) this.currentTime = now; }
        updatePlaybackRate(v) { this.playbackRate = v; }
        // Give the state to the style sheet. A new name starts the animation again from `currentTime`
        $apply() {
            clearTimeout(this.#timer); const e = this.effect; if (!e?.target || this.#state === "idle") return;
            const t = e.$t, now = this.currentTime, back = this.#rate < 0, speed = Math.abs(this.#rate) || 1, name = `palmor-animate-${++seq}`;
            this.#style?.remove(); this.#style = document.createElement("style");
            this.#style.textContent = `@keyframes ${name}{${e.$k.map((k) => `${k.offset * 100}%{${Object.entries(k.values).map(([p, v]) => `${p}:${v};`).join("")}${k.easing ? `animation-timing-function:${k.easing};` : ""}}`).join("")}}`;
            document.head.appendChild(this.#style);
            const turn = { normal: "reverse", reverse: "normal", alternate: "alternate-reverse", "alternate-reverse": "alternate" }, passed = back ? this.#end - now : now;
            // The end stays until the timer takes the animation away, or there would be a frame without it
            this.$css = [name, `${Math.max(e.$once, 0.01) / speed}ms`, e.$k.some((k) => k.easing) || t.easing === "linear" ? "linear" : t.easing, `${(t.delay - passed) / speed}ms`, t.iterations === Infinity ? "infinite" : String(t.iterations), back ? turn[t.direction] : t.direction, /^(backwards|both)$/.test(t.fill) ? "both" : "forwards", this.#state === "paused" || this.#rate === 0 ? "paused" : "running"];
            running.add(this); show(e.target);
            if (this.#state === "running" && this.#rate !== 0 && this.#end !== Infinity) this.#timer = setTimeout(() => this.finish(), Math.max(0, this.#end - passed) / speed);
        }
        #leave() { clearTimeout(this.#timer); this.$css = null; running.delete(this); this.#style?.remove(); this.#style = null; if (this.effect?.target) show(this.effect.target); }
        play() { if (this.#state === "running") return; if (this.#state === "finished" || this.#state === "idle") { if (this.#state === "finished") this.#promise(); this.#held = this.#rate < 0 ? this.#end : this.#state === "idle" ? this.#held : 0; } this.#start = performance.now(); this.#state = "running"; this.$apply(); }
        pause() { if (this.#state === "paused") return; this.#held = this.currentTime ?? 0; this.#state = "paused"; this.$apply(); }
        reverse() { const now = this.currentTime ?? 0, done = this.#state === "finished"; this.#rate = -this.#rate; this.#held = done ? (this.#rate < 0 ? this.#end : 0) : now; this.#start = performance.now(); if (done) this.#promise(); this.#state = "running"; this.$apply(); }
        finish() {
            if (this.#end === Infinity && this.#rate > 0) throw new DOMException("Cannot finish an animation without an end", "InvalidStateError");
            this.#held = this.#rate < 0 ? 0 : this.#end; const fill = this.effect?.$t.fill; this.#state = "finished"; clearTimeout(this.#timer);
            if (this.#rate < 0 ? !/^(backwards|both)$/.test(fill) : !/^(forwards|both)$/.test(fill)) this.#leave();
            else if (this.$css) { this.#state = "paused"; const now = this.#held; this.#held = now; this.$apply(); this.#state = "finished"; }
            this.#ok(this); queueMicrotask(() => this.dispatchEvent(Object.assign(new Event("finish"), { currentTime: this.#held })));
        }
        cancel() { if (this.#state === "idle") return; const done = this.#state === "finished"; this.#leave(); this.#state = "idle"; this.#held = 0; this.#start = null; if (!done) this.#no(new DOMException("The user aborted a request.", "AbortError")); this.#promise(); queueMicrotask(() => this.dispatchEvent(Object.assign(new Event("cancel"), { currentTime: null }))); }
        commitStyles() { const el = this.effect?.target; if (!el) return; const cs = getComputedStyle(el), values = new Set(this.effect.$k.flatMap((k) => Object.keys(k.values))); for (const p of values) el.style.setProperty(p, cs.getPropertyValue(p)); }
        persist() { this.replaceState = "persisted"; }
    }
    defineHandlers(Animation.prototype, ["finish", "cancel", "remove"]);
    n.web = {
        animate(el, frames, o) { const a = new Animation(new KeyframeEffect(el, frames, o)); if (typeof o === "object" && o?.id) a.id = o.id; a.play(); return a; },
        animations: (el, deep) => [...running].filter((a) => a.effect?.target && (!el || a.effect.target === el || (deep && el.contains(a.effect.target)))),
    };

    // ---- XMLHttpRequest, on top of `fetch` ----

    class XMLHttpRequest extends EventTarget {
        #method; #url; #headers; #response = null; #abort = null; #body = null; #type = "";
        readyState = 0; responseType = ""; timeout = 0; withCredentials = false; status = 0; statusText = ""; responseURL = ""; upload = new EventTarget();
        open(method, url, wait = true) { if (!wait) throw new DOMException("Synchronous requests are not supported", "InvalidAccessError"); this.abort(); this.#method = String(method).toUpperCase(); this.#url = new URL(url, location.href).href; this.#headers = new Headers(); this.#body = this.#response = null; this.status = 0; this.#ready(1); }
        setRequestHeader(k, v) { if (this.readyState !== 1) throw new DOMException("The object's state must be OPENED.", "InvalidStateError"); this.#headers.append(k, v); }
        overrideMimeType(t) { this.#type = t; }
        getResponseHeader(k) { return this.#response?.headers.get(k) ?? null; }
        getAllResponseHeaders() { return this.#response ? [...this.#response.headers].map(([k, v]) => `${k}: ${v}\r\n`).join("") : ""; }
        #ready(s) { this.readyState = s; this.dispatchEvent(new Event("readystatechange")); }
        #send(type) { const size = this.#body?.length ?? 0; this.dispatchEvent(new ProgressEvent(type, { lengthComputable: !!size, loaded: size, total: size })); }
        send(body = null) {
            if (this.readyState !== 1) throw new DOMException("The object's state must be OPENED.", "InvalidStateError");
            const abort = (this.#abort = new AbortController()), current = () => this.#abort === abort; let late = false;
            const timer = this.timeout && setTimeout(() => { late = true; abort.abort(); }, this.timeout); this.#send("loadstart");
            const end = (type) => { clearTimeout(timer); if (!current()) return; this.#abort = null; if (type !== "load") { this.#response = this.#body = null; this.status = 0; } this.#ready(4); this.#send(type); this.#send("loadend"); };
            fetch(this.#url, { method: this.#method, headers: this.#headers, body: /^(GET|HEAD)$/.test(this.#method) ? null : body, signal: abort.signal }).then(async (r) => {
                if (!current()) return; this.#response = r; this.status = r.status; this.statusText = r.statusText; this.responseURL = r.url; this.#ready(2); this.#ready(3); this.#body = await r.bytes(); this.#send("progress"); end("load");
            }, () => end(late ? "timeout" : "error"));
        }
        abort() { const a = this.#abort; if (!a) return; this.#abort = null; a.abort(); this.#body = this.#response = null; this.status = 0; this.#ready(4); this.#send("abort"); this.#send("loadend"); this.readyState = 0; }
        get responseText() { if (this.responseType && this.responseType !== "text") throw new DOMException("The value is only accessible if the object's 'responseType' is '' or 'text'", "InvalidStateError"); return this.#body ? new TextDecoder().decode(this.#body) : ""; }
        get response() {
            const t = this.responseType; if (!t || t === "text") return this.responseText; if (this.readyState !== 4 || !this.#body) return null;
            if (t === "json") { try { return JSON.parse(new TextDecoder().decode(this.#body)); } catch { return null; } }
            if (t === "arraybuffer") return this.#body.buffer.byteLength === this.#body.length ? this.#body.buffer : this.#body.slice().buffer;
            if (t === "blob") return new Blob([this.#body], { type: this.#type || this.getResponseHeader("content-type") || "" }); return this.responseXML;
        }
        get responseXML() { return this.readyState === 4 && this.#body ? new DOMParser().parseFromString(new TextDecoder().decode(this.#body), "text/html") : null; }
    }
    for (const [i, k] of ["UNSENT", "OPENED", "HEADERS_RECEIVED", "LOADING", "DONE"].entries()) XMLHttpRequest[k] = XMLHttpRequest.prototype[k] = i;
    defineHandlers(XMLHttpRequest.prototype, ["readystatechange", "loadstart", "progress", "abort", "error", "load", "timeout", "loadend"]);
    for (const [name, value] of Object.entries({ Animation, KeyframeEffect, XMLHttpRequest })) Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
})();

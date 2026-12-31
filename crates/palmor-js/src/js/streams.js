// Streams, WebSocket and EventSource, loaded with the first use
(function () {
    const g = globalThis, n = g.__blitz_streams, { EventTarget, Event, MessageEvent, defineHandlers, parts, callId } = n.webParts;
    const invalid = (text) => new TypeError(text);
    const later = () => { let ok, no; const promise = new Promise((a, b) => { ok = a; no = b; }); promise.catch(() => {}); return { promise, ok, no }; };
    const define = (all) => { for (const [name, value] of Object.entries(all)) Object.defineProperty(g, name, { value, writable: true, configurable: true }); };

    // ---- ReadableStream ----
    const SIZE = () => 1;
    class ReadableStreamDefaultController {
        #s; constructor(s) { this.#s = s; }
        get desiredSize() { const s = this.#s; return s.$error ? null : s.$closed ? 0 : s.$high - s.$held; }
        enqueue(value) {
            const s = this.#s; if (s.$closing || s.$closed || s.$error) throw invalid("The stream is not in a state that permits enqueue");
            const wait = s.$waiting.shift(); if (wait) wait.ok({ value, done: false }); else { const size = s.$size(value); s.$queue.push([value, size]); s.$held += size; } s.$pull();
        }
        close() { const s = this.#s; if (s.$closing || s.$closed || s.$error) throw invalid("The stream is not in a state that permits close"); s.$closing = true; if (!s.$queue.length) s.$finish(); }
        error(e) { this.#s.$fail(e); }
    }
    class ReadableStream {
        constructor(source = {}, { highWaterMark = source?.type === "bytes" ? 0 : 1, size = SIZE } = {}) {
            Object.defineProperties(this, Object.fromEntries(Object.entries({ $source: source ?? {}, $high: highWaterMark, $size: size, $queue: [], $held: 0, $waiting: [], $reader: null, $end: later(), $closing: false, $closed: false, $error: null, $busy: true, $again: false, $used: false }).map(([k, value]) => [k, { value, writable: true }])));
            Object.defineProperty(this, "$control", { value: new ReadableStreamDefaultController(this) });
            const started = this.$source.start?.(this.$control);
            Promise.resolve(started).then(() => { this.$busy = false; this.$pull(); }, (e) => this.$fail(e));
        }
        static from(items) { const it = items[Symbol.asyncIterator]?.() ?? items[Symbol.iterator](); return new ReadableStream({ async pull(c) { const { value, done } = await it.next(); done ? c.close() : c.enqueue(await value); }, cancel: (r) => it.return?.(r) }, { highWaterMark: 0 }); }
        $pull() {
            if (this.$closing || this.$closed || this.$error || !this.$source.pull || !(this.$waiting.length || this.$held < this.$high)) return;
            if (this.$busy) { this.$again = true; return; }
            this.$busy = true;
            const done = () => { this.$busy = false; if (this.$again) { this.$again = false; this.$pull(); } };
            try { Promise.resolve(this.$source.pull(this.$control)).then(done, (e) => this.$fail(e)); } catch (e) { this.$fail(e); }
        }
        $finish() { this.$closed = true; for (const w of this.$waiting.splice(0)) w.ok({ value: undefined, done: true }); this.$end.ok(); }
        $fail(e) { if (this.$closed || this.$error) return; this.$error = [e]; this.$queue = []; for (const w of this.$waiting.splice(0)) w.no(e); this.$end.no(e); }
        $read() {
            this.$used = true;
            if (this.$error) return Promise.reject(this.$error[0]);
            if (this.$queue.length) { const [value, size] = this.$queue.shift(); this.$held -= size; if (this.$closing && !this.$queue.length) this.$finish(); else this.$pull(); return Promise.resolve({ value, done: false }); }
            if (this.$closed) return Promise.resolve({ value: undefined, done: true });
            const w = later(); this.$waiting.push(w); this.$pull(); return w.promise;
        }
        async $cancel(reason) { this.$used = true; if (this.$closed) return; if (this.$error) throw this.$error[0]; this.$queue = []; this.$finish(); await this.$source.cancel?.(reason); }
        get locked() { return this.$reader !== null; }
        cancel(reason) { return this.locked ? Promise.reject(invalid("The stream is locked")) : this.$cancel(reason); }
        getReader({ mode } = {}) { if (mode !== undefined) throw invalid("Only readers without a mode are supported"); return new ReadableStreamDefaultReader(this); }
        tee() {
            const reader = this.getReader(), gone = [false, false]; let reading = null; const sides = [];
            const pull = () => (reading ??= reader.read().then(({ value, done }) => { reading = null; sides.forEach((c, i) => { if (!gone[i]) done ? c.close() : c.enqueue(value); }); }, (e) => { sides.forEach((c) => c.error(e)); }));
            return [0, 1].map((i) => new ReadableStream({ start(c) { sides[i] = c; }, pull, cancel(r) { gone[i] = true; if (gone[0] && gone[1]) return reader.cancel(r); } }, { highWaterMark: 0 }));
        }
        async pipeTo(target, { preventClose, preventAbort, preventCancel, signal } = {}) {
            const reader = this.getReader(), writer = target.getWriter();
            const stop = signal && new Promise((_, no) => { const f = () => no(signal.reason); signal.aborted ? f() : signal.addEventListener("abort", f, { once: true }); }); stop?.catch(() => {});
            let reads = true;
            try {
                for (;;) {
                    await writer.ready; reads = true; const { value, done } = await (stop ? Promise.race([stop, reader.read()]) : reader.read()); reads = false;
                    if (done) break; await writer.write(value);
                }
                if (!preventClose) await writer.close();
            } catch (e) { if (!preventAbort) await writer.abort(e).catch(() => {}); if (!(preventCancel || reads && !signal?.aborted)) await reader.cancel(e).catch(() => {}); throw e; } finally { reader.releaseLock(); writer.releaseLock(); }
        }
        pipeThrough(pair, options) { this.pipeTo(pair.writable, options).catch(() => {}); return pair.readable; }
        values({ preventCancel } = {}) { const r = this.getReader(); return { next: async () => { const x = await r.read(); if (x.done) r.releaseLock(); return x; }, async return(value) { if (!preventCancel) await r.cancel(value); r.releaseLock(); return { value, done: true }; }, [Symbol.asyncIterator]() { return this; } }; }
        [Symbol.asyncIterator](o) { return this.values(o); }
    }
    class ReadableStreamDefaultReader {
        #s; #gone = null; constructor(s) { if (s.locked) throw invalid("The stream is locked"); this.#s = s; s.$reader = this; }
        get closed() { return this.#gone ?? this.#s.$end.promise; }
        read() { return this.#s ? this.#s.$read() : Promise.reject(invalid("The reader was released")); }
        cancel(r) { return this.#s ? this.#s.$cancel(r) : Promise.reject(invalid("The reader was released")); }
        releaseLock() { const s = this.#s; if (!s) return; const e = invalid("The reader was released"); for (const w of s.$waiting.splice(0)) w.no(e); s.$reader = null; this.#s = null; this.#gone = Promise.reject(e); this.#gone.catch(() => {}); }
    }

    // ---- WritableStream ----
    class WritableStream {
        constructor(sink = {}, { highWaterMark = 1, size = SIZE } = {}) {
            const abort = new AbortController();
            Object.defineProperties(this, Object.fromEntries(Object.entries({ $sink: sink ?? {}, $high: highWaterMark, $size: size, $held: 0, $writer: null, $error: null, $closing: false, $end: later(), $ready: null, $abort: abort, $control: { signal: abort.signal, error: (e) => this.$fail(e) }, $last: null }).map(([k, value]) => [k, { value, writable: true }])));
            this.$last = Promise.resolve(this.$sink.start?.(this.$control)); this.$last.catch((e) => this.$fail(e));
        }
        $fail(e) { if (this.$error) return; this.$error = [e]; this.$end.no(e); this.$ready?.no(e); }
        $write(value) {
            if (this.$error) return Promise.reject(this.$error[0]); if (this.$closing) return Promise.reject(invalid("The stream is closing"));
            const size = this.$size(value); this.$held += size; if (this.$held >= this.$high) this.$ready ??= later();
            const p = this.$last.then(() => { if (this.$error) throw this.$error[0]; return this.$sink.write?.(value, this.$control); }).then(() => { this.$held -= size; if (this.$held < this.$high) { this.$ready?.ok(); this.$ready = null; } }, (e) => { this.$fail(e); throw e; });
            this.$last = p; p.catch(() => {}); return p;
        }
        $close() { if (this.$error) return Promise.reject(this.$error[0]); if (this.$closing) return Promise.reject(invalid("The stream is closing")); this.$closing = true; const p = this.$last.then(() => this.$sink.close?.(this.$control)).then(() => this.$end.ok(), (e) => { this.$fail(e); throw e; }); p.catch(() => {}); return p; }
        async $stop(e) { if (this.$error) return; this.$abort.abort(e); this.$fail(e); await this.$sink.abort?.(e); }
        get locked() { return this.$writer !== null; }
        abort(e) { return this.locked ? Promise.reject(invalid("The stream is locked")) : this.$stop(e); }
        close() { return this.locked ? Promise.reject(invalid("The stream is locked")) : this.$close(); }
        getWriter() { return new WritableStreamDefaultWriter(this); }
    }
    class WritableStreamDefaultWriter {
        #s; constructor(s) { if (s.locked) throw invalid("The stream is locked"); this.#s = s; s.$writer = this; }
        #get() { if (!this.#s) throw invalid("The writer was released"); return this.#s; }
        get closed() { return this.#get().$end.promise; } get desiredSize() { const s = this.#get(); return s.$error ? null : s.$closing ? 0 : s.$high - s.$held; }
        get ready() { const s = this.#get(); return s.$error ? s.$end.promise : s.$ready?.promise ?? Promise.resolve(); }
        async write(v) { return this.#get().$write(v); } async close() { return this.#get().$close(); } async abort(e) { return this.#get().$stop(e); }
        releaseLock() { if (this.#s) { this.#s.$writer = null; this.#s = null; } }
    }
    class TransformStream {
        constructor(t = {}, writing = {}, reading = { highWaterMark: 0 }) {
            let out, more = later(); const control = { enqueue: (v) => out.enqueue(v), error: (e) => { out.error(e); this.writable.$fail(e); }, terminate: () => { out.close(); this.writable.$fail(invalid("The stream was terminated")); }, get desiredSize() { return out.desiredSize; } };
            this.readable = new ReadableStream({ start(c) { out = c; }, pull() { more.ok(); more = later(); }, cancel: (e) => { this.writable.$fail(e); return t.cancel?.(e); } }, reading);
            const wanted = () => (out.desiredSize > 0 || this.readable.$waiting.length ? null : more.promise);
            this.writable = new WritableStream({ start: () => t.start?.(control), async write(v) { await wanted(); try { if (t.transform) await t.transform(v, control); else control.enqueue(v); } catch (e) { out.error(e); throw e; } }, async close() { await t.flush?.(control); if (!this.done) try { out.close(); } catch { /* it was terminated */ } }, abort(e) { out.error(e); return t.cancel?.(e); } }, writing);
        }
    }
    class TextDecoderStream extends TransformStream { constructor(label, o) { const d = new TextDecoder(label, o); super({ transform(v, c) { const s = d.decode(v, { stream: true }); if (s) c.enqueue(s); }, flush(c) { const s = d.decode(); if (s) c.enqueue(s); } }); this.encoding = d.encoding; } }
    class TextEncoderStream extends TransformStream { constructor() { const e = new TextEncoder(); super({ transform(v, c) { const b = e.encode(v); if (b.length) c.enqueue(b); } }); this.encoding = "utf-8"; } }
    class CountQueuingStrategy { constructor({ highWaterMark }) { this.highWaterMark = highWaterMark; } size() { return 1; } }
    class ByteLengthQueuingStrategy { constructor({ highWaterMark }) { this.highWaterMark = highWaterMark; } size(v) { return v.byteLength; } }

    // ---- WebSocket ----
    class CloseEvent extends Event { constructor(type, o = {}) { super(type, o); this.wasClean = !!o.wasClean; this.code = o.code ?? 0; this.reason = o.reason ?? ""; } }
    const states = (Class, names) => { for (const [i, k] of names.entries()) for (const to of [Class, Class.prototype]) Object.defineProperty(to, k, { value: i, enumerable: true }); };
    class WebSocket extends EventTarget {
        #id = callId(); #late = 0; readyState = 0; protocol = ""; extensions = ""; binaryType = "blob";
        constructor(url, protocols = []) {
            super(); let u; try { u = new URL(url, location.href); } catch { throw new DOMException(`The URL '${url}' is invalid.`, "SyntaxError"); }
            if (u.protocol === "http:" || u.protocol === "https:") u.protocol = u.protocol === "http:" ? "ws:" : "wss:";
            if (!/^wss?:$/.test(u.protocol) || u.hash) throw new DOMException(`The URL '${url}' is not one of a WebSocket.`, "SyntaxError");
            const list = [protocols].flat().map(String); if (new Set(list).size !== list.length || list.some((p) => !/^[!#$%&'*+\-.^_`|~\w]+$/.test(p))) throw new DOMException("The protocols are invalid.", "SyntaxError");
            Object.defineProperty(this, "url", { value: u.href, enumerable: true });
            parts.set(this.#id, (kind, a, b) => this.#part(kind, a, b));
            try { n.socketOpen(this.#id, u.href, list); } catch (e) { setTimeout(() => { this.#part("error", e.message); this.#part("close", 1006, ""); }, 0); }
        }
        #part(kind, a, b) {
            if (kind === "open") { if (this.readyState) return; this.readyState = 1; this.protocol = a; this.dispatchEvent(new Event("open")); }
            else if (kind === "data") { if (this.readyState === 1) this.dispatchEvent(new MessageEvent("message", { data: typeof a === "string" || this.binaryType === "arraybuffer" ? a : new Blob([a]), origin: new URL(this.url).origin })); }
            else if (kind === "error") { console.error(`WebSocket connection to '${this.url}' failed: ${a}`); this.readyState = 3; this.dispatchEvent(new Event("error")); }
            else { if (!parts.delete(this.#id)) return; n.fetchStop(this.#id); this.readyState = 3; this.dispatchEvent(new CloseEvent("close", { code: a, reason: b, wasClean: a !== 1006 })); }
        }
        get bufferedAmount() { return this.#late + (this.readyState === 1 ? n.socketSend(this.#id, null) : 0); }
        send(data) {
            if (this.readyState === 0) throw new DOMException("Still in CONNECTING state.", "InvalidStateError");
            if (data instanceof Blob) data = data.$b; const binary = data instanceof ArrayBuffer || ArrayBuffer.isView(data); if (!binary) data = String(data);
            if (this.readyState > 1) { this.#late += binary ? data.byteLength : new TextEncoder().encode(data).length; return; }
            n.socketSend(this.#id, binary ? (data instanceof ArrayBuffer ? data : new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice().buffer) : data);
        }
        close(code, reason = "") {
            if (code !== undefined && code !== 1000 && !(code >= 3000 && code <= 4999)) throw new DOMException(`The code must be 1000 or between 3000 and 4999. ${code} is neither.`, "InvalidAccessError");
            if (new TextEncoder().encode(reason).length > 123) throw new DOMException("The reason is longer than 123 bytes.", "SyntaxError");
            if (this.readyState > 1) return; const early = !this.readyState; this.readyState = 2;
            if (early) { n.fetchStop(this.#id); setTimeout(() => { this.#part("error", "it was closed before the connection was established"); this.#part("close", 1006, ""); }, 0); } else n.socketClose(this.#id, reason && code === undefined ? 1000 : code, String(reason));
        }
    }
    states(WebSocket, ["CONNECTING", "OPEN", "CLOSING", "CLOSED"]); defineHandlers(WebSocket.prototype, ["open", "message", "error", "close"]);

    // ---- EventSource ----
    class EventSource extends EventTarget {
        #abort = null; #retry = 3000; #last = ""; #timer = 0; readyState = 0;
        constructor(url, o = {}) { super(); try { Object.defineProperty(this, "url", { value: new URL(url, location.href).href, enumerable: true }); } catch { throw new DOMException(`Cannot open an EventSource to '${url}'.`, "SyntaxError"); } this.withCredentials = !!o.withCredentials; this.#connect(); }
        async #connect() {
            const abort = (this.#abort = new AbortController()); let fatal = false;
            try {
                const r = await fetch(this.url, { headers: { accept: "text/event-stream", "cache-control": "no-cache", ...(this.#last && { "last-event-id": this.#last }) }, signal: abort.signal });
                if (r.status !== 200 || !/^text\/event-stream\b/i.test(r.headers.get("content-type") ?? "")) { fatal = true; r.body.cancel(); throw new Error(`the server answered ${r.status} ${r.headers.get("content-type")}`); }
                if (this.readyState === 2) return; this.readyState = 1; this.dispatchEvent(new Event("open"));
                const text = new TextDecoder(), origin = new URL(this.url).origin; let rest = "", data = [], type = "", id = this.#last;
                for await (const piece of r.body) {
                    rest += text.decode(piece, { stream: true });
                    // A \r at the end may be the first half of \r\n
                    for (let m; (m = /\r\n|\n|\r(?!$)/.exec(rest));) {
                        const line = rest.slice(0, m.index); rest = rest.slice(m.index + m[0].length);
                        if (!line) { this.#last = id; if (data.length) this.dispatchEvent(new MessageEvent(type || "message", { data: data.join("\n"), origin, lastEventId: id })); data = []; type = ""; if (this.readyState === 2) return; continue; }
                        const at = line.indexOf(":"), key = at < 0 ? line : line.slice(0, at), value = at < 0 ? "" : line.slice(at + 1).replace(/^ /, "");
                        if (key === "data") data.push(value); else if (key === "event") type = value; else if (key === "id") { if (!value.includes("\0")) id = value; } else if (key === "retry" && /^\d+$/.test(value)) this.#retry = +value;
                    }
                }
            } catch (e) { if (this.readyState === 2) return; if (fatal || /is not allowed|`http` feature/.test(e.message)) { fatal = true; console.error(`EventSource '${this.url}' failed: ${e.message}`); } }
            if (this.readyState === 2) return; this.readyState = fatal ? 2 : 0; this.dispatchEvent(new Event("error"));
            if (this.readyState === 0) this.#timer = setTimeout(() => this.#connect(), this.#retry);
        }
        close() { this.readyState = 2; clearTimeout(this.#timer); this.#abort?.abort(); }
    }
    states(EventSource, ["CONNECTING", "OPEN", "CLOSED"]); defineHandlers(EventSource.prototype, ["open", "message", "error"]);

    define({ ReadableStream, ReadableStreamDefaultReader, ReadableStreamDefaultController, WritableStream, WritableStreamDefaultWriter, TransformStream, TextDecoderStream, TextEncoderStream, CountQueuingStrategy, ByteLengthQueuingStrategy, CloseEvent, WebSocket, EventSource });
})();

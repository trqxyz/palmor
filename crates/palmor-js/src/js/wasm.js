// The WebAssembly object. Rust (palmor-wasm) compiles and runs, and knows everything by number.
(function () {
    const w = globalThis.__blitz_wasm, make = Symbol("make");
    const errors = {};
    for (const name of ["CompileError", "LinkError", "RuntimeError"]) {
        errors[name] = { [name]: class extends Error { constructor(...a) { super(...a); } get name() { return name; } } }[name];
        Object.defineProperty(errors[name].prototype, Symbol.toStringTag, { value: name, configurable: true });
    }
    const { CompileError, LinkError, RuntimeError } = errors;

    // The same WebAssembly function is always the same object
    const functions = new Map();
    const functionFor = (id) => {
        let f = functions.get(id);
        if (!f) { f = w.callable(id); Object.defineProperties(f, { $wasm: { value: id }, name: { value: String(id) }, length: { value: w.parameters(id) } }); functions.set(id, f); }
        return f;
    };
    w.setup((message) => new RuntimeError(message), functionFor);

    const bytes = (source) => {
        if (source instanceof ArrayBuffer) return source;
        if (ArrayBuffer.isView(source)) return source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength);
        throw new TypeError("The argument must be a buffer source");
    };
    const limit = (v, name, needed) => {
        if (v === undefined && !needed) return undefined;
        v = Number(v); if (!Number.isFinite(v) || v < 0 || v > 4294967295) throw new TypeError(`Property '${name}' must be convertible to a valid number`);
        return Math.trunc(v);
    };

    class Module {
        constructor(source) { const b = bytes(source); try { this.$id = w.compile(b); } catch (e) { throw new CompileError(`WebAssembly.Module(): ${e.message}`); } }
        static imports(m) { return w.imports(m.$id).map(([module, name, kind]) => ({ module, name, kind })); }
        static exports(m) { return w.exports(m.$id).map(([name, kind]) => ({ name, kind })); }
        static customSections() { return []; }
    }
    class Memory {
        constructor(d, id) { this.$id = d === make ? id : w.newMemory(limit(d.initial ?? d.minimum, "initial", true), limit(d.maximum, "maximum")); }
        get buffer() { return w.memoryBuffer(this.$id); }
        grow(n) { const old = w.growMemory(this.$id, limit(n, "delta", true)); if (old < 0) throw new RangeError("WebAssembly.Memory.grow(): Unable to grow instance memory"); return old; }
    }
    class Table {
        constructor(d, first) { this.$id = d === make ? first : w.newTable(String(d.element), limit(d.initial ?? d.minimum, "initial", true), limit(d.maximum, "maximum"), first === undefined && d.element !== "externref" ? null : first); }
        get length() { return w.tableSize(this.$id); }
        get(i) { return w.getTable(this.$id, limit(i, "index", true)); }
        set(i, v) { w.setTable(this.$id, limit(i, "index", true), arguments.length < 2 ? this.$empty() : v); }
        grow(n, v) { const old = w.growTable(this.$id, limit(n, "delta", true), arguments.length < 2 ? this.$empty() : v); if (old < 0) throw new RangeError("WebAssembly.Table.grow(): failed to grow table"); return old; }
        // `undefined` for values, `null` for functions
        $empty() { try { w.growTable(this.$id, 0, undefined); return undefined; } catch { return null; } }
    }
    class Global {
        constructor(d, v) { this.$id = d === make ? v : w.newGlobal(String(d.value), !!d.mutable, v !== undefined ? v : d.value === "i64" ? 0n : d.value === "externref" ? undefined : /func/.test(d.value) ? null : 0); }
        get value() { return w.getGlobal(this.$id); } set value(v) { w.setGlobal(this.$id, v); }
        valueOf() { return this.value; }
    }
    const kinds = { memory: Memory, table: Table, global: Global };
    // One memory is one object, wherever it comes from
    const known = { memory: new Map(), table: new Map(), global: new Map() };

    class Instance {
        constructor(module, imports) {
            if (!(module instanceof Module)) throw new TypeError("WebAssembly.Instance(): Argument 0 must be a WebAssembly.Module");
            const given = w.imports(module.$id).map(([from, name, kind], i) => {
                if (imports === undefined || imports === null) throw new TypeError("WebAssembly.Instance(): Imports argument must be present and must be an object");
                const place = `WebAssembly.Instance(): Import #${i} "${from}"`;
                if (Object(imports[from]) !== imports[from]) throw new TypeError(`${place}: module is not an object or function`);
                const value = imports[from][name];
                if (kind === "function") {
                    if (typeof value !== "function") throw new LinkError(`${place} "${name}": function import requires a callable`);
                    return value.$wasm ?? w.importFunction(module.$id, i, value);
                }
                if (kind === "global" && !(value instanceof Global) && /^(number|bigint)$/.test(typeof value)) return new Global({ value: typeof value === "bigint" ? "i64" : w.importType?.(module.$id, i) ?? "i32" }, value).$id;
                if (!(value instanceof kinds[kind])) throw new LinkError(`${place} "${name}": ${kind} import must be a WebAssembly.${kinds[kind].name} object`);
                known[kind].set(value.$id, value); return value.$id;
            });
            let ids;
            try { ids = w.instantiate(module.$id, given); } catch (e) { throw /^LinkError: /.test(e.message) ? new LinkError(`WebAssembly.Instance(): ${e.message.slice(11)}`) : e; }
            const exports = Object.create(null);
            w.exports(module.$id).forEach(([name, kind], i) => {
                let value;
                if (kind === "function") value = functionFor(ids[i]);
                else { value = known[kind].get(ids[i]); if (!value) known[kind].set(ids[i], (value = new kinds[kind](make, ids[i]))); }
                Object.defineProperty(exports, name, { value, enumerable: true });
            });
            this.exports = Object.freeze(exports);
        }
    }

    const compile = async (source) => new Module(source);
    const instantiate = async (source, imports) => {
        if (source instanceof Module) return new Instance(source, imports);
        const module = new Module(source); return { module, instance: new Instance(module, imports) };
    };
    const body = async (response) => { const r = await response; if (!r.ok) throw new TypeError("WebAssembly: the HTTP status code is not ok"); return r.arrayBuffer(); };
    const WebAssembly = {
        Module, Instance, Memory, Table, Global, ...errors, compile, instantiate, validate: (source) => w.validate(bytes(source)),
        compileStreaming: async (response) => compile(await body(response)), instantiateStreaming: async (response, imports) => instantiate(await body(response), imports),
    };
    for (const C of [Module, Instance, Memory, Table, Global]) Object.defineProperty(C.prototype, Symbol.toStringTag, { value: `WebAssembly.${C.name}`, configurable: true });
    for (const k of Object.keys(WebAssembly)) Object.defineProperty(WebAssembly, k, { enumerable: false });
    Object.defineProperty(WebAssembly, Symbol.toStringTag, { value: "WebAssembly", configurable: true });
    Object.defineProperty(globalThis, "WebAssembly", { value: WebAssembly, writable: true, configurable: true });
})();

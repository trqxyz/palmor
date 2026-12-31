// WebGL 1 and 2. Most calls become numbers in `ops`, and Rust (palmor-webgl) runs them when one is
// asked for a result or the window is painted. The state that a page can ask for is kept here, and
// so are the checks without which a driver would read memory that is not there.
(function () {
    const g = globalThis, { w, n, constants } = g.__blitz_webgl;
    const SIZE = 32768, ops = new Float64Array(SIZE), LISTS = 1000;
    let at = 0, owner = null;
    const flush = () => { if (!at) return 0; const count = at; at = 0; return w.run(owner.$id, ops.buffer, count); };
    // Room for `count` numbers in the list of this context
    const room = (c, count) => { if (owner !== c || at + count > SIZE) { flush(); owner = c; } const i = at; at += count; return i; };

    // ---- Objects ----
    const make = Symbol("make");
    const classes = {};
    const object = (name) => (classes[name] = { [name]: class { constructor(key) { if (key !== make) throw new TypeError("Illegal constructor"); } } }[name]);
    const [Buffer_, Framebuffer, Renderbuffer, Texture, VertexArray, Sampler, Query, TransformFeedback, Program, Shader, Sync, Location, ActiveInfo, Precision] =
        ["WebGLBuffer", "WebGLFramebuffer", "WebGLRenderbuffer", "WebGLTexture", "WebGLVertexArrayObject", "WebGLSampler", "WebGLQuery", "WebGLTransformFeedback", "WebGLProgram", "WebGLShader", "WebGLSync", "WebGLUniformLocation", "WebGLActiveInfo", "WebGLShaderPrecisionFormat"].map(object);
    const KINDS = [Buffer_, Framebuffer, Renderbuffer, Texture, VertexArray, Sampler, Query, TransformFeedback];
    const wrap = (Class, c, id, more) => Object.assign(new Class(make), { $: id, $c: c }, more);
    const create = (c, kind, more) => { const id = w.create(c.$id, kind); return id ? wrap(KINDS[kind], c, id, more) : null; };
    const vertexArray = () => ({ element: null, enabled: 0, has: 0, buffers: [] });

    class WebGLRenderingContext { constructor(key) { if (key !== make) throw new TypeError("Illegal constructor"); } }
    class WebGL2RenderingContext { constructor(key) { if (key !== make) throw new TypeError("Illegal constructor"); } }
    const P = {}, P2 = {}; // the methods of both, and of WebGL 2
    const raw = {}; // the same functions with the context first and plain numbers

    // ---- Calls that only pass their arguments on ----
    const TWO = /Query|TransformFeedback|BufferBase|BufferRange|Sampler|VertexArray|blitFramebuffer|clearBuffer|copyBuffer|3D|Instanced|RangeElements|TextureLayer|readBuffer|Multisample|texStorage|UniformBlock|uniformBlock|\dui$|AttribI|Divisor/;
    w.names.forEach((line, code) => {
        let [name, returns, ...types] = line.split(" ");
        name = name[0].toLowerCase() + name.slice(1);
        name = { clearDepthf: "clearDepth", depthRangef: "depthRange" }[name] ?? name;
        types = types.filter(Boolean);
        const args = types.map((_, i) => "a" + i), end = returns === "1" ? "return flush();" : "";
        const body = (value) => `const i=room(c,${types.length + 1});ops[i]=${code};${types.map((t, i) => `ops[i+${i + 1}]=${value(t, "a" + i)};`).join("")}${end}`;
        const build = (code) => new Function("room", "ops", "flush", "own", code)(room, ops, flush, own);
        raw[name] = build(`return function(${["c", ...args]}){${body((t, a) => a)}}`);
        (TWO.test(name) ? P2 : P)[name] = build(`return function(${args}){const c=this;${types.map((t, i) => (t === "Loc" ? `if(!a${i})return;` : "") + (t === "Loc" || t === "Obj" ? `if(!own(c,a${i}))return;` : "")).join("")}${body((t, a) => (t === "Obj" || t === "Loc" ? `(${a}?${a}.$:0)` : a))}}`);
    });
    // Objects of another context, or that are gone
    function own(c, o) {
        if (o === null || o === undefined) return true;
        if (typeof o !== "object" || o.$ === undefined) throw new TypeError("parameter is not of the right type");
        if (o.$c !== c || o.$gone) { fail(c, 0x502, "object does not belong to this context"); return false; }
        return true;
    }
    const fail = (c, code, message) => {
        if (!c.$errors.includes(code)) c.$errors.push(code);
        if (c.$warnings++ < 8) console.warn(`WebGL: ${{ 0x500: "INVALID_ENUM", 0x501: "INVALID_VALUE", 0x502: "INVALID_OPERATION" }[code] ?? code}: ${message}`);
    };
    P.getError = function () { return this.$errors.length ? this.$errors.shift() : raw.getError(this); };

    // Something was drawn to the canvas itself
    const dirty = new Set();
    const touch = (c) => { if (!c.$s.draw && !c.$dirty) { c.$dirty = true; dirty.add(c); n.canvasChanged(); } };

    // ---- State that is asked for ----
    const start = (c) => {
        c.$errors = []; c.$warnings = 0; c.$extensions = {}; c.$dirty = false;
        const own = vertexArray();
        c.$s = { buffers: new Map(), indexed: new Map(), own, vao: null, v: own, draw: null, read: null, renderbuffer: null, unit: 0, textures: [], samplers: [], program: null, feedback: null, queries: new Map(), pack: [4, 0, 0, 0, 0, 0], unpack: [4, 0, 0, 0, 0, 0, 0, 0] };
        own.$ = w.create(c.$id, 4); raw.bindVertexArray(c, own.$);
    };

    P.bindBuffer = function (target, b = null) {
        if (!own(this, b)) return;
        if (target === 0x8893) this.$s.v.element = b; else this.$s.buffers.set(target, b);
        raw.bindBuffer(this, target, b ? b.$ : 0);
    };
    P2.bindBufferBase = function (target, i, b = null) { if (!own(this, b)) return; this.$s.buffers.set(target, b); this.$s.indexed.set(target + ":" + i, b); raw.bindBufferBase(this, target, i, b ? b.$ : 0); };
    P2.bindBufferRange = function (target, i, b, offset, size) { if (!own(this, b)) return; this.$s.buffers.set(target, b); this.$s.indexed.set(target + ":" + i, b); raw.bindBufferRange(this, target, i, b ? b.$ : 0, offset, size); };
    P.bindFramebuffer = function (target, f = null) {
        if (!own(this, f)) return;
        if (target !== 0x8CA8) this.$s.draw = f; if (target !== 0x8CA9) this.$s.read = f;
        raw.bindFramebuffer(this, target, f ? f.$ : this.$framebuffer);
    };
    P.bindRenderbuffer = function (target, r = null) { if (!own(this, r)) return; this.$s.renderbuffer = r; raw.bindRenderbuffer(this, target, r ? r.$ : 0); };
    P.activeTexture = function (unit) { this.$s.unit = unit - 0x84C0; raw.activeTexture(this, unit); };
    P.bindTexture = function (target, t = null) { if (!own(this, t)) return; (this.$s.textures[this.$s.unit] ??= {})[target] = t; raw.bindTexture(this, target, t ? t.$ : 0); };
    P2.bindSampler = function (unit, s = null) { if (!own(this, s)) return; this.$s.samplers[unit] = s; raw.bindSampler(this, unit, s ? s.$ : 0); };
    P.useProgram = function (p = null) { if (!own(this, p)) return; this.$s.program = p; raw.useProgram(this, p ? p.$ : 0); };
    P2.bindVertexArray = function (v = null) { if (!own(this, v)) return; const s = this.$s; s.vao = v; s.v = v ? v.$v : s.own; raw.bindVertexArray(this, v ? v.$ : s.own.$); };
    P2.bindTransformFeedback = function (target, t = null) { if (!own(this, t)) return; this.$s.feedback = t; raw.bindTransformFeedback(this, target, t ? t.$ : 0); };
    P2.beginQuery = function (target, q) { if (!own(this, q)) return; this.$s.queries.set(target, q); raw.beginQuery(this, target, q.$); };
    P2.endQuery = function (target) { this.$s.queries.delete(target); raw.endQuery(this, target); };
    const mask = (i) => (i >= 0 && i < 31 ? 1 << i : 0);
    P.enableVertexAttribArray = function (i) { this.$s.v.enabled |= mask(i); raw.enableVertexAttribArray(this, i); };
    P.disableVertexAttribArray = function (i) { this.$s.v.enabled &= ~mask(i); raw.disableVertexAttribArray(this, i); };
    // Without a buffer the offset would be an address in memory
    const pointed = (c, i, offset) => {
        const b = c.$s.buffers.get(0x8892), v = c.$s.v;
        if (offset < 0) { fail(c, 0x501, "vertexAttribPointer: negative offset"); return false; }
        if (!b) { if (offset) fail(c, 0x502, "vertexAttribPointer: no ARRAY_BUFFER is bound"); else { v.has &= ~mask(i); v.buffers[i] = null; } return false; }
        v.has |= mask(i); v.buffers[i] = b; return true;
    };
    P.vertexAttribPointer = function (i, size, type, normalized, stride, offset) { if (pointed(this, i, offset)) raw.vertexAttribPointer(this, i, size, type, normalized, stride, offset); };
    P2.vertexAttribIPointer = function (i, size, type, stride, offset) { if (pointed(this, i, offset)) raw.vertexAttribIPointer(this, i, size, type, stride, offset); };

    // ---- Drawing ----
    const ready = (c, elements, offset) => {
        const s = c.$s;
        if (!s.program) { fail(c, 0x502, "no program is in use"); return false; }
        if (s.v.enabled & ~s.v.has) { fail(c, 0x502, "a vertex attribute is enabled but has no buffer"); return false; }
        if (elements && !s.v.element) { fail(c, 0x502, "no ELEMENT_ARRAY_BUFFER is bound"); return false; }
        if (elements && offset < 0) { fail(c, 0x501, "negative offset"); return false; }
        touch(c); return true;
    };
    P.drawArrays = function (mode, first, count) { if (ready(this)) raw.drawArrays(this, mode, first, count); };
    P.drawElements = function (mode, count, type, offset) { if (ready(this, true, offset)) raw.drawElements(this, mode, count, type, offset); };
    P2.drawArraysInstanced = function (mode, first, count, instances) { if (ready(this)) raw.drawArraysInstanced(this, mode, first, count, instances); };
    P2.drawElementsInstanced = function (mode, count, type, offset, instances) { if (ready(this, true, offset)) raw.drawElementsInstanced(this, mode, count, type, offset, instances); };
    P2.drawRangeElements = function (mode, a, b, count, type, offset) { if (ready(this, true, offset)) raw.drawRangeElements(this, mode, a, b, count, type, offset); };
    P.clear = function (bits) { touch(this); raw.clear(this, bits); };
    P2.blitFramebuffer = function (...a) { touch(this); raw.blitFramebuffer(this, ...a); };
    P2.clearBufferfi = function (...a) { touch(this); raw.clearBufferfi(this, ...a); };
    ["clearBufferfv", "clearBufferiv", "clearBufferuiv"].forEach((name, k) => {
        P2[name] = function (buffer, drawbuffer, values, from = 0) {
            touch(this); const i = room(this, 8); ops[i] = LISTS + 21 + k; ops[i + 1] = buffer; ops[i + 2] = drawbuffer; ops[i + 3] = 4;
            for (let j = 0; j < 4; j++) ops[i + 4 + j] = values[from + j] ?? 0;
        };
    });
    const list = (c, code, place, flag, values) => { const i = room(c, 4 + values.length); ops[i] = LISTS + code; ops[i + 1] = place; ops[i + 2] = flag; ops[i + 3] = values.length; ops.set(values, i + 4); };
    P2.drawBuffers = function (all) { list(this, 24, 0, 0, this.$s.draw ? [...all] : [...all].map((b) => (b === 0x405 ? 0x8CE0 : b))); };
    P2.readBuffer = function (b) { raw.readBuffer(this, this.$s.read || b !== 0x405 ? b : 0x8CE0); };
    const FOR_CANVAS = { 0x1800: 0x8CE0, 0x1801: 0x8D00, 0x1802: 0x8D20 };
    P2.invalidateFramebuffer = function (target, all) { list(this, 25, target, 0, [...all].map((a) => FOR_CANVAS[a] ?? a)); };
    P2.invalidateSubFramebuffer = function () { /* only a hint */ };

    // ---- Uniforms ----
    const uniforms = ["1fv", "2fv", "3fv", "4fv", "1iv", "2iv", "3iv", "4iv", "1uiv", "2uiv", "3uiv", "4uiv", "2fv", "3fv", "4fv", "2x3fv", "3x2fv", "2x4fv", "4x2fv", "3x4fv", "4x3fv"];
    const LENGTHS = [1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4, 4, 9, 16, 6, 6, 8, 8, 12, 12];
    uniforms.forEach((suffix, code) => {
        const matrix = code >= 12, name = (matrix ? "uniformMatrix" : "uniform") + suffix, size = LENGTHS[code];
        const send = (c, l, flag, v, from = 0, length = 0) => {
            if (!l || !own(c, l)) return;
            if (from || length) v = Array.prototype.slice.call(v, from, length ? from + length : undefined);
            if (!v.length || v.length % size) return fail(c, 0x501, `${name}: invalid size`);
            if (v.length > SIZE - 8) return fail(c, 0x501, `${name}: too many values`);
            list(c, code, l.$, flag, v);
        };
        (/ui|x/.test(suffix) ? P2 : P)[name] = matrix ? function (l, transpose, v, from, length) { send(this, l, transpose ? 1 : 0, v, from, length); } : function (l, v, from, length) { send(this, l, 0, v, from, length); };
    });
    for (let size = 1; size <= 4; size++) P[`vertexAttrib${size}fv`] = function (i, v) { raw[`vertexAttrib${size}f`](this, i, v[0], v[1], v[2], v[3]); };
    P2.vertexAttribI4iv = function (i, v) { raw.vertexAttribI4i(this, i, v[0], v[1], v[2], v[3]); };
    P2.vertexAttribI4uiv = function (i, v) { raw.vertexAttribI4ui(this, i, v[0], v[1], v[2], v[3]); };

    // ---- Creating and deleting ----
    ["Buffer", "Framebuffer", "Renderbuffer", "Texture", "VertexArray", "Sampler", "Query", "TransformFeedback"].forEach((name, kind) => {
        const to = kind > 3 ? P2 : P, Class = KINDS[kind];
        to["create" + name] = function () { return create(this, kind, kind === 4 ? { $v: vertexArray() } : kind === 1 ? { $attached: {} } : undefined); };
        to["is" + name] = function (o) { return o instanceof Class && o.$c === this && !o.$gone && !!o.$used; };
        to["delete" + name] = function (o) {
            if (!o || o.$gone || !own(this, o)) return;
            const s = this.$s;
            // What is deleted is no longer bound
            if (kind === 0) { for (const [k, b] of s.buffers) if (b === o) s.buffers.set(k, null); for (const [k, b] of s.indexed) if (b === o) s.indexed.set(k, null); if (s.v.element === o) s.v.element = null; s.v.buffers.forEach((b, i) => { if (b === o) { s.v.buffers[i] = null; s.v.has &= ~mask(i); } }); }
            if (kind === 1) { if (s.draw === o) this.bindFramebuffer(0x8CA9, null); if (s.read === o) this.bindFramebuffer(0x8CA8, null); }
            if (kind === 2 && s.renderbuffer === o) s.renderbuffer = null;
            if (kind === 3) for (const unit of s.textures) for (const k in unit) if (unit[k] === o) unit[k] = null;
            if (kind === 4 && s.vao === o) this.bindVertexArray(null);
            if (kind === 5) s.samplers.forEach((x, i) => { if (x === o) s.samplers[i] = null; });
            if (kind === 7 && s.feedback === o) s.feedback = null;
            flush(); o.$gone = true; w.remove(this.$id, kind, o.$);
        };
    });
    for (const [name, to] of [["bindBuffer", P], ["bindFramebuffer", P], ["bindRenderbuffer", P], ["bindTexture", P], ["bindVertexArray", P2], ["bindSampler", P2], ["beginQuery", P2], ["bindTransformFeedback", P2]]) {
        const f = to[name]; to[name] = function (a, b) { const o = name === "bindVertexArray" ? a : b; if (o) o.$used = true; return f.call(this, a, b); };
    }
    P.createProgram = function () { return wrap(Program, this, raw.createProgram(this), { $shaders: [], $uniforms: null }); };
    P.createShader = function (type) { if (type !== 0x8B30 && type !== 0x8B31) { fail(this, 0x500, "createShader"); return null; } return wrap(Shader, this, raw.createShader(this, type), { $source: "", $type: type }); };
    P.deleteProgram = function (p) { if (p && !p.$gone && own(this, p)) { raw.deleteProgram(this, p.$); p.$deleted = true; } };
    P.deleteShader = function (s) { if (s && !s.$gone && own(this, s)) { raw.deleteShader(this, s.$); s.$deleted = true; } };
    P.isProgram = function (p) { return p instanceof Program && p.$c === this && !p.$deleted; };
    P.isShader = function (s) { return s instanceof Shader && s.$c === this && !s.$deleted; };
    P.attachShader = function (p, s) { if (!own(this, p) || !own(this, s)) return; if (!p.$shaders.includes(s)) p.$shaders.push(s); raw.attachShader(this, p.$, s.$); };
    P.detachShader = function (p, s) { if (!own(this, p) || !own(this, s)) return; p.$shaders = p.$shaders.filter((x) => x !== s); raw.detachShader(this, p.$, s.$); };
    P.getAttachedShaders = function (p) { return p.$shaders.slice(); };
    P.shaderSource = function (s, text) { if (!own(this, s)) return; s.$source = String(text); flush(); w.source(this.$id, s.$, s.$source); };
    P.getShaderSource = function (s) { return s.$source; };
    P.linkProgram = function (p) { if (!own(this, p)) return; p.$uniforms = null; raw.linkProgram(this, p.$); };

    // ---- Programs ----
    const get = (c, which, a = 0, b = 0, d = 0, count = 1) => { flush(); return w.get(c.$id, which, a, b, d, count); };
    P.getShaderParameter = function (s, name) { if (!own(this, s)) return null; if (name === 0x8B80) return !!s.$deleted; const v = get(this, 2, s.$, name)[0]; return name === 0x8B81 ? !!v : v; };
    P.getProgramParameter = function (p, name) { if (!own(this, p)) return null; if (name === 0x8B80) return !!p.$deleted; const v = get(this, 3, p.$, name)[0]; return name === 0x8B82 || name === 0x8B83 ? !!v : v; };
    P.getShaderInfoLog = function (s) { flush(); return own(this, s) ? w.text(this.$id, 1, s.$) : null; };
    P.getProgramInfoLog = function (p) { flush(); return own(this, p) ? w.text(this.$id, 2, p.$) : null; };
    P.getShaderPrecisionFormat = function (shader, type) { const [a, b, precision] = get(this, 19, shader, type, 0, 3); return Object.assign(new Precision(make), { rangeMin: a, rangeMax: b, precision }); };
    P.bindAttribLocation = function (p, i, name) { if (!own(this, p)) return; flush(); w.attribute(this.$id, p.$, i, String(name)); };
    P.getAttribLocation = function (p, name) { if (!own(this, p)) return -1; flush(); return w.location(this.$id, 0, p.$, String(name)); };
    P2.getFragDataLocation = function (p, name) { if (!own(this, p)) return -1; flush(); return w.location(this.$id, 2, p.$, String(name)); };
    P.getUniformLocation = function (p, name) { if (!own(this, p)) return null; flush(); name = String(name); const id = w.location(this.$id, 1, p.$, name); return id < 0 ? null : wrap(Location, this, id, { $program: p, $name: name }); };
    const active = (which) => function (p, i) { if (!own(this, p)) return null; const count = this.getProgramParameter(p, [0x8B89, 0x8B86, 0x8C83][which]); if (!(i < count)) { fail(this, 0x501, "index out of range"); return null; } const [name, size, type] = w.active(this.$id, which, p.$, i); return Object.assign(new ActiveInfo(make), { name, size, type }); };
    P.getActiveAttrib = active(0); P.getActiveUniform = active(1); P2.getTransformFeedbackVarying = active(2);
    P2.getActiveUniformBlockName = function (p, i) { flush(); return w.active(this.$id, 3, p.$, i)[0]; };
    P2.getUniformBlockIndex = function (p, name) { if (!own(this, p)) return 0xFFFFFFFF; flush(); return w.location(this.$id, 3, p.$, String(name)); };
    P2.getUniformIndices = function (p, names) { flush(); return w.indices(this.$id, p.$, [...names].map(String)); };
    P2.getActiveUniforms = function (p, indices, name) { return [...indices].map((i) => { const v = get(this, 13, p.$, i, name)[0]; return name === 0x8A3E ? !!v : v; }); };
    P2.getActiveUniformBlockParameter = function (p, i, name) {
        if (name === 0x8A43) return new Uint32Array(get(this, 12, p.$, i, name, get(this, 12, p.$, i, 0x8A42)[0]));
        const v = get(this, 12, p.$, i, name)[0]; return name === 0x8A44 || name === 0x8A46 ? !!v : v;
    };
    P2.transformFeedbackVaryings = function (p, names, mode) { if (!own(this, p)) return; flush(); w.varyings(this.$id, p.$, [...names].map(String), mode); };
    // [function, numbers] by the type of the variable
    const FLOATS = { 0x1406: 1, 0x8B50: 2, 0x8B51: 3, 0x8B52: 4, 0x8B5A: 4, 0x8B5B: 9, 0x8B5C: 16, 0x8B65: 6, 0x8B66: 8, 0x8B67: 6, 0x8B68: 12, 0x8B69: 8, 0x8B6A: 12 };
    const INTS = { 0x8B53: 2, 0x8B54: 3, 0x8B55: 4 }, BOOLS = { 0x8B56: 1, 0x8B57: 2, 0x8B58: 3, 0x8B59: 4 }, UNSIGNED = { 0x1405: 1, 0x8DC6: 2, 0x8DC7: 3, 0x8DC8: 4 };
    P.getUniform = function (p, l) {
        if (!own(this, p) || !own(this, l)) return null;
        if (!p.$uniforms) { p.$uniforms = {}; const count = this.getProgramParameter(p, 0x8B86); for (let i = 0; i < count; i++) { const [name, , type] = w.active(this.$id, 1, p.$, i); p.$uniforms[name.replace(/\[0\]$/, "")] = type; } }
        const type = p.$uniforms[l.$name.replace(/\[\d+\]$/, "")];
        if (FLOATS[type]) { const v = get(this, 15, p.$, l.$, 0, FLOATS[type]); return v.length > 1 ? new Float32Array(v) : v[0]; }
        if (UNSIGNED[type]) { const v = get(this, 17, p.$, l.$, 0, UNSIGNED[type]).map((x) => x >>> 0); return v.length > 1 ? new Uint32Array(v) : v[0]; }
        const v = get(this, 16, p.$, l.$, 0, INTS[type] ?? BOOLS[type] ?? 1);
        if (BOOLS[type]) { const b = v.map(Boolean); return b.length > 1 ? b : b[0]; }
        return v.length > 1 ? new Int32Array(v) : v[0];
    };

    // ---- Buffers ----
    // [array buffer, first byte, number of bytes] of a view or a buffer
    const bytesOf = (v, from = 0, length = 0) => {
        if (v instanceof ArrayBuffer) return [v, 0, v.byteLength];
        if (!ArrayBuffer.isView(v)) throw new TypeError("parameter is not of type 'ArrayBufferView'");
        const unit = v.BYTES_PER_ELEMENT ?? 1;
        return [v.buffer, v.byteOffset + from * unit, length ? Math.min(length * unit, v.byteLength - from * unit) : Math.max(0, v.byteLength - from * unit)];
    };
    P.bufferData = function (target, data, usage, from, length) {
        flush(); if (data === null || data === undefined) return fail(this, 0x501, "bufferData: no data");
        if (typeof data === "number") { if (data < 0) return fail(this, 0x501, "bufferData: negative size"); return w.reserve(this.$id, target, data, usage); }
        const [b, start, count] = bytesOf(data, from, length); w.fill(this.$id, target, -1, b, start, count, usage);
    };
    P.bufferSubData = function (target, offset, data, from, length) { if (offset < 0) return fail(this, 0x501, "bufferSubData: negative offset"); flush(); const [b, start, count] = bytesOf(data, from, length); w.fill(this.$id, target, offset, b, start, count, 0); };
    P2.getBufferSubData = function (target, offset, out, from, length) { flush(); const [b, start, count] = bytesOf(out, from, length); const v = w.readBuffer(this.$id, target, offset, count); if (v.length !== count) return fail(this, 0x501, "getBufferSubData: outside of the buffer"); new Uint8Array(b, start, count).set(v); };
    P.getBufferParameter = function (target, name) { return get(this, 4, target, name)[0]; };

    // ---- Textures ----
    const STORE = { 0x0CF5: ["unpack", 0], 0x0CF2: ["unpack", 1], 0x806E: ["unpack", 2], 0x0CF4: ["unpack", 3], 0x0CF3: ["unpack", 4], 0x806D: ["unpack", 5], 0x9240: ["unpack", 6], 0x9241: ["unpack", 7], 0x0D05: ["pack", 0], 0x0D02: ["pack", 1], 0x0D04: ["pack", 3], 0x0D03: ["pack", 4] };
    P.pixelStorei = function (name, value) {
        const s = STORE[name]; if (!s) return name === 0x9243 ? undefined : fail(this, 0x500, "pixelStorei");
        if (s[1] === 0 && ![1, 2, 4, 8].includes(+value) || value < 0) return fail(this, 0x501, "pixelStorei");
        this.$s[s[0]][s[1]] = name === 0x9240 || name === 0x9241 ? (value ? 1 : 0) : +value;
    };
    // The pixels of an image, a canvas or a film: [width, height, RGBA bytes]
    const pixelsOf = (image) => {
        if (image instanceof ImageData) return [image.width, image.height, image.data.buffer];
        const el = image instanceof ImageBitmap ? image.$canvas : image;
        if (!(el instanceof HTMLElement)) throw new TypeError("The provided value is not of type '(ArrayBufferView or TexImageSource)'.");
        if (el.$context) (el.$kind ? n.webglCopied(el) : n.canvasFlush());
        return n.canvasSource(el.$);
    };
    const upload = (c, kind, numbers, source, from) => {
        flush();
        const s = c.$s, two = c.$version === 2;
        const store = kind === 0 || kind === 1 || kind === 4 || kind === 5 ? [s.unpack[0], s.unpack[1], 0, s.unpack[3], s.unpack[4], 0, s.unpack[6], s.unpack[7]] : s.unpack;
        const last = numbers.length - 1, compressed = kind > 3;
        let error;
        if (source === null || source === undefined) error = w.texture(c.$id, kind, numbers, store, undefined, -1, 0);
        else if (typeof source === "number") error = two ? w.texture(c.$id, kind, compressed ? [...numbers, from] : numbers, store, undefined, source, 0) : 0x501;
        else if (ArrayBuffer.isView(source) || source instanceof ArrayBuffer) { const [b, start, count] = bytesOf(source, from?.[0], from?.[1]); error = w.texture(c.$id, kind, numbers, store, b, start, count); }
        else {
            const p = pixelsOf(source); if (!p) return fail(c, 0x501, "the image has no pixels");
            const [width, height, rgba] = p, format = numbers[last - 1]; let type = numbers[last];
            // The size of the call, or that of the picture
            const place = [3, 4, 3, 5][kind], given = numbers[place] !== -1;
            if (!given) { numbers[place] = width; numbers[place + 1] = height; }
            type = type === 0x1406 || type === 0x140B || type === 0x8D61 ? 0x1406 : 0x1401;
            numbers[last] = type;
            const data = w.convert(rgba, format, type === 0x1406, !!s.unpack[7]);
            error = w.texture(c.$id, kind, numbers, [1, given ? width : 0, 0, given ? s.unpack[3] : 0, given ? s.unpack[4] : 0, 0, s.unpack[6], 0], data, 0, data.byteLength);
        }
        if (error) fail(c, error, "the data does not fit the texture");
    };
    // Formats without a size that OpenGL ES 3 wants to have one
    const sized = (internal, type) => (internal === 0x1902 ? (type === 0x1403 ? 0x81A5 : type === 0x1406 ? 0x8CAC : 0x81A6) : internal === 0x84F9 ? 0x88F0 : internal);
    P.texImage2D = function (target, level, internal, ...a) {
        if (a.length < 4) { const [format, type, source] = a; return upload(this, 0, [target, level, sized(internal, type), -1, -1, 0, format, type], source); }
        const [width, height, border, format, type, source, from] = a; upload(this, 0, [target, level, sized(internal, type), width, height, border, format, type], source, [from]);
    };
    P.texSubImage2D = function (target, level, x, y, ...a) {
        if (a.length < 4) { const [format, type, source] = a; return upload(this, 1, [target, level, x, y, -1, -1, format, type], source); }
        const [width, height, format, type, source, from] = a; upload(this, 1, [target, level, x, y, width, height, format, type], source, [from]);
    };
    P2.texImage3D = function (target, level, internal, width, height, depth, border, format, type, source, from) { upload(this, 2, [target, level, sized(internal, type), width, height, depth, border, format, type], source, [from]); };
    P2.texSubImage3D = function (target, level, x, y, z, width, height, depth, format, type, source, from) { upload(this, 3, [target, level, x, y, z, width, height, depth, format, type], source, [from]); };
    const compressed = (kind, count) => function (...a) { const numbers = a.slice(0, count), source = a[count]; typeof source === "number" ? upload(this, kind, numbers, a[count + 1], source) : upload(this, kind, numbers, source, [a[count + 1], a[count + 2]]); };
    P.compressedTexImage2D = compressed(4, 6); P.compressedTexSubImage2D = compressed(5, 7);
    P2.compressedTexImage3D = compressed(6, 7); P2.compressedTexSubImage3D = compressed(7, 9);
    // The canvas has several samples in a pixel, so these read a finished copy
    for (const name of ["copyTexImage2D", "copyTexSubImage2D", "copyTexSubImage3D"]) (name.endsWith("3D") ? P2 : P)[name] = function (...a) {
        const canvas = !this.$s.read; if (canvas) { flush(); w.bindResolved(this.$id); }
        raw[name](this, ...a); if (canvas) raw.bindFramebuffer(this, 0x8CA8, this.$framebuffer);
    };
    P.renderbufferStorage = function (target, format, width, height) { raw.renderbufferStorage(this, target, format === 0x84F9 ? 0x88F0 : format, width, height); };
    P.readPixels = function (x, y, width, height, format, type, out, from) {
        flush(); if (out === null || out === undefined) return fail(this, 0x501, "readPixels: no place for the pixels");
        const numbers = [x, y, width, height, format, type], canvas = !this.$s.read;
        let error;
        if (typeof out === "number") error = w.read(this.$id, numbers, this.$s.pack, canvas, undefined, out, 0);
        else { const [b, start, count] = bytesOf(out, from); error = w.read(this.$id, numbers, this.$s.pack, canvas, b, start, count); }
        if (error) fail(this, error, "readPixels: the pixels do not fit");
    };
    P.framebufferTexture2D = function (target, place, textarget, t, level) { if (!own(this, t)) return; attach(this, target, place, t); raw.framebufferTexture2D(this, target, place, textarget, t ? t.$ : 0, level); };
    P.framebufferRenderbuffer = function (target, place, kind, r) { if (!own(this, r)) return; attach(this, target, place, r); raw.framebufferRenderbuffer(this, target, place, kind, r ? r.$ : 0); };
    P2.framebufferTextureLayer = function (target, place, t, level, layer) { if (!own(this, t)) return; attach(this, target, place, t); raw.framebufferTextureLayer(this, target, place, t ? t.$ : 0, level, layer); };
    const attach = (c, target, place, o) => { const f = target === 0x8CA8 ? c.$s.read : c.$s.draw; if (f) f.$attached[place] = o; };
    P.getFramebufferAttachmentParameter = function (target, place, name) {
        const f = target === 0x8CA8 ? this.$s.read : this.$s.draw;
        if (name === 0x8CD1) return f ? f.$attached[place] ?? null : null;
        return get(this, 7, target, f ? place : FOR_CANVAS[place] ?? (place === 0x405 ? 0x8CE0 : place), name)[0];
    };
    P.getRenderbufferParameter = function (target, name) { return get(this, 5, target, name)[0]; };
    P.getTexParameter = function (target, name) { const v = get(this, 6, target, name)[0]; return name === 0x912F ? !!v : v; };
    P2.getSamplerParameter = function (s, name) { return own(this, s) ? get(this, 9, s.$, name)[0] : null; };
    P2.getInternalformatParameter = function (target, format, name) { const count = get(this, 11, target, format, 0x9380)[0]; return name === 0x80A9 ? new Int32Array(get(this, 11, target, format, name, count).slice(0, count)) : null; };

    // ---- Queries and syncs ----
    P2.getQuery = function (target, name) { return name === 0x8865 ? this.$s.queries.get(target) ?? null : null; };
    P2.getQueryParameter = function (q, name) { if (!own(this, q)) return null; const v = get(this, 10, q.$, name)[0] >>> 0; return name === 0x8867 ? !!v : v; };
    P2.fenceSync = function () { flush(); return wrap(Sync, this, w.fence(this.$id)); };
    P2.isSync = function (s) { return s instanceof Sync && s.$c === this && !s.$gone; };
    P2.deleteSync = function (s) { if (s && !s.$gone && own(this, s)) { flush(); s.$gone = true; w.sync(this.$id, 0, s.$, 0, 0); } };
    P2.clientWaitSync = function (s, flags) { if (!own(this, s)) return 0x911D; flush(); return w.sync(this.$id, 1, s.$, flags, 0); };
    P2.waitSync = function (s) { if (!own(this, s)) return; flush(); w.sync(this.$id, 2, s.$, 0, 0); };
    P2.getSyncParameter = function (s, name) { if (!own(this, s)) return null; flush(); return { 0x9112: 0x9116, 0x9113: 0x9117, 0x9115: 0 }[name] ?? (w.sync(this.$id, 1, s.$, 1, 0) === 0x911B ? 0x9118 : 0x9119); };

    // ---- getParameter ----
    const set = (...a) => new Set(a);
    const FLAGS = set(0x0BE2, 0x0B44, 0x0B71, 0x0B72, 0x0BD0, 0x8037, 0x809E, 0x80A0, 0x80AB, 0x0C11, 0x0B90, 0x8C89, 0x8E23, 0x8E24);
    const NUMBERS = set(0x0B21, 0x8038, 0x2A00, 0x80AA, 0x0B73, 0x84FD, 0x84FF);
    const MASKS = set(0x0B93, 0x0B98, 0x8CA4, 0x8CA5);
    const FLOAT_LISTS = { 0x846E: 2, 0x846D: 2, 0x0B70: 2, 0x8005: 4, 0x0C22: 4 }, INT_LISTS = { 0x0D3A: 2, 0x0C10: 4, 0x0BA2: 4 };
    const BUFFERS = { 0x8894: 0x8892, 0x8F36: 0x8F36, 0x8F37: 0x8F37, 0x88ED: 0x88EB, 0x88EF: 0x88EC, 0x8A28: 0x8A11, 0x8C8F: 0x8C8E };
    const TEXTURES = { 0x8069: 0x0DE1, 0x8514: 0x8513, 0x806A: 0x806F, 0x8C1D: 0x8C1A };
    P.getParameter = function (name) {
        const s = this.$s, two = this.$version === 2;
        switch (name) {
            case 0x1F00: return "WebKit";
            case 0x1F01: return "WebKit WebGL";
            case 0x1F02: return two ? "WebGL 2.0 (OpenGL ES 3.0 palmor)" : "WebGL 1.0 (OpenGL ES 2.0 palmor)";
            case 0x8B8C: return two ? "WebGL GLSL ES 3.00 (OpenGL ES GLSL ES 3.0 palmor)" : "WebGL GLSL ES 1.0 (OpenGL ES GLSL ES 1.0 palmor)";
            case 0x9245: flush(); return w.text(this.$id, 0, 0x1F00);
            case 0x9246: flush(); return w.text(this.$id, 0, 0x1F01);
            case 0x8895: return s.v.element;
            case 0x85B5: return s.vao;
            case 0x8CA6: return s.draw;
            case 0x8CAA: return s.read;
            case 0x8CA7: return s.renderbuffer;
            case 0x8B8D: return s.program;
            case 0x8E25: return s.feedback;
            case 0x8919: return s.samplers[s.unit] ?? null;
            case 0x84E0: return s.unit + 0x84C0;
            case 0x9247: return 0;
            case 0x9243: return 0x9244;
            case 0x9240: case 0x9241: return !!s.unpack[name === 0x9240 ? 6 : 7];
            case 0x86A3: { const count = get(this, 0, 0x86A2)[0]; return new Uint32Array(Object.keys(this.$extensions).some((k) => k.includes("compressed")) && count > 0 ? get(this, 0, name, 0, 0, count) : 0); }
            case 0x0C23: return get(this, 0, name, 0, 0, 4).map(Boolean);
        }
        if (STORE[name]) return s[STORE[name][0]][STORE[name][1]];
        if (BUFFERS[name]) return s.buffers.get(BUFFERS[name]) ?? null;
        if (TEXTURES[name]) return s.textures[s.unit]?.[TEXTURES[name]] ?? null;
        if (FLAGS.has(name)) return !!get(this, 0, name)[0];
        if (NUMBERS.has(name)) return get(this, 1, name)[0];
        if (MASKS.has(name)) return get(this, 0, name)[0] >>> 0;
        if (FLOAT_LISTS[name]) return new Float32Array(get(this, 1, name, 0, 0, FLOAT_LISTS[name]));
        if (INT_LISTS[name]) return new Int32Array(get(this, 0, name, 0, 0, INT_LISTS[name]));
        const v = get(this, 0, name)[0];
        if ((name === 0x0C02 && !s.read || name === 0x8825 && !s.draw) && v === 0x8CE0) return 0x405;
        return v;
    };
    P2.getIndexedParameter = function (name, i) { const target = { 0x8A28: 0x8A11, 0x8C8F: 0x8C8E }[name]; return target ? this.$s.indexed.get(target + ":" + i) ?? null : get(this, 14, name, i)[0]; };
    P.isEnabled = function (name) { return !!raw.isEnabled(this, name); };
    P.getVertexAttrib = function (i, name) {
        if (name === 0x889F) return this.$s.v.buffers[i] ?? null;
        if (name === 0x8626) return new Float32Array(get(this, 8, i, name, 0, 4));
        const v = get(this, 8, i, name)[0]; return name === 0x8622 || name === 0x886A || name === 0x88FD ? !!v : v;
    };
    P.getVertexAttribOffset = function (i, name) { return get(this, 18, i, name)[0]; };
    P.getContextAttributes = function () { return { ...this.$attributes }; };
    P.isContextLost = () => false;

    // ---- Extensions: [versions of WebGL, what the driver has to have, constants, methods] ----
    const call = (name) => function (...a) { return P2[name].apply(this.$gl, a); };
    const EXTENSIONS = {
        ANGLE_instanced_arrays: [1, "", { VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE: 0x88FE }, { drawArraysInstancedANGLE: call("drawArraysInstanced"), drawElementsInstancedANGLE: call("drawElementsInstanced"), vertexAttribDivisorANGLE: call("vertexAttribDivisor") }],
        EXT_blend_minmax: [1, "", { MIN_EXT: 0x8007, MAX_EXT: 0x8008 }],
        EXT_color_buffer_float: [2, "GL_EXT_color_buffer_float"],
        EXT_color_buffer_half_float: [3, "GL_EXT_color_buffer_half_float|GL_EXT_color_buffer_float", { RGBA16F_EXT: 0x881A, RGB16F_EXT: 0x881B, FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 0x8211, UNSIGNED_NORMALIZED_EXT: 0x8C17 }],
        EXT_float_blend: [3, "GL_EXT_float_blend"],
        EXT_frag_depth: [1, "GL_EXT_frag_depth"],
        EXT_sRGB: [1, "", { SRGB_EXT: 0x8C40, SRGB_ALPHA_EXT: 0x8C42, SRGB8_ALPHA8_EXT: 0x8C43, FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING_EXT: 0x8210 }],
        EXT_shader_texture_lod: [1, "GL_EXT_shader_texture_lod"],
        EXT_texture_compression_bptc: [3, "GL_EXT_texture_compression_bptc", { COMPRESSED_RGBA_BPTC_UNORM_EXT: 0x8E8C, COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT: 0x8E8D, COMPRESSED_RGB_BPTC_SIGNED_FLOAT_EXT: 0x8E8E, COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT_EXT: 0x8E8F }],
        EXT_texture_filter_anisotropic: [3, "GL_EXT_texture_filter_anisotropic", { TEXTURE_MAX_ANISOTROPY_EXT: 0x84FE, MAX_TEXTURE_MAX_ANISOTROPY_EXT: 0x84FF }],
        OES_element_index_uint: [1, ""],
        OES_fbo_render_mipmap: [1, ""],
        OES_standard_derivatives: [1, "GL_OES_standard_derivatives", { FRAGMENT_SHADER_DERIVATIVE_HINT_OES: 0x8B8B }],
        OES_texture_float: [1, "GL_OES_texture_float"],
        OES_texture_float_linear: [3, "GL_OES_texture_float_linear"],
        OES_texture_half_float: [1, "GL_OES_texture_half_float", { HALF_FLOAT_OES: 0x8D61 }],
        OES_texture_half_float_linear: [1, "GL_OES_texture_half_float_linear"],
        OES_vertex_array_object: [1, "", { VERTEX_ARRAY_BINDING_OES: 0x85B5 }, { createVertexArrayOES: call("createVertexArray"), deleteVertexArrayOES: call("deleteVertexArray"), isVertexArrayOES: call("isVertexArray"), bindVertexArrayOES: call("bindVertexArray") }],
        WEBGL_color_buffer_float: [1, "GL_EXT_color_buffer_float", { RGBA32F_EXT: 0x8814, FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 0x8211, UNSIGNED_NORMALIZED_EXT: 0x8C17 }],
        WEBGL_compressed_texture_etc: [3, "", Object.fromEntries(["R11_EAC", "SIGNED_R11_EAC", "RG11_EAC", "SIGNED_RG11_EAC", "RGB8_ETC2", "SRGB8_ETC2", "RGB8_PUNCHTHROUGH_ALPHA1_ETC2", "SRGB8_PUNCHTHROUGH_ALPHA1_ETC2", "RGBA8_ETC2_EAC", "SRGB8_ALPHA8_ETC2_EAC"].map((k, i) => ["COMPRESSED_" + k, 0x9270 + i]))],
        WEBGL_compressed_texture_s3tc: [3, "GL_EXT_texture_compression_s3tc", { COMPRESSED_RGB_S3TC_DXT1_EXT: 0x83F0, COMPRESSED_RGBA_S3TC_DXT1_EXT: 0x83F1, COMPRESSED_RGBA_S3TC_DXT3_EXT: 0x83F2, COMPRESSED_RGBA_S3TC_DXT5_EXT: 0x83F3 }],
        WEBGL_debug_renderer_info: [3, "", { UNMASKED_VENDOR_WEBGL: 0x9245, UNMASKED_RENDERER_WEBGL: 0x9246 }],
        WEBGL_debug_shaders: [3, "", {}, { getTranslatedShaderSource(s) { return s.$source; } }],
        WEBGL_depth_texture: [1, "", { UNSIGNED_INT_24_8_WEBGL: 0x84FA }],
        WEBGL_draw_buffers: [1, "", Object.fromEntries([["MAX_COLOR_ATTACHMENTS_WEBGL", 0x8CDF], ["MAX_DRAW_BUFFERS_WEBGL", 0x8824], ...Array.from({ length: 16 }, (_, i) => [`COLOR_ATTACHMENT${i}_WEBGL`, 0x8CE0 + i]), ...Array.from({ length: 16 }, (_, i) => [`DRAW_BUFFER${i}_WEBGL`, 0x8825 + i])]), { drawBuffersWEBGL: call("drawBuffers") }],
        WEBGL_lose_context: [3, "", {}, { loseContext() { lose(this.$gl); }, restoreContext() { restore(this.$gl); } }],
    };
    const driver = (c) => { if (!c.$driver) { flush(); c.$driver = new Set(w.text(c.$id, 0, 0x1F03).split(" ")); } return c.$driver; };
    const has = (c, name) => { const e = EXTENSIONS[name]; return !!e && !!(e[0] & c.$version) && (!e[1] || e[1].split("|").some((x) => driver(c).has(x))); };
    P.getSupportedExtensions = function () { return Object.keys(EXTENSIONS).filter((name) => has(this, name)); };
    P.getExtension = function (name) {
        const real = Object.keys(EXTENSIONS).find((k) => k.toLowerCase() === String(name).toLowerCase());
        if (!real || !has(this, real)) return null;
        return (this.$extensions[real] ??= Object.defineProperty(Object.assign({}, EXTENSIONS[real][2], EXTENSIONS[real][3]), "$gl", { value: this }));
    };

    // ---- Contexts ----
    const gone = new FinalizationRegistry((id) => { flush(); owner = null; w.close(id); });
    const open = (c) => {
        const a = c.$attributes, [id, framebuffer, error] = w.open(c.canvas.width, c.canvas.height, a.alpha, a.antialias, a.premultipliedAlpha, a.preserveDrawingBuffer);
        if (id < 0) return error;
        gone.register(c, id, c); // when nothing refers to it any more
        flush(); c.$id = id; c.$framebuffer = framebuffer; c.$lost = false; Object.setPrototypeOf(c, (c.$version === 2 ? WebGL2RenderingContext : WebGLRenderingContext).prototype); c.$driver = null; start(c); return "";
    };
    const event = (c, name, message = "") => c.canvas.dispatchEvent(Object.assign(new Event(name, { cancelable: true }), { statusMessage: message }));
    const lose = (c) => { if (c.$lost) return; flush(); w.close(c.$id); gone.unregister(c); c.$lost = true; c.$id = -1; c.$errors = [0x9242]; Object.setPrototypeOf(c, lost[c.$version]); setTimeout(() => event(c, "webglcontextlost"), 0); };
    const restore = (c) => { if (c.$lost) setTimeout(() => { if (!open(c)) event(c, "webglcontextrestored"); }, 0); };

    const define = (Class, version) => {
        const all = version === 2 ? { ...P, ...P2 } : P;
        for (const name in all) Object.defineProperty(Class.prototype, name, { value: all[name], writable: true, configurable: true });
        for (const list of version === 2 ? [constants.one, constants.two] : [constants.one]) for (const name in list) for (const to of [Class, Class.prototype]) Object.defineProperty(to, name, { value: list[name], enumerable: true });
        const size = (i) => ({ get() { return this.$size[i]; }, configurable: true });
        Object.defineProperties(Class.prototype, { drawingBufferWidth: size(0), drawingBufferHeight: size(1), drawingBufferColorSpace: { value: "srgb", writable: true }, unpackColorSpace: { value: "srgb", writable: true }, [Symbol.toStringTag]: { value: Class.name } });
        lost[version] = Object.create(Class.prototype);
        for (const name in all) Object.defineProperty(lost[version], name, { value: KEPT[name] ?? (name.startsWith("is") ? () => false : () => null) });
        Object.defineProperty(lost[version], "reset", { value: KEPT.reset });
        // The size of the canvas was set
        Object.defineProperty(Class.prototype, "reset", { value() { flush(); const { width, height } = this.canvas; this.$size = [width, height]; w.resize(this.$id, width, height); this.$dirty = false; touch(this); } });
    };
    // The methods of a context that is lost: they do nothing
    const lost = {};
    const KEPT = { isContextLost: () => true, getError() { return this.$errors.shift() ?? 0; }, checkFramebufferStatus: () => 0x8CDD, getAttribLocation: () => -1, getFragDataLocation: () => -1, reset() { this.$size = [this.canvas.width, this.canvas.height]; } };
    define(WebGLRenderingContext, 1); define(WebGL2RenderingContext, 2);
    for (const name in classes) Object.defineProperty(classes[name].prototype, Symbol.toStringTag, { value: name, configurable: true });

    // The context of a canvas, or why there is none
    n.webglOpen = (canvas, version, options) => {
        const c = new (version === 2 ? WebGL2RenderingContext : WebGLRenderingContext)(make);
        const o = { alpha: true, antialias: true, depth: true, desynchronized: false, failIfMajorPerformanceCaveat: false, powerPreference: "default", premultipliedAlpha: true, preserveDrawingBuffer: false, stencil: false, xrCompatible: false };
        for (const k in o) if (options?.[k] !== undefined) o[k] = typeof o[k] === "boolean" ? !!options[k] : options[k];
        Object.defineProperty(c, "canvas", { value: canvas, enumerable: true });
        for (const [k, value] of [["$version", version], ["$attributes", o], ["$size", [canvas.width, canvas.height]]]) Object.defineProperty(c, k, { value, writable: true });
        const error = open(c); if (error) { event(c, "webglcontextcreationerror", error); return error; }
        return c;
    };
    // Before the window is painted
    n.webglShow = () => {
        for (const c of dirty) { c.$dirty = false; if (!c.$lost && c.canvas.isConnected) { flush(); n.webglPresent(c.canvas.$, c.$id); } }
        dirty.clear();
    };
    // Before the pixels are read by something else than WebGL
    n.webglCopied = (canvas) => { const c = canvas.$context; if (c.$lost) return; flush(); n.webglCopy(canvas.$, c.$id); };

    for (const [name, value] of Object.entries({ ...classes, WebGLRenderingContext, WebGL2RenderingContext })) Object.defineProperty(g, name, { value, writable: true, configurable: true });
})();

// Canvas 2D. Every call becomes numbers in `ops`, and Rust draws them when the window is painted
// or when the page reads pixels. Only one canvas collects at a time, so the order between
// canvases stays right. The numbers of the operations are the same as in `canvas.rs`.
(function () {
    const g = globalThis;
    const n = g.__blitz_canvas;
    const SIZE = 8192, ops = new Float64Array(SIZE);
    let at = 0, owner = null, texts = [];
    const send = () => {
        if (!owner) return;
        const id = owner, count = at, list = texts;
        owner = null; at = 0; texts = [];
        n.canvasDraw(id.$, ops.buffer, count, list);
    };
    // Room for `count` numbers
    const need = (el, count) => {
        if (owner !== el || at + count > SIZE) { send(); owner = el; n.canvasChanged(); }
    };
    n.canvasFlush = send;

    const colors = new Map();
    const color = (text) => {
        let c = colors.get(text);
        if (c === undefined) { if (colors.size > 4096) colors.clear(); colors.set(text, (c = n.cssColor(text))); }
        return c;
    };
    const num = (v, name) => { v = +v; if (!Number.isFinite(v)) throw new TypeError(`${name}: The provided double value is non-finite.`); return v; };
    const enumOf = (list) => new Map(list.map((name, i) => [name, i]));
    const CAPS = enumOf(["butt", "round", "square"]), JOINS = enumOf(["miter", "round", "bevel"]);
    const ALIGNS = enumOf(["start", "end", "left", "right", "center"]), BASELINES = enumOf(["alphabetic", "top", "hanging", "middle", "ideographic", "bottom"]);
    const IDENTITY = [1, 0, 0, 1, 0, 0];
    const multiply = (m, o) => [m[0] * o[0] + m[2] * o[1], m[1] * o[0] + m[3] * o[1], m[0] * o[2] + m[2] * o[3], m[1] * o[2] + m[3] * o[3], m[0] * o[4] + m[2] * o[5] + m[4], m[1] * o[4] + m[3] * o[5] + m[5]];
    const matrixOf = (m) => { if (m === undefined || m === null) return IDENTITY.slice(); const x = m instanceof DOMMatrixReadOnly ? m : DOMMatrix.fromMatrix(m); return [x.a, x.b, x.c, x.d, x.e, x.f]; };

    // ---- What images can be drawn from ----
    const NEVER = "The image argument is a canvas element with a width or height of 0.";
    const sourceOf = (image) => {
        if (image instanceof ImageBitmap) { if (!image.$canvas) throw new DOMException("The image source is detached", "InvalidStateError"); return image.$canvas; }
        if (image instanceof HTMLCanvasElement) { if (!image.width || !image.height) throw new DOMException(NEVER, "InvalidStateError"); if (image.$kind) n.webglCopied(image); return image; }
        if (image instanceof HTMLImageElement) return image;
        if (image instanceof HTMLVideoElement) return image;
        throw new TypeError("The provided value is not of type '(CSSImageValue or HTMLCanvasElement or HTMLImageElement or HTMLVideoElement or ImageBitmap or OffscreenCanvas or SVGImageElement or VideoFrame)'.");
    };

    class CanvasGradient {
        constructor(kind, points) { this.$data = [kind, ...points]; this.$stops = []; }
        addColorStop(offset, text) {
            offset = num(offset, "addColorStop");
            if (offset < 0 || offset > 1) throw new DOMException(`The provided value (${offset}) is outside the range (0.0, 1.0).`, "IndexSizeError");
            const c = color(String(text)); if (!c) throw new DOMException(`The value provided ('${text}') could not be parsed as a color.`, "SyntaxError");
            // Equal offsets keep their order
            let i = this.$stops.length; while (i && this.$stops[i - 1][0] > offset) i--;
            this.$stops.splice(i, 0, [offset, c[0], c[1], c[2], c[3]]);
        }
    }
    const patterns = new FinalizationRegistry((id) => n.canvasForget(id));
    class CanvasPattern {
        constructor(id, repeat) { this.$id = id; this.$repeat = repeat; this.$matrix = IDENTITY; patterns.register(this, id); }
        setTransform(m) { this.$matrix = matrixOf(m); }
    }
    class TextMetrics { constructor(o) { Object.assign(this, o); } }
    class ImageData {
        constructor(a, b, c) {
            if (typeof a === "number") { a = Math.abs(Math.trunc(a)); b = Math.abs(Math.trunc(b)); if (!a || !b) throw new DOMException("The source width or height is zero or not a number.", "IndexSizeError"); this.width = a; this.height = b; this.data = new Uint8ClampedArray(a * b * 4); }
            else {
                if (a.length % 4 || !a.length) throw new DOMException("The input data length is not a multiple of 4.", "InvalidStateError");
                if (a.length / 4 % b || (c !== undefined && a.length / 4 / b !== c)) throw new DOMException("The input data length is not equal to (4 * width * height).", "IndexSizeError");
                this.data = a; this.width = b; this.height = a.length / 4 / b;
            }
            this.colorSpace = "srgb";
        }
    }

    // ---- Building paths, shared by Path2D and the context ----
    // `$op(count)` makes room, then the numbers follow
    const radiiOf = (r) => {
        const list = (r === undefined ? [0] : typeof r === "object" && r !== null && Symbol.iterator in r ? [...r] : [r]).map((v) => (typeof v === "object" ? v.x ?? 0 : +v));
        if (list.length < 1 || list.length > 4) throw new RangeError(`${list.length} radii provided. Between one and four radii are necessary.`);
        if (list.some((v) => v < 0)) throw new RangeError("Radius value is negative.");
        const [a, b = a, c = a, d = b] = list; return [a, b, c, d];
    };
    const paths = {
        moveTo(x, y) { this.$op(3); ops[at++] = 4; ops[at++] = x; ops[at++] = y; },
        lineTo(x, y) { this.$op(3); ops[at++] = 5; ops[at++] = x; ops[at++] = y; },
        bezierCurveTo(a, b, c, d, x, y) { this.$op(7); ops[at++] = 6; ops[at++] = a; ops[at++] = b; ops[at++] = c; ops[at++] = d; ops[at++] = x; ops[at++] = y; },
        quadraticCurveTo(a, b, x, y) { this.$op(5); ops[at++] = 7; ops[at++] = a; ops[at++] = b; ops[at++] = x; ops[at++] = y; },
        closePath() { this.$op(1); ops[at++] = 8; },
        arc(x, y, r, from, to, back = false) { this.ellipse(x, y, r, r, 0, from, to, back); },
        arcTo(a, b, x, y, r) { if (r < 0) throw new DOMException(`The radius provided (${r}) is negative.`, "IndexSizeError"); this.$op(6); ops[at++] = 10; ops[at++] = a; ops[at++] = b; ops[at++] = x; ops[at++] = y; ops[at++] = r; },
        ellipse(x, y, rx, ry, turn, from, to, back = false) {
            if (rx < 0 || ry < 0) throw new DOMException(`The radius provided (${rx < 0 ? rx : ry}) is negative.`, "IndexSizeError");
            this.$op(9); ops[at++] = 11; ops[at++] = x; ops[at++] = y; ops[at++] = rx; ops[at++] = ry; ops[at++] = turn; ops[at++] = from; ops[at++] = to; ops[at++] = back ? 1 : 0;
        },
        rect(x, y, w, h) { this.$op(5); ops[at++] = 12; ops[at++] = x; ops[at++] = y; ops[at++] = w; ops[at++] = h; },
        roundRect(x, y, w, h, r) { const [a, b, c, d] = radiiOf(r); this.$op(9); ops[at++] = 13; ops[at++] = x; ops[at++] = y; ops[at++] = w; ops[at++] = h; ops[at++] = a; ops[at++] = b; ops[at++] = c; ops[at++] = d; },
    };
    // A Path2D keeps its own list of numbers
    class Path2D {
        constructor(from) { this.$list = from instanceof Path2D ? from.$list.slice() : from === undefined ? [] : n.svgPath(String(from)); }
        addPath(path, m) { this.$list.push(45, ...matrixOf(m)); for (const v of path.$list) this.$list.push(v); this.$list.push(46); }
    }
    for (const name of Object.keys(paths)) {
        Path2D.prototype[name] = { [name](...args) {
            // Behind what is already there, then moved to the list
            if (at + 16 > SIZE) send();
            const start = at, list = this.$list;
            try { paths[name].apply(recorder, args); for (let i = start; i < at; i++) list.push(ops[i]); } finally { at = start; }
        } }[name];
    }
    const recorder = { __proto__: paths, $op() {} };

    // ---- The context ----
    const START = { m: IDENTITY, fill: "#000000", stroke: "#000000", lineWidth: 1, lineCap: "butt", lineJoin: "miter", miterLimit: 10, dash: [], lineDashOffset: 0, globalAlpha: 1, globalCompositeOperation: "source-over", shadowColor: "rgba(0, 0, 0, 0)", shadowBlur: 0, shadowOffsetX: 0, shadowOffsetY: 0, font: "10px sans-serif", textAlign: "start", textBaseline: "alphabetic", direction: "inherit", letterSpacing: "0px", wordSpacing: "0px", fontKerning: "auto", fontStretch: "normal", fontVariantCaps: "normal", textRendering: "auto", imageSmoothingEnabled: true, imageSmoothingQuality: "low", filter: "none" };
    const WEIGHTS = { normal: 400, bold: 700, bolder: 700, lighter: 300 };
    const SIZES = { px: 1, pt: 4 / 3, pc: 16, in: 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6, em: 10, rem: 16, "%": 0.1 };
    const fonts = new Map();
    // `italic bold 12px/1.5 "Noto Sans", serif`
    const parseFont = (text) => {
        if (fonts.has(text)) return fonts.get(text);
        const m = /^\s*((?:[a-z0-9.-]+\s+)*?)([\d.]+)(px|pt|pc|in|cm|mm|q|em|rem|%)(?:\s*\/\s*[\d.]*[a-z%]*)?\s+(\S.*?)\s*$/i.exec(text);
        let font = null;
        if (m) {
            font = { size: m[2] * SIZES[m[3].toLowerCase()], weight: 400, italic: false, family: m[4] };
            for (const word of m[1].toLowerCase().split(/\s+/).filter(Boolean)) {
                if (word === "italic" || word === "oblique") font.italic = true;
                else if (word in WEIGHTS) font.weight = WEIGHTS[word];
                else if (/^\d+$/.test(word)) font.weight = +word;
                else if (!/^(small-caps|(ultra-|extra-|semi-)?(condensed|expanded))$/.test(word)) { font = null; break; }
            }
            if (font) font.text = `${font.italic ? "italic " : ""}${font.weight === 400 ? "" : font.weight === 700 ? "bold " : font.weight + " "}${font.size}px ${font.family}`;
        }
        if (fonts.size > 512) fonts.clear();
        fonts.set(text, font); return font;
    };

    class CanvasRenderingContext2D {
        constructor(canvas, options) { this.canvas = canvas; this.$alpha = options?.alpha !== false; n.canvasStart(canvas.$); this.$clear(); }
        $clear() { this.$s = { ...START }; this.$stack = []; this.$images = null; this.$fillSent = this.$strokeSent = undefined; if (!this.$alpha) { this.fillRect(0, 0, 1e6, 1e6); } }
        $op(count) { need(this.canvas, count); }
        reset() { n.canvasReset(this.canvas.$); if (owner === this.canvas) { owner = null; at = 0; texts = []; } this.$clear(); }
        getContextAttributes() { return { alpha: this.$alpha, colorSpace: "srgb", desynchronized: false, willReadFrequently: false }; }
        isContextLost() { return false; }

        save() { this.$stack.push(this.$s); this.$s = { ...this.$s }; this.$op(1); ops[at++] = 0; }
        restore() { const s = this.$stack.pop(); if (!s) return; this.$s = s; this.$fillSent = this.$strokeSent = undefined; this.$op(1); ops[at++] = 1; }

        // Transforms
        $set(m) { this.$s.m = m; this.$op(7); ops[at++] = 2; for (let i = 0; i < 6; i++) ops[at++] = m[i]; }
        $by(m) { for (const v of m) if (!Number.isFinite(v)) return; this.$set(multiply(this.$s.m, m)); }
        scale(x, y) { this.$by([+x, 0, 0, +y, 0, 0]); }
        translate(x, y) { this.$by([1, 0, 0, 1, +x, +y]); }
        rotate(a) { const c = Math.cos(a), s = Math.sin(a); this.$by([c, s, -s, c, 0, 0]); }
        transform(a, b, c, d, e, f) { this.$by([+a, +b, +c, +d, +e, +f]); }
        setTransform(a, b, c, d, e, f) { const m = arguments.length < 2 ? matrixOf(a) : [+a, +b, +c, +d, +e, +f]; if (m.every(Number.isFinite)) this.$set(m); }
        resetTransform() { this.$set(IDENTITY); }
        getTransform() { return new DOMMatrix(this.$s.m); }

        // Colours, gradients and patterns are sent when they are used
        $paint(line) {
            const v = line ? this.$s.stroke : this.$s.fill, key = line ? "$strokeSent" : "$fillSent", [solid, shaded, tiled] = line ? [23, 47, 48] : [20, 21, 22];
            if (typeof v === "string") {
                if (this[key] === v) return; this[key] = v;
                const c = color(v); this.$op(5); ops[at++] = solid; ops[at++] = c[0]; ops[at++] = c[1]; ops[at++] = c[2]; ops[at++] = c[3];
            } else if (v instanceof CanvasGradient) {
                this[key] = undefined; const stops = v.$stops.slice(0, 1000);
                this.$op(9 + stops.length * 5); ops[at++] = shaded; for (let i = 0; i < 7; i++) ops[at++] = v.$data[i] ?? 0; ops[at++] = stops.length;
                for (const s of stops) for (const x of s) ops[at++] = x;
            } else {
                this[key] = undefined; this.$op(9); ops[at++] = tiled; ops[at++] = v.$id; ops[at++] = v.$repeat; for (const x of v.$matrix) ops[at++] = x;
            }
        }
        createLinearGradient(...p) { return new CanvasGradient(0, p.slice(0, 4).map((v) => num(v, "createLinearGradient"))); }
        createRadialGradient(...p) { p = p.slice(0, 6).map((v) => num(v, "createRadialGradient")); if (p[2] < 0 || p[5] < 0) throw new DOMException("The radius provided is less than 0.", "IndexSizeError"); return new CanvasGradient(1, p); }
        createConicGradient(...p) { return new CanvasGradient(2, p.slice(0, 3).map((v) => num(v, "createConicGradient"))); }
        createPattern(image, how) {
            const repeat = { "": 3, null: 3, repeat: 3, "repeat-x": 1, "repeat-y": 2, "no-repeat": 0 }[how];
            if (repeat === undefined) throw new DOMException(`The provided type ('${how}') is not one of 'repeat', 'no-repeat', 'repeat-x', or 'repeat-y'.`, "SyntaxError");
            const source = sourceOf(image); send(); const id = n.canvasPattern(source.$);
            return id < 0 ? null : new CanvasPattern(id, repeat);
        }

        // Shapes
        beginPath() { this.$op(1); ops[at++] = 3; }
        $rect(op, x, y, w, h) { this.$op(5); ops[at++] = op; ops[at++] = x; ops[at++] = y; ops[at++] = w; ops[at++] = h; }
        fillRect(x, y, w, h) { this.$paint(false); this.$rect(17, x, y, w, h); }
        strokeRect(x, y, w, h) { this.$paint(true); this.$rect(18, x, y, w, h); }
        clearRect(x, y, w, h) { this.$rect(19, x, y, w, h); }
        // A Path2D goes between two marks: Rust puts it in place of the path for one operation
        $with(path, op, rule) {
            const list = path?.$list;
            if (list) {
                if (list.length + 8 > SIZE) { send(); n.canvasPath(this.canvas.$, list); this.$op(3); ops[at++] = 41; }
                else { this.$op(list.length + 4); ops[at++] = 40; ops[at++] = list.length; for (let i = 0; i < list.length; i++) ops[at++] = list[i]; }
            } else this.$op(2);
            ops[at++] = op; ops[at++] = rule === "evenodd" ? 1 : 0;
        }
        fill(a, b) { const p = a instanceof Path2D ? a : null; this.$paint(false); this.$with(p, 14, p ? b : a); }
        stroke(p) { this.$paint(true); this.$with(p, 15); }
        clip(a, b) { const p = a instanceof Path2D ? a : null; this.$with(p, 16, p ? b : a); }
        isPointInPath(a, b, c, d) { const p = a instanceof Path2D ? a : null; if (!p) [b, c, d] = [a, b, c]; send(); return n.canvasHit(this.canvas.$, p?.$list ?? null, +b, +c, d === "evenodd", false); }
        isPointInStroke(a, b, c) { const p = a instanceof Path2D ? a : null; if (!p) [b, c] = [a, b]; send(); return n.canvasHit(this.canvas.$, p?.$list ?? null, +b, +c, false, true); }
        drawFocusIfNeeded() {}

        drawImage(image, ...a) {
            const source = sourceOf(image);
            // The same picture is looked up once per list of operations; canvases may have changed
            const plain = source instanceof HTMLImageElement;
            let known = plain && owner === this.canvas && this.$images?.texts === texts ? this.$images.map.get(source) : undefined;
            if (!known) {
                if (!plain) send();
                this.$op(10); known = n.canvasImage(source.$);
                if (this.$images?.texts !== texts) this.$images = { texts, map: new Map() };
                if (plain) this.$images.map.set(source, known);
            }
            const [index, w, h] = known;
            if (index < 0) return;
            if (a.length === 2) a = [0, 0, w, h, a[0], a[1], w, h]; else if (a.length === 4) a = [0, 0, w, h, ...a];
            else if (a.length !== 8) throw new TypeError(`Failed to execute 'drawImage': ${a.length + 1} arguments given`);
            const before = texts; this.$op(10);
            // The list was sent in between, and the picture with it
            if (texts !== before) return this.drawImage(image, ...a);
            ops[at++] = 33; ops[at++] = index; for (let i = 0; i < 8; i++) ops[at++] = a[i];
        }

        // Text
        $text(op, text, x, y, max) { this.$paint(op === 36); this.$op(5); ops[at++] = op; ops[at++] = texts.push(String(text)) - 1; ops[at++] = x; ops[at++] = y; ops[at++] = max === undefined ? NaN : max; }
        fillText(text, x, y, max) { this.$text(35, text, x, y, max); }
        strokeText(text, x, y, max) { this.$text(36, text, x, y, max); }
        measureText(text) {
            this.$op(1); send(); const [width, up, down, left, right, top, bottom, hanging, middle] = n.canvasMeasure(this.canvas.$, String(text));
            return new TextMetrics({ width, actualBoundingBoxLeft: left, actualBoundingBoxRight: right, fontBoundingBoxAscent: top, fontBoundingBoxDescent: bottom, actualBoundingBoxAscent: up, actualBoundingBoxDescent: down, emHeightAscent: top, emHeightDescent: bottom, hangingBaseline: hanging, alphabeticBaseline: middle, ideographicBaseline: -bottom });
        }
        get font() { return this.$s.font; }
        set font(text) { const f = parseFont(String(text)); if (!f) return; this.$s.font = f.text; this.$op(5); ops[at++] = 37; ops[at++] = texts.push(f.family) - 1; ops[at++] = f.size; ops[at++] = f.weight; ops[at++] = f.italic ? 1 : 0; }

        // Pixels
        createImageData(a, b) { return a instanceof ImageData ? new ImageData(a.width, a.height) : new ImageData(a, b); }
        getImageData(x, y, w, h) {
            [x, y, w, h] = [x, y, w, h].map(Math.trunc); if (!w || !h) throw new DOMException(`The source ${w ? "height" : "width"} is 0.`, "IndexSizeError");
            if (w < 0) { x += w; w = -w; } if (h < 0) { y += h; h = -h; }
            this.$op(1); send(); return new ImageData(new Uint8ClampedArray(n.canvasRead(this.canvas.$, x, y, w, h)), w, h);
        }
        putImageData(image, x, y, px = 0, py = 0, pw = image.width, ph = image.height) {
            [x, y, px, py, pw, ph] = [x, y, px, py, pw, ph].map(Math.trunc);
            if (pw < 0) { px += pw; pw = -pw; } if (ph < 0) { py += ph; ph = -ph; } if (px < 0) { pw += px; px = 0; } if (py < 0) { ph += py; py = 0; }
            pw = Math.min(pw, image.width - px); ph = Math.min(ph, image.height - py); if (pw <= 0 || ph <= 0) return;
            this.$op(1); send(); n.canvasChanged(); const d = image.data;
            n.canvasWrite(this.canvas.$, d.byteLength === d.buffer.byteLength ? d.buffer : d.slice().buffer, image.width, [x, y, px, py, pw, ph]);
        }

        setLineDash(list) { list = [...list].map(Number); if (list.some((v) => !Number.isFinite(v) || v < 0)) return; if (list.length % 2) list = [...list, ...list]; this.$s.dash = list; const l = list.slice(0, 1000); this.$op(2 + l.length); ops[at++] = 28; ops[at++] = l.length; for (const v of l) ops[at++] = v; }
        getLineDash() { return this.$s.dash.slice(); }
    }
    for (const [name, f] of Object.entries(paths)) Object.defineProperty(CanvasRenderingContext2D.prototype, name, { value: f, writable: true, configurable: true });

    const P = CanvasRenderingContext2D.prototype;
    const property = (name, set) => Object.defineProperty(P, name, { get() { return this.$s[name]; }, set, enumerable: true, configurable: true });
    const one = function (op, value) { this.$op(2); ops[at++] = op; ops[at++] = value; };
    for (const [name, key] of [["fillStyle", "fill"], ["strokeStyle", "stroke"]])
        Object.defineProperty(P, name, { get() { return this.$s[key]; }, set(v) { if (v instanceof CanvasGradient || v instanceof CanvasPattern) this.$s[key] = v; else { const c = color(String(v)); if (c) this.$s[key] = c[4]; } }, enumerable: true, configurable: true });
    const number = (name, op, valid) => property(name, function (v) { v = +v; if (Number.isFinite(v) && valid(v)) { this.$s[name] = v; one.call(this, op, v); } });
    number("lineWidth", 24, (v) => v > 0); number("miterLimit", 27, (v) => v > 0); number("lineDashOffset", 29, () => true); number("globalAlpha", 30, (v) => v >= 0 && v <= 1);
    const choice = (name, op, values) => property(name, function (v) { const i = values.get(v); if (i !== undefined) { this.$s[name] = v; one.call(this, op, i); } });
    choice("lineCap", 25, CAPS); choice("lineJoin", 26, JOINS); choice("textAlign", 38, ALIGNS); choice("textBaseline", 39, BASELINES);
    property("direction", function (v) { if (["ltr", "rtl", "inherit"].includes(v)) { this.$s.direction = v; one.call(this, 42, v === "rtl" || (v === "inherit" && this.canvas.isConnected && getComputedStyle(this.canvas).direction === "rtl") ? 1 : 0); } });
    property("globalCompositeOperation", function (v) { v = String(v); this.$op(2); if (!n.canvasBlend(v)) return; this.$s.globalCompositeOperation = v; ops[at++] = 31; ops[at++] = texts.push(v) - 1; });
    property("imageSmoothingEnabled", function (v) { this.$s.imageSmoothingEnabled = !!v; one.call(this, 34, v ? 1 : 0); });
    const shadow = function () { const s = this.$s, c = color(s.shadowColor); this.$op(8); ops[at++] = 32; for (let i = 0; i < 4; i++) ops[at++] = c[i]; ops[at++] = s.shadowBlur; ops[at++] = s.shadowOffsetX; ops[at++] = s.shadowOffsetY; };
    property("shadowColor", function (v) { const c = color(String(v)); if (c) { this.$s.shadowColor = c[4]; shadow.call(this); } });
    for (const name of ["shadowBlur", "shadowOffsetX", "shadowOffsetY"]) property(name, function (v) { v = +v; if (Number.isFinite(v) && (v >= 0 || name !== "shadowBlur")) { this.$s[name] = v; shadow.call(this); } });
    for (const [name, op] of [["letterSpacing", 43], ["wordSpacing", 44]]) property(name, function (v) { const m = /^(-?[\d.]+)px$/.exec(v); if (m) { this.$s[name] = v; one.call(this, op, +m[1]); } });
    property("filter", function (v) { this.$s.filter = String(v); if (v !== "none") n.warnOnce("CanvasRenderingContext2D.filter is not supported"); });
    for (const name of ["fontKerning", "fontStretch", "fontVariantCaps", "textRendering", "imageSmoothingQuality"]) property(name, function (v) { this.$s[name] = String(v); });

    // ---- Canvases without a place in the page ----
    class ImageBitmap { constructor(canvas) { this.$canvas = canvas; } get width() { return this.$canvas?.width ?? 0; } get height() { return this.$canvas?.height ?? 0; } close() { this.$canvas = null; } }
    const newCanvas = (w, h) => { const c = document.createElement("canvas"); c.width = w; c.height = h; return c; };
    class OffscreenCanvas { constructor(w, h) { return newCanvas(w, h); } static [Symbol.hasInstance](v) { return v instanceof HTMLCanvasElement; } }
    HTMLCanvasElement.prototype.convertToBlob = function (o) { return new Promise((ok) => this.toBlob(ok, o?.type)); };
    HTMLCanvasElement.prototype.transferToImageBitmap = function () { const c = newCanvas(this.width, this.height); c.getContext("2d").drawImage(this, 0, 0); if (!this.$kind) this.getContext("2d").reset(); return new ImageBitmap(c); };
    const createImageBitmap = async (source, ...a) => {
        const options = typeof a.at(-1) === "object" ? a.pop() : {};
        if (source instanceof Blob) { const i = new Image(); i.src = URL.createObjectURL(source); await i.decode().catch(() => { throw new DOMException("The source image could not be decoded.", "InvalidStateError"); }); source = i; }
        let w = source.naturalWidth ?? source.width, h = source.naturalHeight ?? source.height;
        const [x, y, sw, sh] = a.length === 4 ? a : [0, 0, w, h];
        w = options.resizeWidth ?? (options.resizeHeight ? Math.round(sw * options.resizeHeight / sh) : Math.abs(sw)); h = options.resizeHeight ?? (options.resizeWidth ? Math.round(sh * options.resizeWidth / sw) : Math.abs(sh));
        const c = newCanvas(w, h), x2d = c.getContext("2d");
        if (options.imageOrientation === "flipY") x2d.transform(1, 0, 0, -1, 0, h);
        if (source instanceof ImageData) { const t = newCanvas(source.width, source.height); t.getContext("2d").putImageData(source, 0, 0); source = t; }
        x2d.drawImage(source, x, y, sw, sh, 0, 0, w, h);
        return new ImageBitmap(c);
    };
    for (const [name, value] of Object.entries({ CanvasRenderingContext2D, CanvasGradient, CanvasPattern, TextMetrics, ImageData, Path2D, ImageBitmap, OffscreenCanvas, createImageBitmap }))
        Object.defineProperty(g, name, { value, writable: true, configurable: true });
})();

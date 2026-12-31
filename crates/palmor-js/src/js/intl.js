// `Intl` for the languages in intl-data.json (made by tools/intl-data.mjs from the ICU library), loaded when
// a page first formats something. Other languages are written like English. Time zones: the local one, UTC and offsets.
(function () {
    const { data: DATA, language: LOCAL, warn } = globalThis.__blitz_intl, TAGS = Object.keys(DATA);
    // The best language that we know for a request like "pt-PT"
    const known = (tag) => {
        const low = String(tag).toLowerCase(), base = low.split("-")[0];
        return TAGS.find((t) => t.toLowerCase() === low) ?? TAGS.find((t) => t.toLowerCase().split("-")[0] === base);
    };
    const tags = (l) => (l === undefined ? [] : Array.isArray(l) ? l : [l]).map((t) => {
        t = String(t instanceof Locale ? t.toString() : t);
        if (!/^[a-z]{2,8}([-_][a-z0-9]{1,8})*$/i.test(t)) throw new RangeError(`Incorrect locale information provided`);
        return t.split(/[-_]/).map((p, i) => i === 0 ? p.toLowerCase() : p.length === 2 ? p.toUpperCase() : p.length === 4 ? p[0].toUpperCase() + p.slice(1).toLowerCase() : p).join("-");
    });
    class Base {
        constructor(l, o) {
            const wanted = tags(l), found = wanted.find(known) ?? (known(LOCAL) ? LOCAL : "en-US");
            Object.defineProperty(this, "$l", { value: { locale: found.replace(/-u-.*/i, ""), d: DATA[known(found)], o: { ...o } } });
        }
        resolvedOptions() { return { locale: this.$l.locale, ...this.$l.o }; }
        static supportedLocalesOf(l) { return tags(l).filter(known); }
    }
    const join = (parts) => parts.map((p) => p.value).join("");
    const one = (v, all, name, fallback) => { if (v === undefined) return fallback; v = String(v); if (!all.split(" ").includes(v)) throw new RangeError(`Value ${v} out of range for Intl options property ${name}`); return v; };
    const whole = (v, min, max, name, fallback) => { if (v === undefined) return fallback; v = Number(v); if (!(v >= min && v <= max)) throw new RangeError(`${name} value is out of range.`); return Math.floor(v); };

    // ---- Numbers ----

    // The shortest digits of a number, and where the point is: 0.DIGITS × 10^point
    const decimal = (v) => {
        if (typeof v === "bigint") { const s = String(v < 0n ? -v : v); return [s === "0" ? "" : s, s === "0" ? 0 : s.length]; }
        if (v === 0) return ["", 0];
        const [m, e] = Math.abs(v).toExponential().split("e"); return [m.replace(".", ""), Number(e) + 1];
    };
    // Keep `count` digits, 5 goes up
    const cut = ([s, point], count) => {
        if (count >= s.length) return [s, point];
        if (count < 0) return ["", 0];
        const up = s[count] >= "5"; let kept = s.slice(0, count);
        if (up) { let i = count - 1; while (i >= 0 && kept[i] === "9") i--; kept = i < 0 ? "1" : kept.slice(0, i) + (Number(kept[i]) + 1); if (i < 0) point++; }
        kept = kept.replace(/0+$/, ""); return kept ? [kept, point] : ["", 0];
    };
    const UNITS = { celsius: "°C", fahrenheit: "°F", percent: "%", bit: "bit", byte: "byte", kilobyte: "kB", megabyte: "MB", gigabyte: "GB", terabyte: "TB", meter: "m", centimeter: "cm", millimeter: "mm", kilometer: "km", gram: "g", kilogram: "kg", liter: "L", milliliter: "mL", second: "sec", minute: "min", hour: "hr", day: "day", millisecond: "ms", "kilometer-per-hour": "km/h", "mile-per-hour": "mph", mile: "mi", foot: "ft", inch: "in", pound: "lb" };
    class NumberFormat extends Base {
        constructor(l, options) {
            super(l, options); const o = this.$l.o, given = options ?? {};
            o.style = one(o.style, "decimal percent currency unit", "style", "decimal"); o.notation = one(o.notation, "standard scientific engineering compact", "notation", "standard");
            if (o.style === "currency") { if (o.currency === undefined) throw new TypeError("Currency code is required with currency style."); o.currency = String(o.currency).toUpperCase(); if (!/^[A-Z]{3}$/.test(o.currency)) throw new RangeError(`Invalid currency code : ${o.currency}`); o.currencyDisplay ??= "symbol"; }
            if (o.style === "unit" && o.unit === undefined) throw new TypeError("Unit is required with unit style.");
            o.signDisplay = one(o.signDisplay, "auto never always exceptZero negative", "signDisplay", "auto");
            o.minimumIntegerDigits = whole(o.minimumIntegerDigits, 1, 21, "minimumIntegerDigits", 1);
            const money = o.style === "currency" ? /^(JPY|KRW|VND|CLP|ISK|HUF)$/.test(o.currency) && o.currency !== "HUF" ? 0 : 2 : null;
            if (given.minimumSignificantDigits !== undefined || given.maximumSignificantDigits !== undefined) {
                o.minimumSignificantDigits = whole(o.minimumSignificantDigits, 1, 21, "minimumSignificantDigits", 1);
                o.maximumSignificantDigits = whole(o.maximumSignificantDigits, o.minimumSignificantDigits, 21, "maximumSignificantDigits", 21);
            } else {
                const min = whole(o.minimumFractionDigits, 0, 100, "minimumFractionDigits"), max = whole(o.maximumFractionDigits, 0, 100, "maximumFractionDigits");
                this.$l.short = o.notation === "compact" && min === undefined && max === undefined;
                const low = o.notation === "compact" ? 0 : money ?? 0, high = o.notation === "compact" ? 0 : money ?? (o.style === "percent" ? 0 : 3);
                if (min !== undefined && max !== undefined && min > max) throw new RangeError("maximumFractionDigits value is out of range.");
                o.minimumFractionDigits = min ?? Math.min(low, max ?? low); o.maximumFractionDigits = max ?? Math.max(high, min ?? 0);
            }
            this.$f = (v) => this.format(v); Object.defineProperty(this, "$f", { enumerable: false });
        }
        // Methods are often passed on without the object: `values.map(format.format)`
        get format() { const f = (v) => join(parts(this.$l, v)); Object.defineProperty(this, "format", { value: f }); return f; }
        formatToParts(v) { return parts(this.$l, v); }
        formatRange(a, b) { a = this.format(a); b = this.format(b); return a === b ? `~${a}` : `${a}–${b}`; }
    }
    const digits = ({ o, short }, value) => {
        if (o.maximumSignificantDigits) return cut(value, o.maximumSignificantDigits);
        if (short) return cut(value, Math.max(2, value[1]));
        return cut(value, value[1] + o.maximumFractionDigits);
    };
    function parts(l, v) {
        const { o, d } = l; v = typeof v === "bigint" ? v : typeof v === "string" && /^-?\d{16,}$/.test(v) ? BigInt(v) : Number(v);
        const out = [], negative = v < 0 || Object.is(v, -0); let zero = false;
        if (v !== v) out.push({ type: "nan", value: d.n[5] });
        else if (v === Infinity || v === -Infinity) out.push({ type: "infinity", value: "∞" });
        else {
            let n = decimal(v), after = null, exponent = null; if (o.style === "percent" && n[0]) n = [n[0], n[1] + 2];
            if (o.notation === "compact" && n[0]) {
                // Rounding can reach the next name: 999,999 is 1M
                for (let turn = 0, size = n[1]; turn < 2; turn++) {
                    const [zeros, name] = size > 3 ? d.k[Math.min(size, 15) - 4] : [0, ""];
                    const r = digits(l, [n[0], n[1] - zeros]); if (turn === 0 && r[1] + zeros > size) { size = r[1] + zeros; continue; }
                    n = r; after = name; break;
                }
            } else if (/^[se]/.test(o.notation) && o.notation !== "standard") { const e = n[0] ? n[1] - 1 : 0, step = o.notation === "engineering" ? Math.floor(e / 3) * 3 : e; exponent = step; n = digits(l, [n[0], n[1] - step]); if (n[1] > (o.notation === "engineering" ? 3 : 1)) { exponent += o.notation === "engineering" ? 3 : 1; n = [n[0], 1]; } }
            else n = digits(l, n);
            const [s, point] = n; zero = !s;
            let int = point > 0 ? s.slice(0, point).padEnd(point, "0") : "", fraction = point >= 0 ? s.slice(point) : "0".repeat(-point) + s;
            if (o.minimumSignificantDigits) { const have = zero ? 1 : int.length + (int ? fraction.length : s.length); if (have < o.minimumSignificantDigits) fraction += "0".repeat(o.minimumSignificantDigits - have); }
            else fraction = fraction.padEnd(o.minimumFractionDigits, "0");
            int = (int || "0").padStart(o.minimumIntegerDigits, "0");
            const g = o.useGrouping, least = g === "min2" || (g !== "always" && g !== true && (o.notation === "compact" || !d.n[2])) ? 5 : 4;
            if (g === false || g === "false" || int.length < least || !d.n[1]) out.push({ type: "integer", value: int });
            else int.replace(/\B(?=(\d{3})+$)/g, " ").split(" ").forEach((value, i) => { if (i) out.push({ type: "group", value: d.n[1] }); out.push({ type: "integer", value }); });
            if (fraction) out.push({ type: "decimal", value: d.n[0] }, { type: "fraction", value: fraction });
            if (exponent !== null) out.push({ type: "exponentSeparator", value: "E" }, ...(exponent < 0 ? [{ type: "exponentMinusSign", value: "-" }] : []), { type: "exponentInteger", value: String(Math.abs(exponent)) });
            if (after) { const [, space, name] = /^(\s*)(.*)$/.exec(after); if (space) out.push({ type: "literal", value: space }); out.push({ type: "compact", value: name }); }
        }
        const around = (shape, mark, value, type) => { const [before, behind] = shape.split("0"); const add = (s, list) => { for (const p of s.split(mark)) { if (p) list.push({ type: "literal", value: p }); list.push({ type, value }); } list.pop(); }; const a = [], b = []; if (before) add(before, a); if (behind) add(behind, b); out.unshift(...a); out.push(...b); };
        if (o.style === "percent") around(d.p, "%", "%", "percentSign");
        if (o.style === "currency") {
            const sign = o.currencyDisplay === "code" || o.currencyDisplay === "name" ? o.currency : o.currencyDisplay === "narrowSymbol" ? { USD: "$", CAD: "$", AUD: "$", CNY: "¥", JPY: "¥", RUB: "₽", UAH: "₴", TRY: "₺", PLN: "zł", CZK: "Kč", SEK: "kr" }[o.currency] ?? d.m[o.currency] ?? o.currency : d.m[o.currency] ?? o.currency;
            around(/^\$0/.test(d.c) && /[A-Z]$/.test(sign) ? "$\u00a00" : d.c, "$", sign, "currency");
        }
        if (o.style === "unit") { const name = UNITS[o.unit] ?? o.unit; if (!/^[°%]/.test(name)) out.push({ type: "literal", value: o.unitDisplay === "narrow" ? "" : " " }); out.push({ type: "unit", value: name }); }
        const s = o.signDisplay, minus = negative && s !== "never" && !(zero && (s === "exceptZero" || s === "negative")), plus = !negative && (s === "always" || (s === "exceptZero" && !zero && v === v));
        if (minus && o.style === "currency" && d.n[4]) out.splice(out.findIndex((p) => p.type === "integer"), 0, { type: "minusSign", value: d.n[3] });
        else if (minus) out.unshift({ type: "minusSign", value: d.n[3] }); else if (plus) out.unshift({ type: "plusSign", value: "+" });
        return out;
    }

    // ---- Plurals, lists, distances in time ----

    const CARDINAL = {
        one: (n) => n === 1, french: (n) => n >= 0 && n < 2, none: () => false,
        slavic: (n) => { if (n % 1) return "other"; const a = n % 10, b = n % 100; return a === 1 && b !== 11 ? "one" : a >= 2 && a <= 4 && !(b >= 12 && b <= 14) ? "few" : "many"; },
        polish: (n) => { if (n % 1) return "other"; const a = n % 10, b = n % 100; return n === 1 ? "one" : a >= 2 && a <= 4 && !(b >= 12 && b <= 14) ? "few" : "many"; },
        czech: (n) => n % 1 ? "many" : n === 1 ? "one" : n >= 2 && n <= 4 ? "few" : "other",
    };
    const RULE = { fr: "french", pt: "french", ru: "slavic", uk: "slavic", pl: "polish", cs: "czech", ja: "none", zh: "none", ko: "none" };
    class PluralRules extends Base {
        constructor(l, o) { super(l, o); this.$l.o.type = one(o?.type, "cardinal ordinal", "type", "cardinal"); }
        select(v) {
            const n = Math.abs(Number(v)), { locale, o } = this.$l, base = locale.split("-")[0];
            if (o.type === "ordinal") { if (base !== "en") return "other"; const a = n % 10, b = n % 100; return a === 1 && b !== 11 ? "one" : a === 2 && b !== 12 ? "two" : a === 3 && b !== 13 ? "few" : "other"; }
            // "1.0" is not "1"
            if (o.minimumFractionDigits > 0 && /^(one|slavic|polish)$/.test(RULE[base] ?? "one")) return "other";
            const r = CARDINAL[RULE[base] ?? "one"](n); return typeof r === "string" ? r : r ? "one" : "other";
        }
    }
    class RelativeTimeFormat extends Base {
        constructor(l, o) { super(l, o); this.$l.o.numeric = one(o?.numeric, "always auto", "numeric", "always"); this.$l.o.style ??= "long"; this.$l.p = new PluralRules(this.$l.locale); this.$l.n = new NumberFormat(this.$l.locale); }
        formatToParts(v, unit) {
            v = Number(v); unit = String(unit).replace(/s$/, ""); const u = this.$l.d.r[unit]; if (!u) throw new RangeError(`Invalid unit argument for format() '${unit}'`);
            if (!Number.isFinite(v)) throw new RangeError("Invalid time value");
            if (this.$l.o.numeric === "auto" && u[2][v] !== undefined && !Object.is(v, -0)) return [{ type: "literal", value: u[2][v] }];
            const t = u[v < 0 || Object.is(v, -0) ? 0 : 1], text = typeof t === "string" ? t : t[this.$l.p.select(v)] ?? t.other, [a, b] = text.split("0");
            return [...(a ? [{ type: "literal", value: a }] : []), ...this.$l.n.formatToParts(Math.abs(v)).map((p) => ({ ...p, unit })), ...(b ? [{ type: "literal", value: b }] : [])];
        }
        format(v, unit) { return join(this.formatToParts(v, unit)); }
    }
    class ListFormat extends Base {
        constructor(l, o) { super(l, o); this.$l.o.type = one(o?.type, "conjunction disjunction unit", "type", "conjunction"); this.$l.o.style ??= "long"; }
        formatToParts(items) {
            const list = Array.from(items, (value) => { if (typeof value !== "string") throw new TypeError("Iterable yielded " + String(value) + " which is not a string"); return { type: "element", value }; }), type = this.$l.o.type;
            const [two, more, last] = type === "unit" ? [", ", ", ", ", "] : this.$l.d.l[type === "disjunction" ? 1 : 0];
            return list.flatMap((p, i) => i === 0 ? [p] : [{ type: "literal", value: list.length === 2 ? two : i === list.length - 1 ? last : more }, p]);
        }
        format(items) { return join(this.formatToParts(items)); }
    }

    // ---- Dates ----

    const offsetOf = (zone) => {
        if (zone === undefined) return null;
        if (/^(utc|gmt|etc\/(utc|gmt))$/i.test(zone)) return 0;
        const m = /^([+-])(\d\d):?(\d\d)$/.exec(zone); if (m) return (m[1] === "-" ? -1 : 1) * (m[2] * 60 + +m[3]);
        if (!/^[a-z_]+(\/[a-z_+\-0-9]+)*$/i.test(zone)) throw new RangeError(`Invalid time zone specified: ${zone}`);
        warn(`time zone ${zone} is not supported: dates are shown in the local one`); return null;
    };
    const two = (n) => String(n).padStart(2, "0");
    class DateTimeFormat extends Base {
        constructor(l, options, need = "date", add = "date") {
            super(l, options); const { o, d } = this.$l, style = o.dateStyle !== undefined || o.timeStyle !== undefined;
            const parts = "weekday year month day hour minute second fractionalSecondDigits dayPeriod".split(" ").filter((k) => o[k] !== undefined);
            if (style && parts.length) throw new TypeError(`Can't set option ${parts[0]} when ${o.dateStyle !== undefined ? "dateStyle" : "timeStyle"} is used`);
            const date = /^(weekday|year|month|day)$/, has = need === "any" ? parts.length : need === "time" ? parts.some((k) => !date.test(k)) : need === "both" ? parts.length : parts.length;
            if (!style && !(need === "date" ? parts.some((k) => date.test(k)) || (add === "date" && parts.length) : has)) {
                if (add !== "time") o.year = o.month = o.day = "numeric"; if (add !== "date") o.hour = o.minute = o.second = "numeric";
            }
            this.$l.offset = offsetOf(o.timeZone); this.$l.h12 = o.hour12 ?? (o.hourCycle ? /^h1/.test(o.hourCycle) : !!d.h12); this.$l.pattern = this.$make();
        }
        $make() {
            const { o, d, h12 } = this.$l; let date = "", time = "", between = 0;
            const long = o.dateStyle === "full" || o.dateStyle === "long" || o.month === "long", clock = (n) => d.t[n + (h12 ? 3 : 0)];
            this.$l.month = long ? 1 : 0; this.$l.weekday = o.dateStyle === "full" || o.weekday === "long" ? 1 : 0;
            if (o.dateStyle) { date = d.s[one(o.dateStyle, "full long medium short", "dateStyle")]; between = long ? 2 : o.dateStyle === "medium" ? 1 : 0; }
            else {
                const words = o.month && !/^(numeric|2-digit)$/.test(o.month), M = !o.month ? "" : !words ? "M" : long ? "LL" : "L";
                const rest = (o.year ? "y" : "") + M + (o.day ? "d" : ""), key = (o.weekday ? "E" : "") + rest; between = long ? 3 : words ? 1 : 0;
                date = d.d[key] ?? d.d[rest] ?? rest.replace("LL", "L").split("").join(" ");
                if (o.weekday && !date.includes("E")) date = date ? `E, ${date}` : "E";
                const size = (letter, v) => { if (v) date = date.replace(new RegExp(`${letter}+`), v === "2-digit" ? letter + letter : (m) => letter === "y" ? "y" : m); };
                size("y", o.year); size("M", o.month === "2-digit" ? o.month : undefined); size("d", o.day === "2-digit" ? o.day : undefined);
            }
            if (o.timeStyle) time = clock(o.timeStyle === "short" ? 1 : 2) + (/^(full|long)$/.test(o.timeStyle) ? " z" : "");
            else if (o.hour) { time = clock(o.second ? 2 : o.minute ? 1 : 0); if (o.hour === "2-digit") time = time.replace(/h+/, "hh"); }
            else if (o.minute || o.second) time = o.minute && o.second ? "mm:ss" : o.minute ? "m" : "s";
            if (o.fractionalSecondDigits) time = time ? time.replace(/s+/, `$&${d.n[0]}S`) : "S";
            if (o.timeZoneName) { if (time) time += " z"; else date += ", z"; }
            return date && time ? date + d.j[between].replace(/[A-Za-z]+/g, "'$&'") + time : date || time;
        }
        formatToParts(v) {
            const { d, o, offset, pattern, h12 } = this.$l; let t = v === undefined ? new Date() : new Date(v); if (Number.isNaN(+t)) throw new RangeError("Invalid time value");
            const zone = offset ?? -t.getTimezoneOffset(); t = new Date(+t + zone * 60000); // read below as if it was UTC
            const month = t.getUTCMonth(), hour = t.getUTCHours(), names = (list, at) => list[at].split("|"), out = [];
            const put = (type, value) => out.push({ type, value });
            for (const [m, text] of pattern.matchAll(/'([^']*)'|([yMdELhmsaSz])\2*|[^'yMdELhmsaSz]+/g)) {
                const pad = m.length === 2 ? two : String;
                switch (text === undefined ? m[0] : "'") {
                    case "y": put("year", m.length === 2 ? two(t.getUTCFullYear() % 100) : String(t.getUTCFullYear())); break;
                    case "M": put("month", pad(month + 1)); break;
                    case "L": put("month", o.month === "narrow" ? names(d.LL, 1)[month][0].toUpperCase() : names(/d/.test(pattern) ? d.L : d.LL, this.$l.month)[month]); break;
                    case "d": put("day", pad(t.getUTCDate())); break;
                    case "E": { const w = names(d.E, this.$l.weekday)[t.getUTCDay()]; put("weekday", o.weekday === "narrow" ? w[0].toUpperCase() : w); break; }
                    case "h": put("hour", pad(h12 && /a/.test(pattern) ? hour % 12 || 12 : hour)); break;
                    case "m": put("minute", pad(t.getUTCMinutes())); break;
                    case "s": put("second", pad(t.getUTCSeconds())); break;
                    case "S": put("fractionalSecond", String(t.getUTCMilliseconds()).padStart(3, "0").slice(0, o.fractionalSecondDigits)); break;
                    case "a": put("dayPeriod", d.a[hour < 12 ? 0 : 1]); break;
                    case "z": { const a = Math.abs(zone); put("timeZoneName", offset === 0 ? "UTC" : `GMT${zone ? (zone < 0 ? "-" : "+") + Math.floor(a / 60) + (a % 60 ? `:${two(a % 60)}` : "") : ""}`); break; }
                    default: put("literal", text ?? m);
                }
            }
            return out.reduce((all, p) => { const last = all.at(-1); if (p.type === "literal" && last?.type === "literal") last.value += p.value; else all.push(p); return all; }, []);
        }
        get format() { const f = (v) => join(this.formatToParts(v)); Object.defineProperty(this, "format", { value: f }); return f; }
        formatRange(a, b) { a = this.format(a); b = this.format(b); return a === b ? a : `${a} – ${b}`; }
        resolvedOptions() { const { locale, o, h12 } = this.$l; return { locale, calendar: "gregory", numberingSystem: "latn", timeZone: o.timeZone ?? globalThis.__blitz_zone?.() ?? "UTC", ...(o.hour || o.timeStyle ? { hourCycle: h12 ? "h12" : "h23", hour12: h12 } : {}), ...o }; }
    }

    // ---- Order of words ----

    const CYRILLIC = /\p{Script=Cyrillic}/u;
    const plain = (s) => s.normalize("NFD").replace(/\p{M}/gu, "");
    const rank = (c, first) => c === undefined ? -1 : /\s/.test(c) ? 0 : /\p{P}|\p{S}/u.test(c) ? 1 : /\p{N}/u.test(c) ? 2 : CYRILLIC.test(c) === first ? 3 : 4;
    const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
    class Collator extends Base {
        constructor(l, o) { super(l, o); const r = this.$l.o; r.usage ??= "sort"; r.sensitivity = one(r.sensitivity, "base accent case variant", "sensitivity", "variant"); r.numeric = !!r.numeric; }
        get compare() {
            const { sensitivity: s, numeric } = this.$l.o, own = /^(ru|uk)/.test(this.$l.locale);
            const f = (a, b) => {
                a = String(a); b = String(b); if (a === b) return 0;
                const split = (t) => { t = plain(t).toLowerCase(); return numeric ? t.match(/\d+|[^\d]/gu) ?? [] : [...t]; }, x = split(a), y = split(b);
                for (let i = 0; i < Math.max(x.length, y.length); i++) {
                    if (x[i] === y[i]) continue;
                    const r = rank(x[i], own) - rank(y[i], own) || (numeric && /^\d/.test(x[i]) ? Number(x[i]) - Number(y[i]) : 0) || order(x[i], y[i]); if (r) return r < 0 ? -1 : 1;
                }
                const accents = order(a.normalize("NFD").toLowerCase(), b.normalize("NFD").toLowerCase()); if (accents && s !== "base" && s !== "case") return accents;
                // Small letters come first
                return s === "variant" || s === "case" ? -order(plain(a), plain(b)) : 0;
            };
            Object.defineProperty(this, "compare", { value: f }); return f;
        }
    }

    class Segmenter extends Base {
        constructor(l, o) { super(l, o); this.$l.o.granularity = one(o?.granularity, "grapheme word sentence", "granularity", "grapheme"); }
        segment(input) {
            input = String(input); const kind = this.$l.o.granularity;
            const find = { grapheme: /\r\n|\p{RI}\p{RI}|\p{Emoji}(\p{EMod}|\uFE0F\u20E3?)?(\u200D\p{Emoji}(\p{EMod}|\uFE0F)?)+|[^\p{M}\u200D](\p{M}|\p{EMod}|\u200D)*|./gsu, word: /[\p{L}\p{M}\p{N}_]+(['’.][\p{L}\p{N}]+)*|\s+|./gsu, sentence: /[^.!?。]*([.!?。]+["'”’)]*\s*|$)/gsu }[kind];
            const all = [...input.matchAll(find)].filter((m) => m[0]).map((m) => ({ segment: m[0], index: m.index, input, ...(kind === "word" ? { isWordLike: /[\p{L}\p{N}]/u.test(m[0]) } : {}) }));
            return { [Symbol.iterator]: () => all[Symbol.iterator](), containing: (i = 0) => all.find((s) => i >= s.index && i < s.index + s.segment.length) };
        }
    }
    class DisplayNames extends Base { constructor(l, o) { super(l, o); if (!o?.type) throw new TypeError("Required option \"type\" must not be undefined"); } of(code) { return this.$l.o.type === "currency" ? this.$l.d.m[code] ?? code : String(code); } }
    class Locale {
        constructor(tag) { const [t] = tags([tag]), [language, ...rest] = t.split("-"); this.language = language; this.region = rest.find((p) => /^([A-Z]{2}|\d{3})$/.test(p)); this.script = rest.find((p) => p.length === 4); this.baseName = t.replace(/-u-.*/, ""); }
        toString() { return this.baseName; }
        maximize() { return this; } minimize() { return new Locale(this.language); }
    }

    const Intl = { NumberFormat, DateTimeFormat, PluralRules, RelativeTimeFormat, ListFormat, Collator, Segmenter, DisplayNames, Locale, getCanonicalLocales: (l) => tags(l), supportedValuesOf: () => [] };
    for (const [name, C] of Object.entries(Intl)) {
        if (!C.prototype) continue;
        Object.defineProperty(C.prototype, Symbol.toStringTag, { value: `Intl.${name}`, configurable: true });
        // `Intl.NumberFormat("de")` works without `new`
        if (/^(NumberFormat|DateTimeFormat|Collator)$/.test(name)) Intl[name] = new Proxy(C, { apply: (T, _, args) => new T(...args) });
    }
    for (const k of Object.keys(Intl)) Object.defineProperty(Intl, k, { enumerable: false });
    Object.defineProperty(Intl, Symbol.toStringTag, { value: "Intl", configurable: true });
    Object.defineProperty(globalThis, "Intl", { value: Intl, writable: true, configurable: true });

    // `toLocaleString` runs for every cell of a table: the same settings share one object
    const cache = new Map();
    globalThis.__blitz_intl.shared = (kind, l, o, ...more) => {
        const key = kind + more + "|" + l + "|" + (o ? JSON.stringify(o) : ""); let f = cache.get(key);
        if (!f) { if (cache.size > 200) cache.clear(); f = new { N: NumberFormat, D: DateTimeFormat, C: Collator }[kind](l, o, ...more); cache.set(key, f); }
        return f;
    };
})();

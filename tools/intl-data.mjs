// Takes what `Intl` in palmor needs to know about languages from the ICU library in Node:
//   node tools/intl-data.mjs > crates/palmor-js/src/js/intl-data.json
// Data: Unicode CLDR, Unicode License v3.
const LOCALES = ["en-US", "en-GB", "de", "es", "fr", "it", "nl", "pl", "pt-BR", "ru", "uk", "tr", "cs", "sv", "ja", "zh-CN", "ko"];
const morning = new Date(Date.UTC(2023, 1, 5, 9, 7, 8)); // a Sunday
const utc = { timeZone: "UTC" };
// y M d: digits; E: weekday, short or long; L: month as a word, short or long
const DATES = { yMd: ["numeric", "numeric", "numeric"], yM: ["numeric", "numeric"], Md: [, "numeric", "numeric"], yLd: ["numeric", "short", "numeric"], yL: ["numeric", "short"], Ld: [, "short", "numeric"], yLLd: ["numeric", "long", "numeric"], yLL: ["numeric", "long"], LLd: [, "long", "numeric"], y: ["numeric"], L: [, "short"], LL: [, "long"], d: [, , "numeric"] };
function pattern(locale, options) {
  const letter = { year: "y", month: "M", day: "d", weekday: "E", hour: "h", minute: "m", second: "s", dayPeriod: "a" };
  return new Intl.DateTimeFormat(locale, { ...utc, ...options }).formatToParts(morning).map((p) => {
    if (p.type === "literal") return p.value.replace(/[A-Za-z]+/g, "'$&'");
    if (p.type === "month" && !/^\d+$/.test(p.value)) return "L";
    const l = letter[p.type]; return /^0\d$/.test(p.value) || (p.type === "year" && p.value.length === 2) ? l + l : l;
  }).join("").replaceAll("\u202f", " "); // as V8 does
}
function language(locale) {
  const date = (o) => new Intl.DateTimeFormat(locale, { ...utc, ...o });
  const part = (o, type, d) => date(o).formatToParts(d).find((p) => p.type === type)?.value;
  const names = (count, make, get) => Array.from({ length: count }, (_, i) => get(make(i)));
  const month = (i) => new Date(Date.UTC(2023, i, 15)), day = (i) => new Date(Date.UTC(2023, 9, 1 + i));
  const out = {};
  // In a date and alone the words can differ: "5 ноября", "ноябрь"
  out.L = ["short", "long"].map((m) => names(12, month, (d) => part({ month: m, day: "numeric" }, "month", d)).join("|"));
  out.LL = ["short", "long"].map((m) => names(12, month, (d) => part({ month: m }, "month", d)).join("|"));
  out.E = ["short", "long"].map((w) => names(7, day, (d) => part({ weekday: w }, "weekday", d)).join("|"));
  out.a = [part({ hour: "numeric", hour12: true }, "dayPeriod", morning) ?? "AM", part({ hour: "numeric", hour12: true }, "dayPeriod", new Date(+morning + 432e5)) ?? "PM"];
  out.h12 = date({ hour: "numeric" }).resolvedOptions().hour12 ? 1 : 0;
  out.d = {};
  for (const [key, [year, m, d]] of Object.entries(DATES)) { const o = { year, month: m, day: d }; out.d[key] = pattern(locale, o); if (d && m) out.d["E" + key] = pattern(locale, { ...o, weekday: "short" }); }
  out.s = Object.fromEntries(["full", "long", "medium", "short"].map((s) => [s, pattern(locale, { dateStyle: s })]));
  out.t = [pattern(locale, { hour: "numeric", hour12: false }), pattern(locale, { hour: "numeric", minute: "numeric", hour12: false }), pattern(locale, { hour: "numeric", minute: "numeric", second: "numeric", hour12: false }), pattern(locale, { hour: "numeric", hour12: true }), pattern(locale, { hour: "numeric", minute: "numeric", hour12: true }), pattern(locale, { hour: "numeric", minute: "numeric", second: "numeric", hour12: true })];
  // Between date and time: with digits, with a short month, with a long one
  const both = (o, n) => { const all = date({ ...o, hour: "numeric", minute: "numeric" }).format(morning), a = date(o).format(morning), b = date({ hour: "numeric", minute: "numeric" }).format(morning); return all.startsWith(a) && all.endsWith(b) ? all.slice(a.length, all.length - b.length) : n; };
  out.j = [both({ year: "numeric", month: "numeric", day: "numeric" }, ", "), both({ year: "numeric", month: "short", day: "numeric" }, ", "), ", ", both({ year: "numeric", month: "long", day: "numeric" }, ", ")];
  { const s = date({ dateStyle: "long", timeStyle: "short" }).format(morning), a = date({ dateStyle: "long" }).format(morning), b = date({ timeStyle: "short" }).format(morning); if (s.startsWith(a) && s.endsWith(b)) out.j[2] = s.slice(a.length, s.length - b.length); }
  const number = (o, v) => new Intl.NumberFormat(locale, o).formatToParts(v);
  const get = (parts, type) => parts.find((p) => p.type === type)?.value;
  const big = number({}, 1234567.5);
  out.n = [get(big, "decimal"), get(big, "group") ?? "", new Intl.NumberFormat(locale).format(1234).length > 4 ? 1 : 0, get(number({}, -5), "minusSign"), /^\D+-5/.test(new Intl.NumberFormat(locale, { style: "currency", currency: "EUR", maximumFractionDigits: 0 }).format(-5)) ? 1 : 0, get(number({}, NaN), "nan")];
  const shape = (parts, type) => parts.map((p) => p.type === type ? "$" : p.type === "literal" ? p.value : p.type === "integer" ? "0" : "").join("");
  out.p = shape(number({ style: "percent" }, 0.05), "percentSign").replace("$", "%");
  out.c = shape(number({ style: "currency", currency: "EUR", maximumFractionDigits: 0 }, 5), "currency");
  out.m = Object.fromEntries(["USD", "EUR", "GBP", "JPY", "CNY", "KRW", "INR", "RUB", "UAH", "PLN", "CZK", "SEK", "TRY", "BRL", "CHF", "CAD", "AUD"].map((c) => [c, get(number({ style: "currency", currency: c }, 5), "currency")]).filter(([c, s]) => c !== s));
  // 1 thousand, 10 thousand … as `compact` writes them: [divisor in zeros, what follows]
  out.k = Array.from({ length: 12 }, (_, i) => { const p = number({ notation: "compact" }, 5 * 10 ** (i + 3)); const n = p.filter((x) => x.type === "integer").map((x) => x.value).join("").length; return [i + 4 - n, p.filter((x) => x.type === "compact" || x.type === "literal").map((x) => x.value).join("")]; });
  const plural = new Intl.PluralRules(locale), samples = {}; for (const v of [1, 2, 5, 1.5]) samples[plural.select(v)] ??= v;
  const relative = new Intl.RelativeTimeFormat(locale), auto = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  out.r = {};
  for (const unit of ["second", "minute", "hour", "day", "week", "month", "quarter", "year"]) {
    const text = (sign) => { const all = Object.entries(samples).map(([form, v]) => [form, relative.formatToParts(sign * v, unit).reduce((s, p) => s + (p.type === "literal" ? p.value : s.includes("0") ? "" : "0"), "")]); return all.every(([, t]) => t === all[0][1]) ? all[0][1] : Object.fromEntries(all); };
    const words = {}; for (const v of [-2, -1, 0, 1, 2]) { const w = auto.format(v, unit); if (!/\d/.test(w)) words[v] = w; }
    out.r[unit] = [text(-1), text(1), words];
  }
  const list = (type, items) => new Intl.ListFormat(locale, { type }).format(items);
  out.l = ["conjunction", "disjunction"].map((t) => { const two = list(t, ["A", "B"]), four = list(t, ["A", "B", "C", "D"]); return [two.slice(1, -1), four.slice(four.indexOf("A") + 1, four.indexOf("B")), four.slice(four.indexOf("C") + 1, four.indexOf("D"))]; });
  return out;
}
console.log("{" + LOCALES.map((l) => `${JSON.stringify(l)}:${JSON.stringify(language(l))}`).join(",\n") + "}");

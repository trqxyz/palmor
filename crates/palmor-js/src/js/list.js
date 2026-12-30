// ---- list: a long list that keeps only the rows in view in the page -----------------------------
// list(box, { count, row }) calls row(index, old) for each row that comes into view. `old` is a row that
// went out of view: change and return it, or ignore it and return a new element. All rows have the same height.
g.__palmor.list = (box, { count = 0, row, overscan = 8 }) => {
    const rows = new Map();
    let height = 0, scroller;
    const spacer = () => {
        const table = /^(table|tbody|thead|tfoot)$/.test(box.localName), el = document.createElement(table ? "tr" : /^(ul|ol)$/.test(box.localName) ? "li" : "div");
        el.setAttribute("aria-hidden", "true");
        const inner = table ? el.appendChild(document.createElement("td")) : el;
        inner.style.cssText = `${table ? "" : "display:block;"}height:0;min-height:0;margin:0;padding:0;border:0`;
        el.$size = inner;
        return el;
    };
    const before = spacer(), after = spacer();
    box.append(before, after);
    const findScroller = () => {
        for (let el = box; el && el !== document.body && el !== document.documentElement; el = el.parentElement)
            if (/auto|scroll/.test(getComputedStyle(el).overflowY)) return el;
        return null;
    };
    // The part of the window that shows the list, and where the list starts
    const view = () => {
        const top = before.$size.getBoundingClientRect().top, r = scroller?.getBoundingClientRect();
        return r ? [top, r.top + scroller.clientTop, r.top + scroller.clientTop + scroller.clientHeight] : [top, 0, innerHeight];
    };
    const draw = (from, to) => {
        const free = [];
        for (const [i, el] of rows) if (i < from || i >= to) { rows.delete(i); free.push(el); }
        for (let i = to - 1, next = after; i >= from; i--) {
            let el = rows.get(i);
            if (!el) {
                const old = free.pop();
                el = row(i, old);
                if (old && old !== el) old.remove();
                rows.set(i, el);
                box.insertBefore(el, next);
            }
            next = el;
        }
        for (const el of free) el.remove();
        // A cell over all columns, as many as the rows have
        const cells = rows.values().next().value?.cells?.length;
        if (cells) for (const { $size } of [before, after]) if ($size.colSpan !== cells) $size.colSpan = cells;
        before.$size.style.height = `${from * height}px`;
        after.$size.style.height = `${(count - to) * height}px`;
    };
    const measure = () => {
        if (!rows.size) draw(0, Math.min(count, 16));
        height = rows.size ? (after.$size.getBoundingClientRect().top - before.$size.getBoundingClientRect().bottom) / rows.size : 0;
    };
    const update = () => {
        if (!box.isConnected) return;
        if (scroller === undefined) scroller = findScroller();
        if (!height) measure();
        if (!height) return;
        const [start, top, bottom] = view();
        // An even start keeps the stripes of :nth-child() in place
        const from = Math.max(0, Math.min(count, Math.floor((top - start) / height)) - overscan) & ~1;
        const to = Math.max(from, Math.min(count, Math.ceil((bottom - start) / height) + overscan));
        draw(from, to);
    };
    const resized = () => { height = 0; update(); };
    const scrolled = (e) => { if (e.target === document || e.target === scroller) update(); };
    addEventListener("scroll", scrolled, true);
    addEventListener("resize", resized);
    update();
    return {
        get count() { return count; },
        set count(v) { count = Math.max(0, Math.floor(v) || 0); for (const [i, el] of rows) if (i >= count) { rows.delete(i); el.remove(); } update(); },
        // Draw one row again, or all rows in view
        refresh(index) {
            for (const [i, el] of index === undefined ? [...rows] : rows.has(index) ? [[index, rows.get(index)]] : []) {
                const now = row(i, el);
                if (now !== el) { el.replaceWith(now); rows.set(i, now); }
            }
        },
        scrollTo(index) { const [start, top] = view(); (scroller ?? g).scrollBy({ top: start + index * height - top, behavior: "instant" }); update(); },
        destroy() { removeEventListener("scroll", scrolled, true); removeEventListener("resize", resized); draw(0, 0); before.remove(); after.remove(); },
    };
};

(() => {
const g = globalThis;
const n = g.__native;
delete g.__native;
const builtins = new Set(Object.getOwnPropertyNames(g));

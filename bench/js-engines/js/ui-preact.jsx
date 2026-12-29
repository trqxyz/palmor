/** @jsx h */
import "./dom.js";
import { h, render } from "preact";
const Row = ({ r, sel }) => <tr class={sel ? "danger" : ""}><td>{r.id}</td><td><a onClick={() => r.id}>{r.label}</a></td><td><span class="x" /></td></tr>;
const App = ({ rows, sel }) => <table><tbody>{rows.map((r) => <Row key={r.id} r={r} sel={r.id === sel} />)}</tbody></table>;
let rows = [];
globalThis.create = () => { rows = Array.from({ length: 1000 }, (_, i) => ({ id: i, label: "row " + i })); render(<App rows={rows} sel={-1} />, document.body); return document.body.textContent.length; };
globalThis.update = () => { rows = rows.map((r, i) => (i % 10 ? r : { ...r, label: r.label + "!" })); render(<App rows={rows} sel={5} />, document.body); return document.body.textContent.length; };
globalThis.clear = () => { render(null, document.body); return 0; };

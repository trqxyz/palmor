import { createContext, useContext, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "palmor";

const Theme = createContext("light");

function Tasks() {
  const [tasks, dispatch] = useReducer((list, a) => {
    if (a.type === "add") return [...list, { id: a.id, title: a.title, done: false }];
    if (a.type === "toggle") return list.map((t) => (t.id === a.id ? { ...t, done: !t.done } : t));
    return list.filter((t) => t.id !== a.id);
  }, [{ id: 0, title: "First", done: false }]);
  const [title, setTitle] = useState("");
  const [query, setQuery] = useState("");
  const nextId = useRef(1);
  const shown = useMemo(() => tasks.filter((t) => t.title.toLowerCase().includes(query.toLowerCase())), [tasks, query]);
  return (
    <section>
      <form onSubmit={(e) => { e.preventDefault(); if (title) dispatch({ type: "add", id: nextId.current++, title }); setTitle(""); }}>
        <input id="title" value={title} onChange={(e) => setTitle(e.target.value.toUpperCase())} placeholder="Title" />
        <button id="add" disabled={!title}>Add</button>
      </form>
      <input id="query" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search" />
      <ul id="tasks">
        {shown.map((t) => (
          <li key={t.id} className={t.done ? "done" : undefined}>
            <label><input type="checkbox" checked={t.done} onChange={() => dispatch({ type: "toggle", id: t.id })} />{t.title}</label>
            <button className="remove" onClick={() => dispatch({ type: "remove", id: t.id })}>×</button>
          </li>
        ))}
      </ul>
      <p id="summary">{tasks.filter((t) => t.done).length} of {tasks.length} done</p>
    </section>
  );
}

function Box() {
  const ref = useRef(null);
  const [size, setSize] = useState(null);
  const [hover, setHover] = useState(false);
  const theme = useContext(Theme);
  useLayoutEffect(() => { const r = ref.current.getBoundingClientRect(); setSize(`${r.width}x${r.height}`); }, []);
  return <div id="box" ref={ref} className={theme} style={{ width: 120, height: 40, opacity: hover ? 1 : 0.5 }} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>{size} {hover ? "hover" : ""}</div>;
}

function App() {
  const [theme, setTheme] = useState("light");
  const [seconds, setSeconds] = useState(0);
  const [sum, setSum] = useState("");
  const [locked, setLocked] = useState(true);
  useEffect(() => { const id = setInterval(() => setSeconds((s) => s + 1), 1000); return () => clearInterval(id); }, []);
  return (
    <Theme.Provider value={theme}>
      <h1>Tasks</h1>
      <Tasks />
      <select id="theme" value={theme} onChange={(e) => setTheme(e.target.value)}><option value="light">Light</option><option value="dark">Dark</option></select>
      <button id="switch" onClick={() => setTheme(theme === "light" ? "dark" : "light")}>Switch</button>
      <button id="rust" onClick={async () => setSum(await invoke("add", { a: 20, b: 22 }))}>Ask Rust</button>
      <output id="sum">{sum}</output>
      <input id="locked" type="checkbox" checked={locked} onChange={() => {}} />
      <button id="unmount-box" onClick={() => setLocked(false)}>Hide box</button>
      {locked && <Box />}
      <time id="seconds">{seconds}</time>
      <svg id="icon" viewBox="0 0 10 10" width="20" height="20"><path d="M0 0h10v10z" strokeWidth="2" /></svg>
    </Theme.Provider>
  );
}

createRoot(document.getElementById("root")).render(<App />);

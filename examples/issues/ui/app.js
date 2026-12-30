import { list } from "palmor";

const $ = (selector) => document.querySelector(selector);
const STATES = { open: "Open", review: "In review", closed: "Closed" };
const VERBS = ["Fix", "Speed up", "Rewrite", "Document", "Test", "Simplify", "Remove", "Add"];
const THINGS = ["the login form", "image loading", "keyboard shortcuts", "the export dialog", "dark mode", "scrolling",
  "the search index", "error messages", "the settings page", "window resizing", "undo history"];
const PLACES = ["on Linux", "in the editor", "for large files", "after a restart", "on slow disks", "for new users",
  "with two screens"];

const issues = Array.from({ length: 10_000 }, (_, i) => ({
  number: 10_000 - i,
  title: `${VERBS[(i * 7) % 8]} ${THINGS[(i * 5) % 11]} ${PLACES[(i * 3) % 7]}`,
  state: ["open", "review", "closed", "open", "closed"][(i * 13 + (i >> 3)) % 5],
  progress: (i * 37) % 90 + 5,
}));
let shown = issues, filter = "all", current;

const rows = list($("#rows"), {
  count: shown.length,
  row(i, el) {
    if (!el) {
      el = document.createElement("div");
      el.className = "row";
      el.innerHTML = "<b></b><span></span><span></span>";
    }
    const issue = shown[i], [number, title, state] = el.children;
    el.dataset.index = i;
    number.textContent = issue.number;
    title.textContent = issue.title;
    state.textContent = STATES[issue.state];
    state.className = `pill ${issue.state}`;
    return el;
  },
});

function update() {
  const words = $("#search").value.toLowerCase().split(" ");
  const found = issues.filter((issue) => words.every((word) => issue.title.toLowerCase().includes(word)));
  shown = filter === "all" ? found : found.filter((issue) => issue.state === filter);
  rows.count = shown.length;
  rows.refresh();
  $("#count").textContent = shown.length.toLocaleString("en");
  $("#filters").replaceChildren(...Object.entries({ all: "All", ...STATES }).map(([key, name]) => {
    const button = document.createElement("button"), count = document.createElement("span");
    button.dataset.filter = key;
    button.className = key === filter ? "on" : "";
    count.textContent = key === "all" ? found.length : found.filter((issue) => issue.state === key).length;
    button.append(name, count);
    return button;
  }));
}

function details() {
  $("#number").textContent = `#${current.number}`;
  $("#title").textContent = current.title;
  $("#state").textContent = STATES[current.state];
  $("#state").className = `pill ${current.state}`;
  $("#text").textContent = `Reported by a user. ${current.title} so that nobody has to think about it again.`;
  $("#progress").style.width = `${current.state === "closed" ? 100 : current.progress}%`;
  $("#toggle").textContent = current.state === "closed" ? "Open again" : "Close issue";
  $("#details").classList.add("shown");
}

$("#search").addEventListener("input", () => {
  $("#scroll").scrollTop = 0;
  update();
});
$("#filters").addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button) return;
  filter = button.dataset.filter;
  $("#scroll").scrollTop = 0;
  update();
});
$("#rows").addEventListener("click", (event) => {
  const row = event.target.closest(".row");
  if (!row) return;
  current = shown[row.dataset.index];
  details();
});
$("#toggle").addEventListener("click", () => {
  current.state = current.state === "closed" ? "open" : "closed";
  details();
  update();
});
$("#close").addEventListener("click", () => $("#details").classList.remove("shown"));
$("#theme").addEventListener("click", () => document.documentElement.classList.toggle("dark"));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") $("#details").classList.remove("shown");
});
update();

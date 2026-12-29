// TodoMVC in plain JavaScript
const $ = (selector) => document.querySelector(selector);
let todos = [], nextId = 1, filter = "all", editing = null;

function render() {
  const left = todos.filter((t) => !t.done).length;
  const shown = todos.filter((t) => filter === "all" || t.done === (filter === "completed"));
  $("#list").replaceChildren(...shown.map((t) => {
    const li = document.createElement("li");
    li.dataset.id = t.id;
    li.className = t.done ? "done" : "";
    if (t.id === editing) {
      li.innerHTML = `<input class="edit">`;
      li.firstChild.value = t.title;
    } else {
      li.innerHTML = `<input class="toggle" type="checkbox"><label></label><button class="destroy" aria-label="Delete">×</button>`;
      li.children[0].checked = t.done;
      li.children[1].textContent = t.title;
    }
    return li;
  }));
  $(".edit")?.focus();
  $("#app").classList.toggle("empty", todos.length === 0);
  $("#toggle-all").checked = todos.length > 0 && left === 0;
  $("#count").textContent = `${left} ${left === 1 ? "item" : "items"} left`;
  $("#clear").style.visibility = left < todos.length ? "" : "hidden";
  for (const a of document.querySelectorAll("nav a")) a.classList.toggle("selected", a.dataset.filter === filter);
}

const idOf = (e) => Number(e.target.closest("li")?.dataset.id);
function finishEdit(save) {
  if (editing === null) return;
  const id = editing, title = $(".edit").value.trim();
  editing = null;
  if (save) todos = title ? todos.map((t) => (t.id === id ? { ...t, title } : t)) : todos.filter((t) => t.id !== id);
  render();
}

$("#new").addEventListener("keydown", (e) => {
  const title = e.target.value.trim();
  if (e.key !== "Enter" || !title) return;
  todos.push({ id: nextId++, title, done: false });
  e.target.value = "";
  render();
});
$("#toggle-all").addEventListener("change", (e) => {
  todos = todos.map((t) => ({ ...t, done: e.target.checked }));
  render();
});
$("#clear").addEventListener("click", () => { todos = todos.filter((t) => !t.done); render(); });
$("nav").addEventListener("click", (e) => {
  const link = e.target.closest("a");
  if (link) { filter = link.dataset.filter; render(); }
});
const list = $("#list");
list.addEventListener("change", (e) => {
  if (!e.target.matches(".toggle")) return;
  todos = todos.map((t) => (t.id === idOf(e) ? { ...t, done: e.target.checked } : t));
  render();
});
list.addEventListener("click", (e) => {
  if (!e.target.matches(".destroy")) return;
  todos = todos.filter((t) => t.id !== idOf(e));
  render();
});
list.addEventListener("dblclick", (e) => { if (e.target.matches("label")) { editing = idOf(e); render(); } });
list.addEventListener("keydown", (e) => {
  if (e.target.matches(".edit") && (e.key === "Enter" || e.key === "Escape")) finishEdit(e.key === "Enter");
});
list.addEventListener("focusout", (e) => { if (e.target.matches(".edit")) finishEdit(true); });
render();

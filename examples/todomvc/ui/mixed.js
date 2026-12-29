// TodoMVC with the data in Rust: the page calls commands and redraws on "changed"
import { invoke, listen } from "palmor";

const $ = (selector) => document.querySelector(selector);
let view = { todos: [], left: 0 }, filter = "all", editing = null;

function render() {
  const { todos, left } = view;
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

listen("changed", (next) => { view = next; render(); });

const idOf = (e) => Number(e.target.closest("li")?.dataset.id);
function finishEdit(save) {
  if (editing === null) return;
  const id = editing, title = $(".edit").value;
  editing = null;
  if (save) invoke("rename", { id, title });
  else render();
}

$("#new").addEventListener("keydown", async (e) => {
  if (e.key !== "Enter") return;
  const input = e.target;
  if (await invoke("add", { title: input.value })) input.value = "";
});
$("#toggle-all").addEventListener("change", (e) => invoke("set_all", { done: e.target.checked }));
$("#clear").addEventListener("click", () => invoke("clear_completed"));
$("nav").addEventListener("click", (e) => {
  const link = e.target.closest("a");
  if (link) { filter = link.dataset.filter; render(); }
});
const list = $("#list");
list.addEventListener("change", (e) => {
  if (e.target.matches(".toggle")) invoke("set_done", { id: idOf(e), done: e.target.checked });
});
list.addEventListener("click", (e) => { if (e.target.matches(".destroy")) invoke("remove", { id: idOf(e) }); });
list.addEventListener("dblclick", (e) => { if (e.target.matches("label")) { editing = idOf(e); render(); } });
list.addEventListener("keydown", (e) => {
  if (e.target.matches(".edit") && (e.key === "Enter" || e.key === "Escape")) finishEdit(e.key === "Enter");
});
list.addEventListener("focusout", (e) => { if (e.target.matches(".edit")) finishEdit(true); });
render();

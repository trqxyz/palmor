import { invoke } from "palmor";

document.querySelector("#form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const name = document.querySelector("#name").value;
  document.querySelector("#greeting").textContent = await invoke("greet", { name });
});

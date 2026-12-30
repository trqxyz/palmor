let n = 0;
document.querySelector("#add").addEventListener("click", () => {
  document.querySelector("#value").textContent = ++n;
});

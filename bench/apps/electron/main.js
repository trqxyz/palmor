// `electron . counter|todo|table|anim`
const { app, BrowserWindow, Menu } = require("electron");
const path = require("node:path");

const name = ["todo", "table", "anim"].find((n) => process.argv.includes(n)) ?? "counter";
Menu.setApplicationMenu(null);
app.whenReady().then(() => {
  const window = new BrowserWindow({ width: 800, height: 600, useContentSize: true });
  window.loadFile(path.join(__dirname, "web", name + ".html"));
});
app.on("window-all-closed", () => app.quit());

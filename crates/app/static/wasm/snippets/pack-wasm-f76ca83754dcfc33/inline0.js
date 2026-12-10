
let loaded;
// The bundle is fetched on the first document opened, not with the page.
export async function mount_editor(el, markdown, opts) {
  loaded ??= import("/static/milkdown/milkdown.js");
  return (await loaded).mount(el, markdown, opts);
}

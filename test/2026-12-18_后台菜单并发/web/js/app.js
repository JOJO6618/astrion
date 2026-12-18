const el = (id) => document.getElementById(id)
function state(text) {
  el('status').textContent = text
  document.title = `Matrix417 Web ${text}`
}
function openCustom(event) {
  event.preventDefault()
  el('list').hidden = false
  el('custom').setAttribute('aria-expanded', 'true')
  state('Open417')
}
el('custom').addEventListener('click', openCustom)
el('context').addEventListener('contextmenu', openCustom)
el('native').addEventListener('change', () => state(el('native').value))
el('plain').addEventListener('click', () => state('Done417'))
el('list').addEventListener('click', () => {
  el('list').hidden = true
  el('custom').setAttribute('aria-expanded', 'false')
  state('Done417')
})
state('Ready417')

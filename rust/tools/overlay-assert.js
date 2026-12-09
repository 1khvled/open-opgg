JSON.stringify({
  root: (document.getElementById('root') || {}).innerHTML ? document.getElementById('root').innerHTML.length : 0,
  cards: document.body.innerText.includes("Titan's Resolve"),
  text: document.body.innerText.slice(0, 120),
})
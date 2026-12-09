JSON.stringify({
  root: (document.getElementById('root') || {}).innerHTML ? document.getElementById('root').innerHTML.length : 0,
  cards: /Titan's Resolve|Détermination|Growth Spurt/.test(document.body.innerText),
  text: document.body.innerText.slice(0, 200),
})
JSON.stringify({
  cards: /Growth Spurt|Titan's Resolve|Détermination/.test(document.body.innerText),
  gold: document.body.innerText.includes("objets et d'or"),
  benchmark: /CS\/Min|Gold\/Min/.test(document.body.innerText),
  augments: document.body.innerText.includes('Augmentation'),
  build: document.body.innerText.includes('build') || document.body.innerText.includes('En attente'),
  text: document.body.innerText.slice(0, 1200),
})
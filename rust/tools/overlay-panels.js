const text = document.body.innerText;
const skillImages = [...document.querySelectorAll('img[src*="overlay-skill"]')];
JSON.stringify({
  cards: /Growth Spurt|Titan's Resolve|Détermination/.test(text),
  gold: text.includes("objets et d'or"),
  benchmark: /CS\/Min|Gold\/Min/.test(text),
  augments: text.includes('Augmentation'),
  build: text.includes('build') || text.includes('En attente'),
  itemIcons: [...document.images].filter((image) => /\/item\//i.test(image.src)).length,
  skillImages: skillImages.length,
  skillVisible: skillImages.filter((image) => getComputedStyle(image).visibility !== 'hidden' && image.offsetParent !== null).length,
  text: text.slice(0, 1200),
})
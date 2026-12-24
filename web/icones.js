// Ícones e miniaturas do editor, desenhados aqui mesmo para não depender de nada de fora.

const LINES = {
  blocks: '<rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/>',
  data: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
  formula: '<path d="M4 20c3.4.6 4.2-2 4.7-5L10 8c.5-3 1.6-4.4 4-4M6 11h7"/><path d="m14.5 13.5 5.5 6.5m0-6.5-5.5 6.5"/>',
  photos: '<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><circle cx="9" cy="10" r="1.6"/><path d="m4.5 17.5 5-4.5 3.5 3 3-2.5 4 3.5"/>',
  place: '<path d="M12 21s7-6.1 7-11.3a7 7 0 0 0-14 0C5 14.9 12 21 12 21Z"/><circle cx="12" cy="9.7" r="2.5"/>',
  call: '<path d="M4 15v-2.5a8 8 0 0 1 16 0V15"/><rect x="3" y="14" width="4.5" height="6.5" rx="2"/><rect x="16.5" y="14" width="4.5" height="6.5" rx="2"/>',
  device: '<rect x="3" y="4.5" width="18" height="12.5" rx="2.5"/><path d="M9 20.5h6M12 17v3.5"/>',
  undo: '<path d="M8.5 6 4 10.5 8.5 15"/><path d="M4.5 10.5H14a5 5 0 0 1 0 10h-3"/>',
  redo: '<path d="M15.5 6 20 10.5 15.5 15"/><path d="M19.5 10.5H10a5 5 0 0 0 0 10h3"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  trash: '<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12.5h9.4L17.5 7M10.2 11v5M13.8 11v5"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2.5"/><path d="M15.5 5.5a2 2 0 0 0-2-1h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 1 2"/>',
  front: '<rect x="8" y="8" width="11.5" height="11.5" rx="2.5" fill="currentColor" fill-opacity=".35"/><path d="M4.5 15.5v-9a2 2 0 0 1 2-2h9"/>',
  back: '<rect x="4.5" y="4.5" width="11.5" height="11.5" rx="2.5"/><path d="M19.5 8.5v9a2 2 0 0 1-2 2h-9"/>',
  left: '<path d="m14.5 6-6 6 6 6"/>',
  right: '<path d="m9.5 6 6 6-6 6"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>',
  play: '<path d="M8 5.5v13l10.5-6.5Z" fill="currentColor"/>',
  pause: '<path d="M8.5 6v12M15.5 6v12" stroke-width="3"/>',
  always: '<path d="M4.5 12a7.5 7.5 0 0 1 13-5l2 2M19.5 12a7.5 7.5 0 0 1-13 5l-2-2"/><path d="M19.8 4.8V9h-4.2M4.2 19.2V15h4.2"/>',
  game: '<path d="M7.5 7.5h9a5 5 0 0 1 4.8 6.2l-.7 2.8a2.3 2.3 0 0 1-4 .9L14.5 15h-5l-2.1 2.4a2.3 2.3 0 0 1-4-.9l-.7-2.8a5 5 0 0 1 4.8-6.2Z"/><path d="M8.5 9.8v3M7 11.3h3M15.5 10.3h.01M17 12.3h.01" />',
  program: '<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M3.5 9h17M6.8 6.8h.01M9.3 6.8h.01"/>',
  clock: '<circle cx="12" cy="12" r="8.2"/><path d="M12 7.5V12l3 2"/>',
  archive: '<rect x="3.5" y="5" width="17" height="4.5" rx="1.5"/><path d="M5.2 9.5v8a2 2 0 0 0 2 2h9.6a2 2 0 0 0 2-2v-8M10 13.3h4"/>',
  upload: '<path d="M12 15.5v-11M7.5 8.5 12 4l4.5 4.5M4.5 15v2.5a2.5 2.5 0 0 0 2.5 2.5h10a2.5 2.5 0 0 0 2.5-2.5V15"/>',
  edit: '<path d="m5 19 .8-3.8L16.4 4.6a1.7 1.7 0 0 1 2.4 0l.6.6a1.7 1.7 0 0 1 0 2.4L8.8 18.2Z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 3v1.8M12 19.2V21M3 12h1.8M19.2 12H21M5.6 5.6l1.3 1.3M17.1 17.1l1.3 1.3M18.4 5.6l-1.3 1.3M6.9 17.1l-1.3 1.3"/>',
  clouds: '<circle cx="8.5" cy="8" r="2.8"/><path d="M8.5 2.8v.9M3.4 8h.9M4.9 4.4l.6.6M12.1 4.4l-.6.6"/><path d="M9.5 19.5a3.7 3.7 0 0 1-.3-7.4 5 5 0 0 1 9.5 1.2 3.2 3.2 0 0 1-.4 6.2Z"/>',
  cloud: '<path d="M7.3 18.5a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8Z"/>',
  drizzle: '<path d="M7.3 15a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8Z"/><path d="m9.5 18-.6 1.8M14.5 18l-.6 1.8"/>',
  rain: '<path d="M7.3 14a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8Z"/><path d="m8.5 17-1.2 3.5M12.5 17l-1.2 3.5M16.5 17l-1.2 3.5"/>',
  storm: '<path d="M7.3 14a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8"/><path d="m12.8 11.5-3 4.8h4l-2.4 4.7"/>',
  fog: '<path d="M7.3 13a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8Z"/><path d="M5 16.8h14M7.5 20h9"/>',
  snow: '<path d="M7.3 14a4 4 0 0 1-.4-8 5.6 5.6 0 0 1 10.7 1.2 3.5 3.5 0 0 1-.4 6.8Z"/><path d="M8 18h.01M12 20h.01M16 18h.01" stroke-width="2.6"/>',
  headphones: '<path d="M4 15v-2.5a8 8 0 0 1 16 0V15"/><rect x="3" y="14" width="4.5" height="6.5" rx="2"/><rect x="16.5" y="14" width="4.5" height="6.5" rx="2"/>',
};

const blue = '#62b6ff', green = '#4be08a', purple = '#b99cff', gold = '#ffc46b', faint = 'rgb(255 255 255 / .22)';
const line = (d, color, more = '') => `<path d="${d}" stroke="${color}" ${more}/>`;
const words = (x, y, text, size = 12, more = '') =>
  `<text x="${x}" y="${y}" fill="#fff" stroke="none" font-size="${size}" font-weight="600" ${more}>${text}</text>`;

// Miniaturas dos blocos, em um quadro de 72 x 46.
const SKETCHES = {
  anel: line('M26 35.5a15 15 0 1 1 20 0', faint, 'stroke-width="5"') + line('M26 35.5a15 15 0 0 1 16-25.6', blue, 'stroke-width="5"') + words(36, 28, '64', 12, 'text-anchor="middle"'),
  barra: words(10, 18, 'RAM', 10) + words(62, 18, '51%', 10, 'text-anchor="end"') + line('M11 30h50', faint, 'stroke-width="6"') + line('M11 30h26', purple, 'stroke-width="6"'),
  numero: words(36, 31, '61°', 24, 'text-anchor="middle"'),
  grafico: `<path d="M8 34 17 24l8 5 9-13 9 9 8-6 13 7v15H8Z" fill="${green}" fill-opacity=".25" stroke="none"/>` + line('M8 34 17 24l8 5 9-13 9 9 8-6 13 7', green),
  resumo: words(9, 22, '37%', 15) + line('M9 31 18 28l8 3 9-5 9 4 9-3 10 2', blue, 'stroke-width="1.6"') + line('M10 39h52', faint, 'stroke-width="4"') + line('M10 39h20', blue, 'stroke-width="4"') + line('M50 14h13M54 20h9', faint, 'stroke-width="3"'),
  nucleos: [18, 26, 12, 22, 30, 16, 24, 10].map((h, i) => line(`M${11 + i * 7} 39V${39 - h}`, blue, 'stroke-width="4"')).join(''),
  discos: ['C', 'D', 'E'].map((l, i) => words(9 + i * 20, 20, l, 10) + line(`M${10 + i * 20} 30h12`, faint, 'stroke-width="5"') + line(`M${10 + i * 20} 30h${[8, 3, 5][i]}`, gold, 'stroke-width="5"')).join(''),
  rede: `<path d="M12 18h9l-4.5 7ZM42 25h9l-4.5-7Z" fill="#55dde6" stroke="none"/>` + words(24, 25, '2,1', 10) + words(54, 25, '8', 10) + line('M10 36l9-2 8 2 9-5 9 4 9-2 8 2', '#55dde6', 'stroke-width="1.6"'),
  relogio: words(36, 32, '19:42', 23, 'text-anchor="middle"'),
  clima: `<circle cx="24" cy="21" r="7" fill="${gold}" stroke="none"/><path d="M20 34a6 6 0 0 1 0-12 8 8 0 0 1 15 2 5 5 0 0 1 0 10Z" fill="#fff" stroke="none"/>` + words(44, 31, '24°', 15),
  previsao: [0, 1, 2].map((i) => `<circle cx="${17 + i * 19}" cy="17" r="5" fill="${[gold, '#fff', '#8fc9ff'][i]}" stroke="none"/>` + words(17 + i * 19, 36, ['24°', '22°', '20°'][i], 10, 'text-anchor="middle"')).join(''),
  sol: line('M10 37C22 4 50 4 62 37', faint) + line('M10 37C17 17 28 11.5 38 12.3', gold) + `<circle cx="39" cy="12.4" r="5" fill="${gold}" stroke="none"/>` + line('M7 37h58', faint, 'stroke-width="1"'),
  texto: words(36, 31, 'Aa', 23, 'text-anchor="middle"'),
  fotos: `<rect x="17" y="8" width="38" height="30" rx="6" fill="rgb(255 255 255 / .12)" stroke="${faint}"/><path d="m19 33 11-10 8 7 6-5 10 8" stroke="${green}"/><circle cx="45" cy="16.5" r="3.4" fill="${gold}" stroke="none"/>`,
  call: ['#e06a5b', '#2fa37c', '#5865f2'].map((c, i) => `<circle cx="${17 + i * 19}" cy="23" r="8" fill="${c}" stroke="${i === 0 ? green : 'none'}" stroke-width="2.4"/>`).join(''),
};

function draw(box, content) {
  const holder = document.createElement('template');
  holder.innerHTML = `<svg viewBox="${box}" aria-hidden="true">${content}</svg>`;
  return holder.content.firstChild;
}

export const icon = (name) => draw('0 0 24 24', LINES[name] || '');
export const sketch = (type) => draw('0 0 72 46', SKETCHES[type] || '');

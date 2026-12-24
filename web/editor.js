// O editor da telinha. Sem bibliotecas nem nada da internet: tudo vem de dentro do programa.

import { icon, sketch } from './icones.js';

const CELL = 20;
const $ = (selector) => document.querySelector(selector);
const clamp = (value, low, high) => Math.min(Math.max(value, low), high);
const copy = (value) => structuredClone(value);
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

const app = {
  cfg: null, defaults: null, models: [], fonts: [], version: '', redirect: '',
  data: new Map(), now: null, photos: [], machine: { portas: [], redes: [], programas: [], iniciar: false },
  screen: 0, block: -1, section: 'blocks',
  sim: { minuto: null, clima: null, call: null, teste: false }, playing: false,
  undo: [], redo: [], gesture: null, online: true,
  // Outra janela do editor assumiu a telinha, e esta espera.
  away: false,
  // A telinha mostra a tela em edição. Quando ninguém está mexendo aqui, ela volta a se virar sozinha.
  holding: true,
};
const page = Math.random().toString(36).slice(2);

/* Tipos de bloco: nome, tamanho ao entrar e o que cada um deixa mudar ------------------------ */

const TYPES = {
  anel: { name: 'Anel', w: 6, h: 6, data: 'cpu.uso', can: ['data', 'title', 'extras', 'max', 'color'] },
  barra: { name: 'Barra', w: 12, h: 3, data: 'ram.uso', can: ['data', 'title', 'extras', 'max', 'color'] },
  numero: { name: 'Número', w: 6, h: 4, data: 'gpu.temp', can: ['data', 'title', 'extras'] },
  grafico: { name: 'Gráfico', w: 12, h: 5, data: 'cpu.uso', can: ['data', 'title', 'max', 'color'] },
  resumo: { name: 'Cartão completo', w: 12, h: 8, data: 'gpu.uso', extras: ['gpu.temp', 'gpu.watts'], can: ['data', 'title', 'extras', 'max', 'color'] },
  nucleos: { name: 'Núcleos', w: 12, h: 4, can: ['title', 'color'] },
  discos: { name: 'Discos', w: 12, h: 4, can: ['title', 'color'] },
  rede: { name: 'Rede', w: 12, h: 4, can: ['title', 'color'] },
  relogio: { name: 'Relógio', w: 12, h: 6, can: ['clock', 'color'], bare: true },
  clima: { name: 'Clima', w: 8, h: 5, can: [] },
  previsao: { name: 'Próximas horas', w: 14, h: 5, can: [] },
  sol: { name: 'Caminho do sol', w: 9, h: 5, can: [] },
  texto: { name: 'Texto', w: 10, h: 3, can: ['text', 'color'] },
  fotos: { name: 'Fotos', w: 9, h: 8, can: ['photos'] },
  call: { name: 'Call do Discord', w: 16, h: 8, can: [] },
};
const GROUPS = [
  ['Do computador', ['anel', 'barra', 'numero', 'grafico', 'resumo', 'nucleos', 'discos', 'rede']],
  ['Do mundo lá fora', ['relogio', 'clima', 'previsao', 'sol']],
  ['Do seu jeito', ['texto', 'fotos', 'call']],
];
const COLORS = ['#5AB2FF', '#3FDC97', '#B99CFF', '#FFC46B', '#55DDE6', '#FF9F5A', '#FF9EC4', '#FF5C60', '#FFFFFF'];
const WHEN = {
  sempre: { icon: 'always', name: 'Sempre', about: 'Reveza com as outras que são sempre' },
  discord: { icon: 'headphones', name: 'Em uma call do Discord', about: 'Some quando você sai da call' },
  'tela-cheia': { icon: 'game', name: 'Com jogo ou vídeo em tela cheia', about: 'Volta quando a tela cheia acaba' },
  programa: { icon: 'program', name: 'Com um programa aberto', about: 'Você escolhe quais' },
  horario: { icon: 'clock', name: 'Em um horário', about: 'Todos os dias, das … às …' },
  nunca: { icon: 'archive', name: 'Guardada', about: 'Não aparece sozinha' },
};
const WEATHERS = [
  ['limpo', 'sun', 'Limpo'], ['nuvens', 'clouds', 'Nuvens'], ['nublado', 'cloud', 'Nublado'], ['garoa', 'drizzle', 'Garoa'],
  ['chuva', 'rain', 'Chuva'], ['temporal', 'storm', 'Temporal'], ['neblina', 'fog', 'Neblina'], ['neve', 'snow', 'Neve'],
];

/* Ajudas para montar a página ---------------------------------------------------------------- */

function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith('on')) element.addEventListener(key.slice(2), value);
    else if (key === 'style') for (const [name, v] of Object.entries(value)) element.style.setProperty(name, v);
    else if (['value', 'checked', 'selected', 'disabled'].includes(key)) element[key] = value;
    else element.setAttribute(key, value === true ? '' : value);
  }
  element.append(...children.flat(3).filter((c) => c !== null && c !== undefined && c !== false));
  return element;
}

const button = (text, onclick, kind = '', name = null) =>
  h('button', { class: `button ${kind}`, type: 'button', onclick }, name && icon(name), text);
const iconButton = (name, label, onclick, kind = '') =>
  h('button', { class: `icon-button ${kind}`, type: 'button', title: label, 'aria-label': label, onclick }, icon(name));
const field = (label, input) => h('label', { class: 'field' }, h('span', {}, label), input);

function toggle(label, about, on, onchange) {
  const input = h('input', { type: 'checkbox', role: 'switch', checked: on, onchange: () => onchange(input.checked) });
  return h('label', { class: 'switch' }, h('span', {}, label, about && h('small', {}, about)), input);
}

function segments(options, current, onpick) {
  const buttons = options.map(([value, label]) =>
    h('button', {
      type: 'button', 'aria-pressed': String(value === current),
      onclick: (e) => {
        buttons.forEach((b) => b.setAttribute('aria-pressed', String(b === e.currentTarget)));
        onpick(value);
      },
    }, label));
  return h('div', { class: 'segments', role: 'group' }, buttons);
}

function slider(label, unit, value, [min, max, step], onchange) {
  const shown = h('b');
  const input = h('input', { type: 'range', min, max, step, value, 'aria-label': label });
  const show = () => {
    shown.textContent = `${input.value}${unit}`;
    input.style.setProperty('--fill', `${((input.value - min) / (max - min)) * 100}%`);
  };
  input.addEventListener('input', () => { show(); onchange(Number(input.value)); });
  input.addEventListener('change', () => { app.gesture = null; });
  show();
  return h('div', { class: 'field' }, h('div', { class: 'range-head' }, h('span', {}, label), shown), input);
}

function toast(message, { bad = false, action = null, onaction = null } = {}) {
  const card = h('div', { class: `toast ${bad ? 'bad' : ''}` }, h('span', {}, message),
    action && h('button', { type: 'button', onclick: () => { card.remove(); onaction(); } }, action));
  $('#toasts').append(card);
  while ($('#toasts').children.length > 3) $('#toasts').firstChild.remove();
  setTimeout(() => card.remove(), bad ? 8000 : 5500);
}

/// Um pedaço da página que se refaz sozinho quando os dados de que depende mudam.
const watched = new Set();
function watch(key, render, tag = 'div') {
  const holder = h(tag);
  holder.refresh = () => {
    const now = JSON.stringify(key());
    if (holder.seen === now) return;
    holder.seen = now;
    holder.replaceChildren(...[render()].flat(3).filter(Boolean));
  };
  holder.refresh();
  watched.add(holder);
  return holder;
}

/* Conversa com o programa -------------------------------------------------------------------- */

async function request(path, { method = 'GET', json, body } = {}) {
  const answer = await fetch(`/api/${path}`, {
    method, body: json === undefined ? body : JSON.stringify(json), headers: { 'X-Telinha': '1', 'X-Pagina': page },
  });
  if (answer.ok) return (answer.headers.get('Content-Type') || '').includes('json') ? answer.json() : answer;
  if (answer.status === 409) { stepAside(true); throw new Error('Outra janela está em uso.'); }
  const { erro } = await answer.json().catch(() => ({}));
  throw Object.assign(new Error(erro || 'O programa não respondeu como esperado.'), { known: true });
}

/// Mostra o erro ao usuário, menos quando o programa fechou: para isso há um aviso próprio.
function report(error) {
  if (error.known) toast(error.message, { bad: true });
}

let saving = false, unsaved = false;
async function save() {
  unsaved = true;
  if (saving) return;
  saving = true;
  $('#saved').textContent = 'Salvando…';
  while (unsaved) {
    unsaved = false;
    try {
      await request('config', { method: 'PUT', json: app.cfg });
      $('#saved').textContent = 'Salvo';
    } catch (error) {
      $('#saved').textContent = 'Não salvo';
      report(error);
    }
  }
  saving = false;
}

/// Fora de uma call, a tela que mostra a call ficaria vazia: aí entra a de exemplo.
const exampleCall = () => app.sim.call ?? (!app.now?.discord.canal && blocks().some((b) => b.tipo === 'call'));

const simulate = () => {
  app.example = exampleCall();
  return request('simular', { method: 'POST', json: { ...app.sim, call: app.example, tela: app.screen } }).catch(report);
};

/// Quando uma call de verdade começa, a de exemplo dá lugar a ela. Quando acaba, volta.
function followCall() {
  const inCall = Boolean(app.now.discord.canal);
  if (inCall !== app.inCall) app.sim.call = null;
  app.inCall = inCall;
  if (exampleCall() === app.example) return;
  app.example = exampleCall();
  drawSimulator();
  if (app.holding) simulate();
}

/// Muda a configuração, guarda o passo para desfazer e salva. Com o mesmo `gesture`, várias
/// mudanças seguidas (arrastar, digitar) contam como um passo só.
function change(edit, gesture = null) {
  const before = JSON.stringify(app.cfg);
  edit(app.cfg);
  if (JSON.stringify(app.cfg) === before) return;
  if (!gesture || gesture !== app.gesture) {
    app.undo.push({ cfg: before, screen: app.screen, block: app.block });
    if (app.undo.length > 120) app.undo.shift();
  }
  app.gesture = gesture;
  app.redo = [];
  save();
  drawGrid();
  drawHistory();
}

function travel(from, to) {
  const step = from.pop();
  if (!step) return;
  to.push({ cfg: JSON.stringify(app.cfg), screen: app.screen, block: app.block });
  const old = new Map(app.cfg.telas.map((t, i) => [JSON.stringify(t), thumbs[i]])), position = app.cfg.posicao;
  app.cfg = JSON.parse(step.cfg);
  // As miniaturas das telas que não mudaram continuam valendo.
  const kept = (t) => portrait(position) === portrait() && old.get(JSON.stringify(t));
  thumbs.splice(0, Infinity, ...app.cfg.telas.map((t) => kept(t) || null));
  app.gesture = null;
  save();
  select(Math.min(step.screen, app.cfg.telas.length - 1), step.block);
  drawAll();
}

/* Telas e blocos ----------------------------------------------------------------------------- */

const portrait = (position = app.cfg.posicao) => position.startsWith('em-pe');
const gridSize = () => (portrait() ? [16, 24] : [24, 16]);
const screen = () => app.cfg.telas[app.screen];
const blocks = () => screen().blocos;
const selected = () => blocks()[app.block];

function select(screenIndex, blockIndex = -1) {
  const moved = screenIndex !== app.screen;
  app.screen = screenIndex;
  app.block = blockIndex < blocks().length ? blockIndex : -1;
  app.gesture = null;
  closePopover();
  if (moved) {
    app.sim.call = null;
    simulate();
    drawSimulator();
  }
  drawScreens();
  drawGrid();
  drawProperties();
}

/// Procura um lugar livre. Se não há, diminui o bloco e, por fim, põe no meio.
function freePlace(w, h) {
  const [columns, rows] = gridSize();
  const free = (x, y, w, h) => blocks().every((b) => x + w <= b.x || b.x + b.w <= x || y + h <= b.y || b.y + b.h <= y);
  for (let less = 0; less < 5; less++) {
    const [tw, th] = [clamp(w - less, 4, columns), clamp(h - less, 2, rows)];
    for (let y = 0; y + th <= rows; y++) {
      for (let x = 0; x + tw <= columns; x++) if (free(x, y, tw, th)) return { x, y, w: tw, h: th };
    }
  }
  [w, h] = [Math.min(w, columns), Math.min(h, rows)];
  return { x: Math.floor((columns - w) / 2), y: Math.floor((rows - h) / 2), w, h };
}

/// Um bloco novo do tipo pedido, com dado escolhido ou o de costume.
function makeBlock(type, data = null) {
  const kind = TYPES[type];
  const block = { tipo: type, w: kind.w, h: kind.h };
  if (kind.can.includes('data')) block.dado = data || kind.data;
  if (kind.extras && !data) block.extras = [...kind.extras];
  if (kind.bare) block.fundo = 'nenhum';
  if (type === 'texto') block.texto = 'Olá!';
  if (type === 'fotos') block.fotos = app.photos.slice(0, 12);
  return block;
}

function addBlock(block, place = null) {
  const [columns, rows] = gridSize();
  const spot = place
    ? { ...place, w: Math.min(block.w, columns - place.x), h: Math.min(block.h, rows - place.y) }
    : freePlace(block.w, block.h);
  change(() => blocks().push({ ...block, ...spot }));
  select(app.screen, blocks().length - 1);
  if (block.tipo === 'call') { simulate(); drawSimulator(); }
}

function removeBlock() {
  if (!selected()) return;
  change(() => blocks().splice(app.block, 1));
  select(app.screen);
  toast('Bloco apagado', { action: 'Desfazer', onaction: () => travel(app.undo, app.redo) });
}

/* Palco: a imagem real da telinha com os blocos por cima ------------------------------------- */

const cell = () => $('#grid').clientWidth / gridSize()[0];

function fitStage() {
  const bench = $('#bench'), [columns, rows] = gridSize();
  const [w, hgt] = [columns * CELL, rows * CELL];
  const scale = clamp(Math.min((bench.clientWidth - 70) / w, (bench.clientHeight - 46) / hgt), 0.3, 2.4);
  $('#live').style.width = `${Math.round(w * scale)}px`;
  $('#live').style.height = `${Math.round(hgt * scale)}px`;
  $('#grid').style.setProperty('--cell', `${(w * scale) / columns}px`);
}

function drawGrid() {
  const [columns, rows] = gridSize();
  const place = (b) => ({
    left: `${(b.x / columns) * 100}%`, top: `${(b.y / rows) * 100}%`,
    width: `${(b.w / columns) * 100}%`, height: `${(b.h / rows) * 100}%`,
  });
  const boxes = blocks().map((b, i) => h('div', {
    class: `block ${i === app.block ? 'on' : ''}`, style: place(b), tabindex: 0, role: 'button', 'data-block': i,
    'aria-label': `${TYPES[b.tipo].name}, coluna ${b.x + 1}, linha ${b.y + 1}`, title: TYPES[b.tipo].name,
    onpointerdown: (e) => startMove(e, i), onfocus: (e) => e.target.matches(':focus-visible') && i !== app.block && select(app.screen, i),
  }, i === app.block && handles()));
  const focused = document.activeElement?.closest?.('.block') !== null && $('#grid').contains(document.activeElement);
  $('#grid').replaceChildren(...boxes);
  if (focused) boxes[app.block]?.focus({ preventScroll: true });
}

function handles() {
  const spots = { nw: [0, 0], n: [50, 0], ne: [100, 0], e: [100, 50], se: [100, 100], s: [50, 100], sw: [0, 100], w: [0, 50] };
  return Object.entries(spots).map(([side, [left, top]]) => h('div', {
    class: 'handle', style: { left: `${left}%`, top: `${top}%`, cursor: `${side}-resize` },
    onpointerdown: (e) => startResize(e, side),
  }));
}

/// Acompanha o ponteiro até ele ser solto.
function follow(event, onmove, onend = () => {}) {
  if (event.button !== 0) return;
  event.preventDefault();
  event.stopPropagation();
  const stop = (e) => {
    removeEventListener('pointermove', onmove);
    removeEventListener('pointerup', stop);
    removeEventListener('pointercancel', stop);
    $('#grid').classList.remove('busy');
    onend(e);
    app.gesture = null;
  };
  addEventListener('pointermove', onmove);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}

function startMove(event, i) {
  if (event.button !== 0) return;
  if (i !== app.block) select(app.screen, i);
  const b = selected(), from = { x: b.x, y: b.y }, size = cell(), [columns, rows] = gridSize();
  follow(event, (e) => {
    $('#grid').classList.add('busy');
    const x = clamp(from.x + Math.round((e.clientX - event.clientX) / size), 0, columns - b.w);
    const y = clamp(from.y + Math.round((e.clientY - event.clientY) / size), 0, rows - b.h);
    if (x !== selected().x || y !== selected().y) change(() => Object.assign(selected(), { x, y }), 'mover');
  }, drawProperties);
  $('#grid').children[app.block]?.focus({ preventScroll: true });
}

function startResize(event, side) {
  const from = { ...selected() }, size = cell(), [columns, rows] = gridSize();
  follow(event, (e) => {
    $('#grid').classList.add('busy');
    const dx = Math.round((e.clientX - event.clientX) / size), dy = Math.round((e.clientY - event.clientY) / size);
    let { x, y, w, h: height } = from;
    if (side.includes('e')) w = clamp(w + dx, 2, columns - x);
    if (side.includes('s')) height = clamp(height + dy, 1, rows - y);
    if (side.includes('w')) { const nx = clamp(x + dx, 0, x + w - 2); w += x - nx; x = nx; }
    if (side.includes('n')) { const ny = clamp(y + dy, 0, y + height - 1); height += y - ny; y = ny; }
    const b = selected();
    if (b.x !== x || b.y !== y || b.w !== w || b.h !== height) {
      change(() => Object.assign(selected(), { x, y, w, h: height }), 'tamanho');
    }
  }, drawProperties);
}

/// Arrasta algo da biblioteca para a tela. Um clique sem arrastar põe no primeiro lugar livre.
function drag(event, { label, block, ondrop = null }) {
  const start = { x: event.clientX, y: event.clientY };
  let ghost = null, spot = null, target = -1;
  const landing = h('div', { class: 'landing' });
  follow(event, (e) => {
    if (!ghost && Math.hypot(e.clientX - start.x, e.clientY - start.y) < 6) return;
    if (!ghost) {
      ghost = h('div', { class: 'ghost' }, label);
      document.body.append(ghost);
      $('#grid').classList.add('busy');
    }
    ghost.style.left = `${e.clientX}px`;
    ghost.style.top = `${e.clientY}px`;
    const box = $('#grid').getBoundingClientRect(), size = cell(), [columns, rows] = gridSize();
    const inside = e.clientX > box.left && e.clientX < box.right && e.clientY > box.top && e.clientY < box.bottom;
    // Um dado solto em cima de um bloco troca o dado dele.
    const over = inside && ondrop ? document.elementFromPoint(e.clientX, e.clientY)?.closest('.block') : null;
    target = over && TYPES[blocks()[over.dataset.block].tipo].can.includes('data') ? Number(over.dataset.block) : -1;
    document.querySelectorAll('.block.target').forEach((b) => b.classList.remove('target'));
    if (target >= 0) over.classList.add('target');
    spot = null;
    landing.remove();
    if (inside && target < 0) {
      const w = Math.min(block.w, columns), height = Math.min(block.h, rows);
      spot = {
        x: clamp(Math.round((e.clientX - box.left) / size - w / 2), 0, columns - w),
        y: clamp(Math.round((e.clientY - box.top) / size - height / 2), 0, rows - height),
      };
      for (const [name, v] of [['left', spot.x], ['top', spot.y], ['width', w], ['height', height]]) landing.style[name] = `${v * size}px`;
      $('#grid').append(landing);
    }
  }, () => {
    ghost?.remove();
    landing.remove();
    document.querySelectorAll('.block.target').forEach((b) => b.classList.remove('target'));
    if (!ghost) return addBlock(block);
    if (target >= 0) return ondrop(target);
    if (spot) addBlock(block, spot);
  });
}

/* A imagem que está na telinha --------------------------------------------------------------- */

const palette = new Uint32Array(65536);
for (let p = 0; p < 65536; p++) {
  const r = Math.round((p >> 11) * 255 / 31), g = Math.round((p >> 5 & 63) * 255 / 63), b = Math.round((p & 31) * 255 / 31);
  palette[p] = 0xff000000 | b << 16 | g << 8 | r;
}

function showFrame(pixels, width) {
  const live = $('#live'), height = pixels.length / width;
  if (live.width !== width || live.height !== height) [live.width, live.height] = [width, height];
  const image = new ImageData(width, height), out = new Uint32Array(image.data.buffer);
  for (let i = 0; i < pixels.length; i++) out[i] = palette[pixels[i]];
  live.getContext('2d').putImageData(image, 0, 0);
  const ambient = $('#ambient');
  ambient.getContext('2d').drawImage(live, 0, 0, ambient.width, ambient.height);
}

async function watchFrames() {
  let seen = 0;
  for (;;) {
    if (document.hidden || app.away) { await pause(300); continue; }
    try {
      const answer = await request(`quadro?depois=${seen}`);
      setOnline(true);
      if (answer.status === 204) continue;
      seen = Number(answer.headers.get('X-Quadro'));
      showFrame(new Uint16Array(await answer.arrayBuffer()), Number(answer.headers.get('X-Largura')));
    } catch {
      if (app.away) continue;
      setOnline(false);
      seen = 0;
      await pause(1200);
    }
  }
}

function setOnline(online) {
  if (online === app.online) return;
  app.online = online;
  $('#offline').hidden = online;
  // O programa pode ter sido aberto de novo com outra configuração.
  if (online) load().catch(() => {});
}

function stepAside(away) {
  app.away = away;
  $('#away').hidden = !away;
  if (away) $('#away button').focus();
}

/// Volta a mandar na telinha, com o que a outra janela tiver mudado.
function useHere() {
  stepAside(false);
  [app.undo, app.redo, app.gesture] = [[], [], null];
  load().catch(() => {});
}

/// Sem uso por este tempo, o editor solta a telinha. Sem isto, uma página esquecida aberta
/// impediria a tela do jogo ou da call de aparecer.
const LET_GO = 12000;
let lastUse = performance.now();

function hold(on) {
  if (on === app.holding) return;
  app.holding = on;
  document.body.classList.toggle('watching', !on);
  if (on) simulate();
  else request('simular', { method: 'POST', json: {} }).catch(() => {});
}

function touch() {
  lastUse = performance.now();
  if (app.cfg && !app.away) hold(true);
}

async function refresh() {
  if (document.hidden || !app.online || app.away) return;
  try {
    app.now = await request('agora');
  } catch { return; }
  app.data = new Map(app.now.dados.map((d) => [d.id, d]));
  for (const holder of watched) {
    if (holder.isConnected) holder.refresh();
    else if (holder.wasShown) watched.delete(holder);
    holder.wasShown ||= holder.isConnected;
  }
  document.querySelectorAll('[data-live]').forEach((element) => {
    element.textContent = app.data.get(element.dataset.live)?.texto ?? '--';
  });
  if (!app.playing && app.sim.minuto === null) drawClock();
  followCall();
  hold(app.playing || document.hasFocus() || performance.now() - lastUse < LET_GO);
  if (app.holding && app.now.tela !== app.screen) simulate();
  $('#watching').textContent = `Ao vivo: ${app.cfg.telas[app.now.tela]?.nome ?? ''}`;
}

/* Biblioteca de dados ------------------------------------------------------------------------ */

const dataName = (id) => app.data.get(id)?.nome || 'Dado que não existe mais';
const dataColor = (id) => app.data.get(id)?.cor || '#888888';

function dataRow(d, props) {
  return h('button', { class: 'data', type: 'button', style: { '--c': d.cor }, ...props },
    h('i'), h('span', {}, d.nome), h('b', { 'data-live': d.id }, d.texto));
}

/// Lista de dados com busca. `row` monta cada linha.
function dataList(row, numbersOnly = false) {
  const list = h('div', { class: 'data-list' });
  const plain = (text) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
  const input = h('input', { class: 'input', type: 'search', placeholder: 'Buscar', 'aria-label': 'Buscar dado', oninput: () => show() });
  function show() {
    const wanted = plain(input.value.trim());
    let group = '';
    list.replaceChildren();
    for (const d of app.data.values()) {
      if (numbersOnly && !d.numero && d.valor !== '--') continue;
      if (wanted && !plain(`${d.nome} ${d.grupo} ${d.id}`).includes(wanted)) continue;
      if (d.grupo !== group) list.append(h('h3', {}, (group = d.grupo)));
      list.append(row(d));
    }
    if (!list.children.length) list.append(h('p', { class: 'hint' }, 'Nada com esse nome.'));
  }
  show();
  return [h('div', { class: 'search' }, icon('search'), input), list];
}

function closePopover() {
  document.querySelector('.popover')?.remove();
}

/// Abre a lista de dados ao lado de um botão.
function pickData(anchor, onpick, numbersOnly = false) {
  closePopover();
  const box = anchor.getBoundingClientRect();
  const popover = h('div', { class: 'popover', role: 'dialog', 'aria-label': 'Escolher dado' },
    dataList((d) => dataRow(d, { onclick: () => { closePopover(); onpick(d.id); } }), numbersOnly));
  document.body.append(popover);
  const left = box.left - popover.offsetWidth - 10;
  popover.style.left = `${left > 8 ? left : Math.min(box.right + 10, innerWidth - popover.offsetWidth - 8)}px`;
  popover.style.top = `${clamp(box.top - 40, 66, innerHeight - popover.offsetHeight - 12)}px`;
  popover.querySelector('input').focus();
}

/* Propriedades do bloco ---------------------------------------------------------------------- */

const edit = (values, gesture = null) => change(() => {
  for (const [key, value] of Object.entries(values)) {
    if (value === null || value === undefined) delete selected()[key];
    else selected()[key] = value;
  }
}, gesture);

/// Troca o dado do bloco. O título e o máximo eram do dado antigo, então voltam ao automático.
function changeData(id) {
  edit({ dado: id, titulo: null, max: null });
  drawProperties();
}

function blockPanel(b) {
  const type = TYPES[b.tipo], can = (what) => type.can.includes(what);
  const parts = [];
  if (can('data')) {
    parts.push(h('div', { class: 'field' }, h('span', {}, 'Dado'), h('button', {
      class: 'picker', type: 'button', style: { '--c': dataColor(b.dado) },
      onclick: (e) => pickData(e.currentTarget, changeData),
    }, h('i'), h('span', {}, dataName(b.dado)), h('b', { 'data-live': b.dado }, app.data.get(b.dado)?.texto))));
  }
  if (can('text')) parts.push(textFields(b));
  if (can('clock')) {
    parts.push(
      toggle('Letras de vidro', 'O céu aparece através dos números', b.letras_de_vidro !== false, (on) => { edit({ letras_de_vidro: on }); drawProperties(); }),
      toggle('Data embaixo', '', b.data !== false, (on) => edit({ data: on })),
      toggle('Segundos', '', !!b.com_segundos, (on) => edit({ com_segundos: on })),
    );
  }
  if (can('photos')) {
    parts.push(
      h('div', { class: 'field' }, h('span', {}, 'Fotos deste bloco'), photoChoice(b.fotos || [], (list) => edit({ fotos: list }))),
      slider('Troca de foto a cada', ' s', b.segundos || 30, [5, 300, 5], (n) => edit({ segundos: n }, 'segundos')),
    );
  }
  if (can('title')) {
    const automatic = app.data.get(b.dado)?.titulo || type.name;
    parts.push(field('Título', h('input', {
      class: 'input', value: b.titulo ?? '', placeholder: automatic, maxlength: 30,
      oninput: (e) => edit({ titulo: e.target.value || null }, 'titulo'), onchange: () => { app.gesture = null; },
    })));
  }
  if (can('extras')) parts.push(extraFields(b));
  const colored = can('color') && !(b.tipo === 'relogio' && b.letras_de_vidro !== false);
  if (colored) parts.push(h('div', { class: 'field' }, h('span', {}, 'Cor'), colorChoice(b.cor, 'Automática', (cor) => edit({ cor }, 'cor'))));
  if (b.tipo !== 'fotos') {
    parts.push(h('div', { class: 'field' }, h('span', {}, 'Fundo do bloco'),
      segments([['vidro', 'Vidro'], ['escuro', 'Escuro'], ['nenhum', 'Sem fundo']], b.fundo || 'vidro', (fundo) => edit({ fundo }))));
  }
  if (can('max')) {
    const automatic = app.data.get(b.dado)?.medida ? 'Automático' : 'Maior valor recente';
    parts.push(field('Valor que enche a barra', h('input', {
      class: 'input', type: 'number', min: 0, step: 'any', value: b.max ?? '', placeholder: automatic,
      oninput: (e) => edit({ max: Number(e.target.value) > 0 ? Number(e.target.value) : null }, 'max'), onchange: () => { app.gesture = null; },
    })));
  }
  parts.push(sizeFields(b));
  return [
    h('div', { class: 'title-row' }, h('h2', {}, type.name),
      iconButton('back', 'Pôr atrás dos outros', () => reorder(0)),
      iconButton('front', 'Pôr na frente dos outros', () => reorder(blocks().length - 1)),
      iconButton('copy', 'Duplicar (Ctrl+D)', duplicateBlock),
      iconButton('trash', 'Apagar (Delete)', removeBlock, 'danger')),
    ...parts,
  ];
}

function reorder(to) {
  change(() => blocks().splice(to, 0, ...blocks().splice(app.block, 1)));
  select(app.screen, to);
}

function duplicateBlock() {
  if (!selected()) return;
  const { x, y, ...block } = copy(selected());
  addBlock(block);
}

function sizeFields(b) {
  const [columns, rows] = gridSize();
  const make = (label, key, low, high) => field(label, h('input', {
    class: 'input', type: 'number', min: low, max: high(), value: b[key] + (key === 'x' || key === 'y' ? 1 : 0),
    onchange: (e) => {
      const shift = key === 'x' || key === 'y' ? 1 : 0;
      edit({ [key]: clamp(Math.round(Number(e.target.value) || low), low, high()) - shift });
      drawProperties();
    },
  }));
  return h('div', { class: 'quad' },
    make('Coluna', 'x', 1, () => columns - selected().w + 1), make('Linha', 'y', 1, () => rows - selected().h + 1),
    make('Largura', 'w', 2, () => columns - selected().x), make('Altura', 'h', 1, () => rows - selected().y));
}

function textFields(b) {
  const input = h('textarea', {
    class: 'input', rows: 3, maxlength: 300, 'aria-label': 'Texto', oninput: () => edit({ texto: input.value }, 'texto'), onchange: () => { app.gesture = null; },
  });
  input.value = b.texto || '';
  return h('div', { class: 'field' }, h('span', {}, 'Texto'), input,
    h('div', {}, button('Inserir dado', (e) => pickData(e.currentTarget, (id) => {
      input.setRangeText(`{${id}}`, input.selectionStart, input.selectionEnd, 'end');
      input.focus();
      edit({ texto: input.value });
    }), 'quiet', 'plus')));
}

function extraFields(b) {
  const list = b.extras || [];
  const chips = list.map((id, i) => h('span', { class: 'chip', style: { '--c': dataColor(id) } }, h('i'), dataName(id),
    h('button', { type: 'button', 'aria-label': `Tirar ${dataName(id)}`, onclick: () => { edit({ extras: list.filter((_, n) => n !== i) }); drawProperties(); } }, icon('close'))));
  const add = list.length < 3 && h('button', {
    class: 'chip add', type: 'button',
    onclick: (e) => pickData(e.currentTarget, (id) => { edit({ extras: [...list, id] }); drawProperties(); }),
  }, icon('plus'), 'Adicionar');
  return h('div', { class: 'field' }, h('span', {}, 'Dados de apoio'), h('div', { class: 'chips' }, chips, add));
}

function colorChoice(current, automatic, onpick) {
  const holder = h('div', { class: 'swatches' });
  const show = (color) => {
    const pick = (value) => () => { app.gesture = null; onpick(value); show(value); };
    const custom = color && !COLORS.includes(color.toUpperCase());
    holder.replaceChildren(...[
      automatic && h('button', { class: 'swatch auto', type: 'button', 'aria-pressed': String(!color), onclick: pick(null) }, automatic),
      ...COLORS.map((c) => h('button', { class: 'swatch', type: 'button', style: { '--c': c }, 'aria-label': `Cor ${c}`, 'aria-pressed': String(color?.toUpperCase() === c), onclick: pick(c) })),
      h('span', { class: `swatch ${custom ? '' : 'custom'}`, style: { '--c': color || '#fff' }, 'aria-pressed': String(!!custom), title: 'Outra cor' },
        h('input', { type: 'color', value: color || '#5ab2ff', 'aria-label': 'Outra cor', oninput: (e) => onpick(e.target.value.toUpperCase()), onchange: (e) => { app.gesture = null; show(e.target.value.toUpperCase()); } })),
    ].filter(Boolean));
  };
  show(current);
  return holder;
}

/* Propriedades da tela ----------------------------------------------------------------------- */

const editScreen = (values, gesture = null) => change(() => Object.assign(screen(), values), gesture);

function screenPanel(t) {
  const when = t.quando?.tipo || 'sempre', background = t.fundo || { tipo: 'ceu' };
  const starts = {
    ceu: () => ({ tipo: 'ceu' }),
    fotos: () => ({ tipo: 'fotos', fotos: app.photos.slice(0, 12), segundos: 60, ambiente: true }),
    cor: () => ({ tipo: 'cor', cor: '#101522' }),
  };
  return [
    h('div', { class: 'title-row' }, h('h2', {}, 'Esta tela'),
      iconButton('left', 'Mover para a esquerda', () => moveScreen(-1)), iconButton('right', 'Mover para a direita', () => moveScreen(1)),
      iconButton('copy', 'Duplicar tela', duplicateScreen), iconButton('trash', 'Apagar tela', removeScreen, 'danger')),
    field('Nome', h('input', {
      class: 'input', value: t.nome, maxlength: 30, onchange: () => { app.gesture = null; },
      oninput: (e) => { editScreen({ nome: e.target.value }, 'nome'); drawScreens(); },
    })),
    h('div', { class: 'field' }, h('span', {}, 'Fundo'), segments([['ceu', 'Céu vivo'], ['fotos', 'Fotos'], ['cor', 'Cor lisa']], background.tipo, (tipo) => {
      editScreen({ fundo: starts[tipo]() });
      drawProperties();
    })),
    background.tipo === 'fotos' && [
      photoChoice(background.fotos, (fotos) => editScreen({ fundo: { ...screen().fundo, fotos } })),
      slider('Troca de foto a cada', ' s', background.segundos, [5, 600, 5], (n) => editScreen({ fundo: { ...screen().fundo, segundos: n } }, 'segundos')),
      toggle('Acompanhar a luz do dia', 'A foto fica dourada no fim da tarde e escurece à noite', background.ambiente, (on) => editScreen({ fundo: { ...screen().fundo, ambiente: on } })),
    ],
    background.tipo === 'cor' && colorChoice(background.cor, null, (cor) => editScreen({ fundo: { tipo: 'cor', cor } }, 'cor')),
    toggle('Gotas no vidro quando chover', 'Usa o tempo da cidade escolhida', t.gotas !== false, (on) => editScreen({ gotas: on })),
    h('div', { class: 'field' }, h('span', {}, 'Quando aparece'), h('div', { class: 'choices' }, Object.entries(WHEN).map(([tipo, w]) =>
      h('button', {
        class: 'choice', type: 'button', 'aria-pressed': String(tipo === when),
        onclick: () => {
          const extra = { programa: { nomes: [] }, horario: { das: '22:00', ate: '06:00' } };
          if (tipo !== when) editScreen({ quando: { tipo, ...extra[tipo] } });
          drawScreens();
          drawProperties();
        },
      }, icon(w.icon), h('span', {}, w.name, h('small', {}, w.about)))))),
    when === 'programa' && programFields(t.quando),
    when === 'horario' && h('div', { class: 'pair' }, ['das', 'ate'].map((key) => field(key === 'das' ? 'Das' : 'Até', h('input', {
      class: 'input', type: 'time', value: t.quando[key], onchange: (e) => e.target.value && editScreen({ quando: { ...screen().quando, [key]: e.target.value } }),
    })))),
    h('p', { class: 'hint' }, 'Telas com motivo passam na frente das que são sempre. Se duas valerem juntas, ganha a que está mais à esquerda.'),
  ];
}

function programFields(when) {
  const set = (nomes) => { editScreen({ quando: { tipo: 'programa', nomes } }); drawProperties(); };
  const input = h('input', { class: 'input', list: 'programs', placeholder: 'jogo.exe', 'aria-label': 'Nome do programa', onkeydown: (e) => e.key === 'Enter' && add() });
  const add = () => { const name = input.value.trim(); if (name) set([...new Set([...when.nomes, name])]); };
  return h('div', { class: 'field' }, h('span', {}, 'Programas'),
    h('div', { class: 'chips' }, when.nomes.map((name) => h('span', { class: 'chip', style: { '--c': '#62b6ff' } }, h('i'), name,
      h('button', { type: 'button', 'aria-label': `Tirar ${name}`, onclick: () => set(when.nomes.filter((n) => n !== name)) }, icon('close'))))),
    h('div', { class: 'row' }, h('div', { class: 'grow' }, input), button('Incluir', add)),
    h('datalist', { id: 'programs' }, app.machine.programas.map((name) => h('option', { value: name }))),
    h('small', { class: 'hint' }, 'A lista mostra o que está aberto agora no PC.'));
}

function moveScreen(by) {
  const to = app.screen + by;
  if (to < 0 || to >= app.cfg.telas.length) return;
  change((cfg) => cfg.telas.splice(to, 0, ...cfg.telas.splice(app.screen, 1)));
  thumbs.splice(to, 0, ...thumbs.splice(app.screen, 1));
  select(to);
}

function duplicateScreen() {
  if (app.cfg.telas.length >= 20) return toast('São no máximo 20 telas.', { bad: true });
  const twin = { ...copy(screen()), nome: `${screen().nome} 2`.slice(0, 30) };
  change((cfg) => cfg.telas.splice(app.screen + 1, 0, twin));
  thumbs.splice(app.screen + 1, 0, null);
  select(app.screen + 1);
}

function removeScreen() {
  if (app.cfg.telas.length === 1) return toast('É preciso ter pelo menos uma tela.', { bad: true });
  const name = screen().nome;
  change((cfg) => cfg.telas.splice(app.screen, 1));
  thumbs.splice(app.screen, 1);
  app.screen = Math.min(app.screen, app.cfg.telas.length - 1);
  app.sim.call = null;
  simulate();
  drawSimulator();
  select(app.screen);
  toast(`Tela "${name}" apagada`, { action: 'Desfazer', onaction: () => travel(app.undo, app.redo) });
}

function drawProperties() {
  $('#properties').replaceChildren(...(selected() ? blockPanel(selected()) : screenPanel(screen())).flat(2).filter(Boolean));
}

/* Faixa de telas ----------------------------------------------------------------------------- */

/// Miniaturas prontas, na mesma ordem das telas.
const thumbs = [];

async function thumbnail(tela) {
  const answer = await request('miniatura', { method: 'POST', json: { tela, posicao: app.cfg.posicao } });
  return createImageBitmap(await answer.blob());
}

function drawScreens() {
  const tabs = app.cfg.telas.map((t, i) => {
    const canvas = h('canvas', { width: 236, height: 158 });
    if (thumbs[i]) paintThumb(canvas, thumbs[i]);
    return h('button', { class: 'screen-tab', type: 'button', role: 'tab', 'aria-selected': String(i === app.screen), onclick: () => select(i) },
      canvas, h('span', { class: 'name' }, icon(WHEN[t.quando?.tipo || 'sempre'].icon), h('span', {}, t.nome || 'Sem nome')));
  });
  $('#screens').replaceChildren(...tabs, h('button', { class: 'screen-tab', type: 'button', onclick: chooseModel },
    h('span', { class: 'blank' }, icon('plus')), h('span', { class: 'name' }, h('span', {}, 'Nova tela'))));
  $('#screens').children[app.screen]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  loadThumbs();
}

function paintThumb(canvas, image) {
  const fit = Math.min(canvas.width / image.width, canvas.height / image.height);
  const [w, hgt] = [image.width * fit, image.height * fit], pen = canvas.getContext('2d');
  pen.imageSmoothingQuality = 'high';
  pen.clearRect(0, 0, canvas.width, canvas.height);
  pen.drawImage(image, (canvas.width - w) / 2, (canvas.height - hgt) / 2, w, hgt);
}

let loadingThumbs = false;
async function loadThumbs() {
  if (loadingThumbs) return;
  loadingThumbs = true;
  for (let i = 0; i < app.cfg.telas.length; i++) {
    if (thumbs[i]) continue;
    const tela = app.cfg.telas[i];
    try {
      const image = await thumbnail(tela);
      // As telas podem ter mudado de lugar durante a espera.
      const now = app.cfg.telas.indexOf(tela);
      if (now >= 0) {
        thumbs[now] = image;
        paintThumb($('#screens').children[now].querySelector('canvas'), image);
      }
    } catch { break; }
  }
  loadingThumbs = false;
}

/// A miniatura da tela aberta acompanha a imagem ao vivo.
setInterval(async () => {
  if (document.hidden || !app.cfg || !app.online || app.now?.tela !== app.screen || app.sim.teste) return;
  const index = app.screen, canvas = $('#screens').children[index]?.querySelector('canvas');
  thumbs[index] = await createImageBitmap($('#live'));
  if (canvas && index === app.screen) paintThumb(canvas, thumbs[index]);
}, 1500);

/* Nova tela ---------------------------------------------------------------------------------- */

function chooseModel() {
  if (app.cfg.telas.length >= 20) return toast('São no máximo 20 telas.', { bad: true });
  const dialog = h('dialog', { 'aria-label': 'Nova tela', onclose: () => dialog.remove(), onclick: (e) => e.target === dialog && dialog.close() });
  const use = (tela) => () => {
    dialog.close();
    change((cfg) => cfg.telas.push(copy(tela)));
    select(app.cfg.telas.length - 1);
  };
  const cards = app.models.map((model) => {
    const tela = { ...copy(model.tela), nome: model.tela.nome };
    if (portrait()) tela.blocos = arrange(tela.blocos, 16, 24);
    if (tela.fundo?.tipo === 'fotos') tela.fundo.fotos = app.photos.slice(0, 12);
    const image = h('div', { class: 'blank' });
    request('miniatura', { method: 'POST', json: { tela, posicao: app.cfg.posicao } }).then((a) => a.blob())
      .then((blob) => image.replaceWith(h('img', { src: URL.createObjectURL(blob), alt: '' }))).catch(() => {});
    return h('button', { class: 'model', type: 'button', onclick: use(tela) }, image, h('b', {}, model.nome), h('small', {}, model.descricao));
  });
  cards.push(h('button', { class: 'model', type: 'button', onclick: use({ nome: 'Nova tela', quando: { tipo: 'sempre' }, fundo: { tipo: 'ceu' }, gotas: true, blocos: [] }) },
    h('div', { class: 'blank' }, icon('plus')), h('b', {}, 'Em branco'), h('small', {}, 'Só o céu, para montar do zero')));
  dialog.append(h('h2', {}, 'Nova tela'), h('p', { class: 'hint' }, 'Comece por um modelo. Tudo pode ser mudado depois.'), h('div', { class: 'models' }, cards),
    h('div', { class: 'dialog-actions' }, button('Cancelar', () => dialog.close(), 'quiet')));
  document.body.append(dialog);
  dialog.showModal();
}

/// Rearruma os blocos em fileiras quando a grade muda de formato (deitada ou em pé). Quem dividia
/// uma faixa continua junto, em fileiras parecidas.
function arrange(list, columns, rows) {
  const width = (b) => Math.min(b.w, columns);
  const bands = [];
  for (const b of [...list].sort((a, z) => a.y - z.y || a.x - z.x)) {
    const band = bands.at(-1);
    if (band && b.y < band.bottom) { band.items.push(b); band.bottom = Math.max(band.bottom, b.y + b.h); }
    else bands.push({ items: [b], bottom: b.y + b.h });
  }
  const split = (items, limit) => {
    const lines = [];
    for (const b of items) {
      const last = lines.at(-1);
      if (last && last.w + width(b) <= limit) { last.items.push(b); last.w += width(b); last.h = Math.max(last.h, b.h); }
      else lines.push({ items: [b], w: width(b), h: b.h });
    }
    return lines;
  };
  const lines = bands.flatMap(({ items }) => {
    const fewest = split(items, columns).length;
    let limit = Math.max(...items.map(width));
    while (split(items, limit).length > fewest) limit++;
    return split(items, limit);
  });
  const total = () => lines.reduce((sum, l) => sum + l.h, 0);
  while (total() > rows && lines.some((l) => l.h > 1)) lines.reduce((a, l) => (l.h > a.h ? l : a)).h--;
  // A sobra aumenta as fileiras, sem deformar: no máximo um terço a mais.
  const most = lines.map((l) => Math.ceil(l.h * 1.34));
  for (let grew = true; grew && total() < rows;) {
    grew = false;
    lines.forEach((l, i) => { if (l.h < most[i] && total() < rows) { l.h++; grew = true; } });
  }
  const spots = new Map();
  let y = 0, left = rows - total();
  for (const line of lines) {
    if (y + line.h > rows) break;
    let x = 0, spare = columns - line.w;
    line.items.forEach((b, i) => {
      const more = Math.floor(spare / (line.items.length - i));
      spare -= more;
      spots.set(b, { x, y, w: width(b) + more, h: line.h });
      x += width(b) + more;
    });
    y += line.h + left;
    left = 0;
  }
  return list.filter((b) => spots.has(b)).map((b) => ({ ...b, ...spots.get(b) }));
}

/// Onde cada bloco estava na outra posição, para voltar ao desenho original.
const layouts = new Map();
const turned = (list, from, to) => {
  const key = (way, blocos) => way + JSON.stringify(blocos.map(({ x, y, w, h, ...rest }) => rest));
  layouts.set(key(from, list), copy(list));
  const before = layouts.get(key(to, list));
  return before ? copy(before) : arrange(list, ...(to ? [16, 24] : [24, 16]));
};

/* Simulador: outra hora, outro clima --------------------------------------------------------- */

const asMinutes = (text) => (/^\d\d:\d\d$/.test(text || '') ? Number(text.slice(0, 2)) * 60 + Number(text.slice(3)) : null);
const asTime = (minutes) => `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;

function drawClock() {
  const minute = app.sim.minuto ?? app.now?.minuto ?? 720;
  const time = $('#simulator .time'), day = $('#simulator .day input');
  if (!time) return;
  time.textContent = asTime(minute);
  if (document.activeElement !== day || app.playing || app.sim.minuto === null) day.value = minute;
  $('#simulator .live').hidden = app.sim.minuto === null;
}

function setMinute(minute) {
  app.sim.minuto = minute;
  drawClock();
  simulateSoon();
}

let simulating = false, simulateAgain = false;
async function simulateSoon() {
  simulateAgain = true;
  if (simulating) return;
  simulating = true;
  while (simulateAgain) { simulateAgain = false; await simulate(); }
  simulating = false;
}

async function playDay() {
  if (app.playing) { app.playing = false; return; }
  app.playing = true;
  drawSimulator();
  let minute = app.sim.minuto ?? app.now?.minuto ?? 0;
  for (let step = 0; step < 240 && app.playing; step++) {
    minute = (minute + 6) % 1440;
    app.sim.minuto = minute;
    drawClock();
    await Promise.all([simulate(), pause(100)]);
  }
  app.playing = false;
  drawSimulator();
}

/// As cores do dia na barra, com o nascer e o pôr do sol nos lugares certos.
function skyGradient() {
  const rise = asMinutes(app.now?.nasce) ?? 360, set = asMinutes(app.now?.poe) ?? 1080;
  const at = (minute, color) => `${color} ${(clamp(minute, 0, 1440) / 14.4).toFixed(1)}%`;
  return `linear-gradient(90deg, ${[
    at(0, '#0b1230'), at(rise - 60, '#1a2150'), at(rise - 10, '#e58a63'), at(rise + 40, '#8cc4f2'), at((rise + set) / 2, '#3f97ec'),
    at(set - 50, '#8cbcf0'), at(set - 5, '#f0935c'), at(set + 35, '#5a3f78'), at(set + 80, '#141b42'), at(1440, '#0b1230'),
  ].join(', ')})`;
}

function drawSimulator() {
  const pick = (values) => () => { Object.assign(app.sim, values); simulate(); drawSimulator(); };
  const chip = (on, name, label, onclick) => h('button', { type: 'button', 'aria-pressed': String(on), onclick }, icon(name), label);
  $('#simulator').replaceChildren(
    h('div', { class: 'clock-row' },
      h('button', { class: 'icon-button play', type: 'button', title: app.playing ? 'Parar' : 'Ver o dia passar', 'aria-label': app.playing ? 'Parar' : 'Ver o dia passar', onclick: playDay }, icon(app.playing ? 'pause' : 'play')),
      h('span', { class: 'time' }),
      h('div', { class: 'day', style: { '--sky': skyGradient() } }, h('input', {
        type: 'range', min: 0, max: 1439, step: 5, 'aria-label': 'Hora do dia para ver na telinha',
        oninput: (e) => { app.playing = false; setMinute(Number(e.target.value)); },
      })),
      h('button', { class: 'button quiet live', type: 'button', onclick: () => { app.playing = false; app.sim.minuto = null; simulate(); drawSimulator(); } }, 'Voltar para agora')),
    h('div', { class: 'weathers' },
      chip(app.sim.clima === null, 'place', 'Tempo real', pick({ clima: null })),
      WEATHERS.map(([kind, name, label]) => chip(app.sim.clima === kind, name, label, pick({ clima: kind }))),
      h('span', { class: 'gap' }),
      chip(exampleCall(), 'headphones', 'Call de exemplo', pick({ call: !exampleCall() }))));
  drawClock();
}

/* Seções da esquerda ------------------------------------------------------------------------- */

const SECTIONS = {
  blocks: ['blocks', 'Blocos', blocksSection],
  data: ['data', 'Dados', dataSection],
  formulas: ['formula', 'Funções', formulasSection],
  photos: ['photos', 'Fotos', photosSection],
  place: ['place', 'Cidade', placeSection],
  discord: ['call', 'Discord', discordSection],
  device: ['device', 'Aparelho', deviceSection],
};

function openSection(name) {
  app.section = name;
  closePopover();
  drawRail();
  $('#library').replaceChildren(...[SECTIONS[name][2]()].flat(3).filter(Boolean));
  $('#library').scrollTop = 0;
}

function drawRail() {
  $('#rail').replaceChildren(...Object.entries(SECTIONS).map(([name, [picture, label]]) =>
    h('button', { type: 'button', 'aria-current': String(name === app.section), onclick: () => openSection(name) }, icon(picture), label,
      name === 'place' && !app.cfg.local && h('span', { class: 'badge', title: 'Falta escolher a cidade' }))));
}

function blocksSection() {
  return [
    h('h2', {}, 'Blocos'),
    h('p', { class: 'hint' }, 'Arraste para a telinha ou clique para pôr no primeiro lugar livre.'),
    GROUPS.map(([label, types]) => [h('h3', {}, label), h('div', { class: 'tiles' }, types.map((type) =>
      h('div', {
        class: 'tile', role: 'button', tabindex: 0, 'aria-label': `Pôr ${TYPES[type].name}`,
        onpointerdown: (e) => drag(e, { label: TYPES[type].name, block: makeBlock(type) }),
        onkeydown: (e) => (e.key === 'Enter' || e.key === ' ') && addBlock(makeBlock(type)),
      }, sketch(type), h('span', {}, TYPES[type].name))))]),
  ];
}

function dataSection() {
  const row = (d) => {
    const type = d.numero && d.unidade === '%' ? 'anel' : 'numero';
    const text = !d.numero && d.valor !== '--';
    const block = text ? { ...makeBlock('texto'), texto: `{${d.id}}` } : makeBlock(type, d.id);
    return dataRow(d, {
      onpointerdown: (e) => drag(e, {
        label: `${d.nome}: ${d.texto}`, block,
        ondrop: (i) => { select(app.screen, i); changeData(d.id); },
      }),
      onkeydown: (e) => (e.key === 'Enter' || e.key === ' ') && addBlock(block),
    });
  };
  return [h('h2', {}, 'Dados'), h('p', { class: 'hint' }, 'Tudo o que a telinha sabe, ao vivo. Arraste para a tela, ou solte em cima de um bloco para trocar o dado dele.'), dataList(row)];
}

/* Funções */

const IDEAS = [
  { nome: 'Custo da placa por hora', formula: 'gpu.watts / 1000 * 0,95', unidade: 'R$/h', casas: 2, max: 1, about: 'Troque 0,95 pelo preço do seu kWh' },
  { nome: 'Esforço do PC', formula: 'max(cpu.uso; gpu.uso; ram.uso)', unidade: '%', casas: 0, max: 100, about: 'O que estiver mais ocupado' },
  { nome: 'Folga da placa', formula: '100 - gpu.uso', unidade: '%', casas: 0, max: 100, about: 'Quanto ainda sobra para o jogo' },
  { nome: 'Placa x rua', formula: 'gpu.temp - clima.temp', unidade: '°C', casas: 0, max: 60, about: 'Quanto a placa está mais quente que lá fora' },
  { nome: 'Memória somada', formula: 'ram.usada + gpu.vram_usada', unidade: 'GB', casas: 1, max: 40, about: 'RAM e vídeo juntas' },
];

function formulasSection() {
  const open = (f, isNew) => $('#library').replaceChildren(...formulaForm(f, isNew).flat(2).filter(Boolean));
  const card = (f) => h('button', { class: 'card click', type: 'button', onclick: () => open(copy(f), false) },
    h('div', { class: 'row' }, h('span', { class: 'grow' }, f.nome), icon('edit')),
    h('span', { class: 'big', 'data-live': f.id }, app.data.get(f.id)?.texto ?? '--'), h('code', {}, f.formula));
  return [
    h('h2', {}, 'Minhas funções'),
    h('p', { class: 'hint' }, 'Crie dados novos fazendo contas com os que já existem. Eles entram na biblioteca e valem em qualquer bloco.'),
    button('Criar função', () => open({ nome: '', formula: '', unidade: '', casas: 0, max: 100 }, true), 'main wide', 'plus'),
    app.cfg.funcoes.length > 0 && h('div', { class: 'choices' }, app.cfg.funcoes.map(card)),
    h('h3', {}, 'Ideias prontas'),
    h('div', { class: 'choices' }, IDEAS.filter((idea) => !app.cfg.funcoes.some((f) => f.nome === idea.nome)).map(({ about, ...idea }) =>
      h('button', { class: 'choice', type: 'button', onclick: () => open({ ...idea }, true) }, icon('formula'), h('span', {}, idea.nome, h('small', {}, about))))),
  ];
}

function formulaForm(f, isNew) {
  const result = h('div', { class: 'note', role: 'status' }), input = h('textarea', { class: 'input mono', rows: 3, 'aria-label': 'Conta', maxlength: 400, spellcheck: false });
  input.value = f.formula;
  const done = button(isNew ? 'Criar função' : 'Salvar', finish, 'main wide');
  let turn = 0, valid = false;
  async function check() {
    f.formula = input.value;
    const mine = ++turn;
    let message = 'Escreva uma conta, como gpu.temp - clima.temp', bad = false;
    valid = false;
    if (f.formula.trim()) {
      try {
        const { valor } = await request('formula', { method: 'POST', json: { formula: f.formula } });
        if (mine !== turn) return;
        valid = true;
        message = valor === null ? 'A conta está certa, mas agora falta algum dado para o resultado.'
          : `Agora dá ${valor.toLocaleString('pt-BR', { minimumFractionDigits: f.casas, maximumFractionDigits: f.casas })} ${f.unidade}`;
      } catch (error) {
        if (mine !== turn) return;
        [message, bad] = [error.message, true];
      }
    }
    result.textContent = message;
    result.className = `note ${bad ? 'bad' : ''}`;
    done.disabled = !valid || !f.nome.trim();
  }
  const insert = (text, back = 0) => {
    input.setRangeText(text, input.selectionStart, input.selectionEnd, 'end');
    input.focus();
    input.selectionStart = input.selectionEnd -= back;
    check();
  };
  function finish() {
    const saved = { id: f.id || newId(f.nome), nome: f.nome.trim(), formula: f.formula.trim(), unidade: f.unidade.trim(), casas: f.casas, max: f.max };
    change((cfg) => {
      const at = cfg.funcoes.findIndex((other) => other.id === saved.id);
      if (at >= 0) cfg.funcoes[at] = saved;
      else cfg.funcoes.push(saved);
    });
    toast(isNew ? `"${saved.nome}" já está na biblioteca de dados` : 'Função salva');
    setTimeout(refresh, 300);
    openSection('formulas');
  }
  function remove() {
    change((cfg) => { cfg.funcoes = cfg.funcoes.filter((other) => other.id !== f.id); });
    toast(`"${f.nome}" apagada`, { action: 'Desfazer', onaction: () => { travel(app.undo, app.redo); openSection('formulas'); } });
    openSection('formulas');
  }
  input.addEventListener('input', check);
  check();
  const number = (key, low, high) => h('input', { class: 'input', type: 'number', min: low, max: high, step: 'any', value: f[key], oninput: (e) => { f[key] = clamp(Number(e.target.value) || 0, low, high); check(); } });
  const words = [['média', 'media()', 1], ['maior', 'max()', 1], ['menor', 'min()', 1], ['arredondar', 'arredonda()', 1], ['se… então', 'se( > ; ; )', 8], ['+', ' + ', 0], ['−', ' - ', 0], ['×', ' * ', 0], ['÷', ' / ', 0]];
  return [
    h('div', { class: 'title-row' }, iconButton('left', 'Voltar', () => openSection('formulas')), h('h2', {}, isNew ? 'Nova função' : 'Editar função'), !isNew && iconButton('trash', 'Apagar função', remove, 'danger')),
    field('Nome', h('input', { class: 'input', value: f.nome, maxlength: 40, placeholder: 'Custo do jogo', oninput: (e) => { f.nome = e.target.value; done.disabled = !valid || !f.nome.trim(); } })),
    h('div', { class: 'field' }, h('span', {}, 'Conta'), input,
      h('div', { class: 'chips' },
        h('button', { class: 'chip add', type: 'button', onclick: (e) => pickData(e.currentTarget, (id) => insert(id), true) }, icon('plus'), 'Dado'),
        words.map(([label, text, back]) => h('button', { class: 'chip add', type: 'button', onclick: () => insert(text, back) }, label)))),
    result,
    h('div', { class: 'pair' }, field('Unidade', h('input', { class: 'input', value: f.unidade, maxlength: 8, placeholder: '°C', oninput: (e) => { f.unidade = e.target.value; check(); } })), field('Casas decimais', number('casas', 0, 4))),
    field('Valor que enche a barra', number('max', 0, 1e9)),
    done,
  ];
}

/// "Custo do jogo" vira "f.custo_do_jogo", sem repetir um que já existe.
function newId(name) {
  const base = `f.${name.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '') || 'funcao'}`;
  let id = base;
  for (let n = 2; app.cfg.funcoes.some((f) => f.id === id); n++) id = `${base}_${n}`;
  return id;
}

/* Fotos */

/// Escolhe fotos da galeria para um bloco ou fundo.
function photoChoice(current, onchange) {
  if (!app.photos.length) return button('Enviar fotos', () => openSection('photos'), 'wide', 'upload');
  let list = current.filter((id) => app.photos.includes(id));
  return h('div', { class: 'photos' }, app.photos.map((id) => h('button', {
    class: 'photo', type: 'button', 'aria-label': 'Foto', 'aria-pressed': String(list.includes(id)),
    onclick: (e) => {
      list = list.includes(id) ? list.filter((other) => other !== id) : [...list, id];
      e.currentTarget.setAttribute('aria-pressed', String(list.includes(id)));
      onchange(list);
    },
  }, h('img', { src: `/fotos/${id}.png`, alt: '', loading: 'lazy' }))));
}

function photosSection() {
  const input = h('input', { type: 'file', accept: 'image/*', multiple: true, hidden: true, onchange: () => sendPhotos([...input.files]) });
  const drop = h('label', {
    class: 'drop', tabindex: 0, onkeydown: (e) => (e.key === 'Enter' || e.key === ' ') && input.click(),
    ondragover: (e) => { e.preventDefault(); drop.classList.add('over'); }, ondragleave: () => drop.classList.remove('over'),
  }, icon('upload'), h('b', {}, 'Enviar fotos'), h('span', {}, 'Clique ou solte aqui'), input);
  return [
    h('h2', {}, 'Fotos'),
    h('p', { class: 'hint' }, 'Elas ficam só neste PC. Use como fundo ou dentro de um bloco, passando sozinhas.'),
    drop,
    app.photos.length > 0 && [
      h('div', { class: 'photos' }, app.photos.map((id) => h('div', { class: 'photo' }, h('img', { src: `/fotos/${id}.png`, alt: '', loading: 'lazy' }),
        h('button', { class: 'remove', type: 'button', 'aria-label': 'Apagar foto', title: 'Apagar foto', onclick: () => removePhoto(id) }, icon('trash'))))),
      button('Usar como fundo desta tela', () => {
        editScreen({ fundo: { tipo: 'fotos', fotos: [...app.photos], segundos: 60, ambiente: true } });
        select(app.screen);
      }, 'wide', 'photos'),
      button('Pôr em um bloco', () => addBlock(makeBlock('fotos')), 'wide', 'plus'),
    ],
  ];
}

async function sendPhotos(files) {
  let sent = 0;
  for (const file of files) {
    try {
      const picture = await createImageBitmap(file, { imageOrientation: 'from-image' });
      // Duas vezes a telinha já dá toda a nitidez que ela consegue mostrar.
      const scale = Math.min(1, 960 / Math.max(picture.width, picture.height));
      const canvas = h('canvas', { width: Math.max(8, Math.round(picture.width * scale)), height: Math.max(8, Math.round(picture.height * scale)) });
      const pen = canvas.getContext('2d');
      pen.imageSmoothingQuality = 'high';
      pen.drawImage(picture, 0, 0, canvas.width, canvas.height);
      const body = await new Promise((done) => canvas.toBlob(done, 'image/png'));
      app.photos.push((await request('fotos', { method: 'POST', body })).id);
      sent++;
    } catch (error) {
      toast(error.known ? error.message : `Não consegui abrir "${file.name}". Use JPG, PNG ou WebP.`, { bad: true });
    }
  }
  if (sent) toast(sent === 1 ? 'Foto guardada' : `${sent} fotos guardadas`);
  if (app.section === 'photos') openSection('photos');
  drawProperties();
}

async function removePhoto(id) {
  try {
    await request(`fotos/${id}`, { method: 'DELETE' });
  } catch (error) { return report(error); }
  app.photos = app.photos.filter((other) => other !== id);
  change((cfg) => {
    for (const t of cfg.telas) {
      if (t.fundo?.fotos) t.fundo.fotos = t.fundo.fotos.filter((other) => other !== id);
      for (const b of t.blocos) if (b.fotos) b.fotos = b.fotos.filter((other) => other !== id);
    }
  });
  openSection('photos');
  drawProperties();
}

/* Cidade */

function placeSection() {
  const results = h('div', { class: 'choices' });
  let turn = 0, timer = 0;
  const search = (name) => {
    clearTimeout(timer);
    const mine = ++turn;
    if (name.trim().length < 2) return results.replaceChildren();
    timer = setTimeout(async () => {
      try {
        const places = await request(`cidades?nome=${encodeURIComponent(name)}`);
        if (mine !== turn) return;
        results.replaceChildren(...places.map((p) => h('button', { class: 'choice', type: 'button', onclick: () => choose(p) }, icon('place'), h('span', {}, p.nome, h('small', {}, p.regiao)))));
        if (!places.length) results.append(h('p', { class: 'hint' }, 'Nenhuma cidade com esse nome.'));
      } catch (error) {
        if (mine === turn) results.replaceChildren(h('p', { class: 'note bad' }, error.message));
      }
    }, 350);
  };
  const choose = (local) => { change((cfg) => { cfg.local = local; }); openSection('place'); drawSimulator(); toast(`Agora o céu é o de ${local.nome}`); };
  const input = h('input', { class: 'input', type: 'search', placeholder: 'Buscar cidade', 'aria-label': 'Buscar cidade', oninput: () => search(input.value) });
  const local = app.cfg.local;
  return [
    h('h2', {}, 'Cidade'),
    h('p', { class: 'hint' }, 'O céu da telinha segue o sol daí: amanhece, escurece e fica molhado quando chove.'),
    local && h('div', { class: 'card' }, h('div', {}, h('b', {}, local.nome), h('div', { class: 'hint' }, local.regiao)),
      watch(() => [app.now?.clima, app.now?.nasce, app.now?.poe], () => {
        const w = app.now?.clima;
        if (!w?.pronto) return h('p', { class: 'hint' }, w?.erro ? `Sem o clima agora: ${w.erro}. Vou continuar tentando.` : 'Buscando o clima…');
        return [h('div', { class: 'big' }, `${Math.round(w.temp)}° · ${w.descricao}`),
          h('p', { class: 'hint' }, `Máxima ${Math.round(w.max)}°, mínima ${Math.round(w.min)}°`),
          h('p', { class: 'hint' }, `O sol nasce às ${app.now.nasce} e se põe às ${app.now.poe}`)];
      }),
      button('Tirar a cidade', () => { change((cfg) => { cfg.local = null; }); openSection('place'); }, 'quiet')),
    h('div', { class: 'search' }, icon('search'), input), results,
    h('p', { class: 'hint' }, 'Clima da ', h('a', { href: 'https://open-meteo.com/', target: '_blank', rel: 'noreferrer' }, 'Open-Meteo'), ', grátis para uso não comercial. São estimativas de previsão. Só a posição aproximada da cidade sai do seu PC.'),
  ];
}

/* Discord */

function discordSection() {
  const portal = h('a', { href: 'https://discord.com/developers/applications', target: '_blank', rel: 'noreferrer' }, 'página de aplicativos do Discord');
  const input = h('input', { class: 'input mono', inputmode: 'numeric', placeholder: 'Application ID', value: app.cfg.discord, maxlength: 24, 'aria-label': 'Application ID do Discord' });
  const act = (acao) => request('discord', { method: 'POST', json: { acao } }).then(refresh).catch(report);
  async function connect() {
    const id = input.value.trim();
    if (!/^\d{15,24}$/.test(id)) return toast('O Application ID é um número com 17 a 20 algarismos.', { bad: true });
    change((cfg) => { cfg.discord = id; });
    await pause(400);
    act('conectar');
  }
  const state = watch(() => app.now?.discord, () => {
    const d = app.now?.discord;
    const line = (kind, text) => h('div', { class: 'note row' }, h('span', { class: `dot ${kind}` }), h('span', { class: 'grow' }, text));
    if (!d || d.estado === 'desligado') return null;
    if (d.estado === 'conectado') return [line('good', d.canal ? `Conectado como ${d.conta}. Na call "${d.canal}": ${d.pessoas === 1 ? 'só você' : `${d.pessoas} pessoas`}.` : `Conectado como ${d.conta}. Entre em uma call para ver na telinha.`)];
    if (d.estado === 'fechado') return [line('wait', 'O Discord não está aberto neste PC. Abra o aplicativo: a versão do navegador não serve.')];
    if (d.estado === 'pedindo') return [line('wait', 'Abra o Discord e clique em Autorizar.')];
    return [d.erro ? h('div', { class: 'note bad' }, d.erro) : line('wait', 'Falta autorizar no Discord.')];
  });
  const steps = [
    h('ol', { class: 'steps' },
      h('li', {}, h('div', {}, h('p', {}, 'Abra a ', portal, ', entre na sua conta e clique em ', h('b', {}, 'New Application'), '. O nome pode ser ', h('b', {}, 'Telinha'), '.'))),
      h('li', {}, h('div', {}, h('p', {}, 'Na página ', h('b', {}, 'OAuth2'), ', ligue ', h('b', {}, 'Public Client'), ' e, em ', h('b', {}, 'Redirects'), ', inclua:'), h('p', {}, h('code', {}, app.redirect)), h('p', {}, 'Salve as mudanças.'))),
      h('li', {}, h('div', {}, h('p', {}, 'Em ', h('b', {}, 'General Information'), ', copie o ', h('b', {}, 'Application ID'), ' e cole aqui:'), input)),
      h('li', {}, h('div', {}, h('p', {}, 'Com o Discord aberto, clique em conectar. Na janela que aparecer nele, clique em ', h('b', {}, 'Autorizar'), ' com o mouse: a tecla Enter recusa.'), button('Conectar', connect, 'main wide')))),
    h('p', { class: 'hint' }, 'É grátis e só se faz uma vez. O Discord exige que cada pessoa tenha o seu próprio aplicativo. A telinha não lê mensagens, só vê a call em que você está.'),
  ];
  const leave = button('Desconectar deste PC', async () => {
    await act('esquecer');
    change((cfg) => { cfg.discord = ''; });
    openSection('discord');
  }, 'quiet wide');
  return [
    h('h2', {}, 'Discord'),
    h('p', { class: 'hint' }, 'Entre em uma call e a telinha mostra quem está nela, quem está falando e quem está mudo.'),
    state,
    // Os passos somem assim que a conexão dá certo.
    watch(() => [Boolean(app.cfg.discord), app.now?.discord.estado === 'conectado'], () => {
      const known = Boolean(app.cfg.discord);
      return [!(known && app.now?.discord.estado === 'conectado') && steps, known && leave];
    }),
  ];
}

/* Aparelho */

function deviceSection() {
  const set = (values, gesture) => change((cfg) => Object.assign(cfg, values), gesture);
  const turn = (posicao) => {
    const was = portrait();
    change((cfg) => {
      cfg.posicao = posicao;
      if (portrait(posicao) !== was) for (const t of cfg.telas) t.blocos = turned(t.blocos, was, !was);
    });
    thumbs.length = 0;
    fitStage();
    select(app.screen);
  };
  const choice = (label, value, options, onpick) => field(label, h('select', { class: 'input', onchange: (e) => onpick(e.target.value) },
    options.map(([v, text]) => h('option', { value: v, selected: v === value }, text))));
  const ports = [['auto', 'Achar sozinha'], ...app.machine.portas.map((p) => [p.nome, p.telinha ? `${p.nome} (telinha)` : p.nome])];
  if (!ports.some(([name]) => name === app.cfg.porta)) ports.push([app.cfg.porta, app.cfg.porta]);
  const nets = [['', 'A mais ativa'], ...app.machine.redes.map((name) => [name, name])];
  if (!nets.some(([name]) => name === app.cfg.rede)) nets.push([app.cfg.rede, app.cfg.rede]);
  const file = h('input', { type: 'file', accept: '.json', hidden: true, onchange: () => openCopy(file.files[0]) });
  return [
    h('h2', {}, 'Aparelho'),
    h('div', { class: 'field' }, h('span', {}, 'Posição'), segments([['deitada', 'Deitada'], ['em-pe', 'Em pé']], portrait() ? 'em-pe' : 'deitada', (v) => turn(app.cfg.posicao.endsWith('invertida') ? `${v}-invertida` : v))),
    toggle('Girar 180°', 'Para quando ela está de cabeça para baixo', app.cfg.posicao.endsWith('invertida'), (on) => turn((portrait() ? 'em-pe' : 'deitada') + (on ? '-invertida' : ''))),
    slider('Brilho de dia', '%', app.cfg.brilho, [1, 100, 1], (brilho) => set({ brilho }, 'brilho')),
    slider('Brilho à noite', '%', app.cfg.brilho_noite, [1, 100, 1], (brilho_noite) => set({ brilho_noite }, 'brilho-noite')),
    h('p', { class: 'hint' }, 'O brilho acompanha o sol da sua cidade. Acima de 50% a telinha esquenta bastante.'),
    choice('Letra', app.cfg.fonte, app.fonts.map((name) => [name, name]), (fonte) => set({ fonte })),
    slider('Tempo em cada tela que reveza', ' s', app.cfg.revezar, [5, 300, 5], (revezar) => set({ revezar }, 'revezar')),
    h('h3', {}, 'Avisos em vermelho'),
    slider('Uso acima de', '%', app.cfg.alerta_uso, [50, 100, 1], (alerta_uso) => set({ alerta_uso }, 'alerta-uso')),
    slider('Temperatura acima de', ' °C', app.cfg.alerta_temperatura, [50, 110, 1], (alerta_temperatura) => set({ alerta_temperatura }, 'alerta-temperatura')),
    h('h3', {}, 'Conexões'),
    choice('Porta USB', app.cfg.porta, ports, (porta) => set({ porta })),
    choice('Rede mostrada', app.cfg.rede, nets, (rede) => set({ rede })),
    h('h3', {}, 'Programa'),
    toggle('Abrir com o Windows', '', app.machine.iniciar, async (on) => {
      try { app.machine.iniciar = (await request('iniciar', { method: 'POST', json: { ligado: on } })).iniciar; } catch (error) { report(error); }
      openSection('device');
    }),
    toggle('Imagem de teste', 'Confere as cores e o lado certo', app.sim.teste, (on) => { app.sim.teste = on; simulate(); }),
    button('Guardar uma cópia da configuração', saveCopy, 'quiet wide', 'copy'),
    h('label', { class: 'button quiet wide' }, icon('upload'), 'Abrir uma cópia', file),
    button('Voltar ao painel inicial', () => {
      const { posicao, local, discord, porta } = app.cfg;
      change(() => { app.cfg = { ...copy(app.defaults), posicao, local, discord, porta }; });
      if (portrait()) change((cfg) => { for (const t of cfg.telas) t.blocos = arrange(t.blocos, 16, 24); });
      thumbs.length = 0;
      app.screen = 0;
      drawAll();
      simulate();
      toast('Painel inicial de volta', { action: 'Desfazer', onaction: () => travel(app.undo, app.redo) });
    }, 'quiet wide', 'always'),
    h('p', { class: 'hint' }, `Telinha ${app.version} · `, h('a', { href: '/licencas.txt', target: '_blank' }, 'licenças')),
  ];
}

function saveCopy() {
  const link = h('a', { href: URL.createObjectURL(new Blob([JSON.stringify(app.cfg, null, 2)], { type: 'application/json' })), download: 'telinha.json' });
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60000);
}

async function openCopy(file) {
  if (!file) return;
  try {
    const cfg = JSON.parse(await file.text());
    await request('config', { method: 'PUT', json: cfg });
    app.undo.push({ cfg: JSON.stringify(app.cfg), screen: 0, block: -1 });
    await load();
    toast('Configuração aberta', { action: 'Desfazer', onaction: () => travel(app.undo, app.redo) });
  } catch (error) {
    // Os detalhes técnicos só ajudariam quem escreveu o arquivo à mão.
    const readable = error.known && !error.message.startsWith('Configuração inválida');
    toast(readable ? error.message : 'Este arquivo não é uma configuração da Telinha.', { bad: true });
  }
}

/* Tudo junto --------------------------------------------------------------------------------- */

function drawHistory() {
  $('#undo').disabled = !app.undo.length;
  $('#redo').disabled = !app.redo.length;
}

function drawAll() {
  fitStage();
  drawHistory();
  drawScreens();
  drawGrid();
  drawProperties();
  drawSimulator();
  openSection(app.section);
}

async function load() {
  const start = await request('inicio');
  Object.assign(app, { cfg: start.config, defaults: start.padrao, models: start.modelos, fonts: start.fontes, version: start.versao, redirect: start.retorno });
  [app.photos, app.machine] = await Promise.all([request('fotos'), request('aparelho')]);
  app.screen = clamp(app.screen, 0, app.cfg.telas.length - 1);
  app.block = -1;
  thumbs.length = 0;
  // Na primeira vez, o mais importante é dizer de onde é o céu.
  if (!app.cfg.local) app.section = 'place';
  touch();
  await simulate();
  // Os valores só existem depois que o programa desenha o primeiro quadro com o editor aberto.
  for (let i = 0; i < 20 && !app.now?.dados.length; i++) { await refresh(); if (!app.now?.dados.length) await pause(120); }
  drawAll();
}

$('#undo').append(icon('undo'));
$('#redo').append(icon('redo'));
$('#undo').addEventListener('click', () => travel(app.undo, app.redo));
$('#redo').addEventListener('click', () => travel(app.redo, app.undo));
$('#device-status').append(watch(() => app.now?.telinha, () => {
  const t = app.now?.telinha;
  return t && h('div', { class: 'status' }, h('i', { class: `dot ${t.conectada ? 'good' : 'bad'}` }), h('span', {}, t.conectada ? `Conectada na ${t.porta}. O que você mexe aqui aparece nela.` : t.erro));
}));
$('#grid').addEventListener('pointerdown', (e) => { if (e.target === $('#grid')) select(app.screen); });
new ResizeObserver(() => app.cfg && fitStage()).observe($('#bench'));

addEventListener('pointerdown', (e) => { if (!e.target.closest('.popover')) closePopover(); }, true);
addEventListener('visibilitychange', () => { if (!document.hidden && app.cfg && !app.away) { touch(); simulate().then(refresh); } });
for (const event of ['focus', 'pointerdown', 'keydown', 'wheel']) addEventListener(event, touch, { capture: true, passive: true });
// O navegador também avisa quando a página muda embaixo do mouse parado. Isso não é uso.
let mouse = '';
addEventListener('pointermove', (e) => {
  const place = `${e.screenX} ${e.screenY}`;
  if (place !== mouse) touch();
  mouse = place;
}, { capture: true, passive: true });
$('#away button').addEventListener('click', useHere);
addEventListener('dragover', (e) => e.preventDefault());
addEventListener('drop', (e) => {
  e.preventDefault();
  document.querySelector('.drop')?.classList.remove('over');
  const files = [...(e.dataTransfer?.files || [])].filter((f) => f.type.startsWith('image/'));
  if (files.length) sendPhotos(files);
});
addEventListener('keydown', (e) => {
  if (!app.cfg || document.querySelector('dialog[open]')) return;
  if (e.key === 'Escape') { closePopover(); if (selected()) select(app.screen); return; }
  if (e.target.closest('input, textarea, select')) return;
  const key = e.key.toLowerCase(), control = e.ctrlKey || e.metaKey;
  const act = (work) => { e.preventDefault(); work(); };
  if (control && key === 'z') return act(() => (e.shiftKey ? travel(app.redo, app.undo) : travel(app.undo, app.redo)));
  if (control && key === 'y') return act(() => travel(app.redo, app.undo));
  if (!selected() || !(e.target === document.body || e.target.closest('.block'))) return;
  if (control && key === 'd') return act(duplicateBlock);
  if (key === 'delete' || key === 'backspace') return act(removeBlock);
  const step = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] }[key];
  if (step) act(() => {
    const b = selected(), [columns, rows] = gridSize(), [dx, dy] = step;
    change(() => Object.assign(b, e.shiftKey
      ? { w: clamp(b.w + dx, 2, columns - b.x), h: clamp(b.h + dy, 1, rows - b.y) }
      : { x: clamp(b.x + dx, 0, columns - b.w), y: clamp(b.y + dy, 0, rows - b.h) }), 'teclado');
    drawProperties();
  });
});

async function open() {
  for (;;) {
    try { await load(); break; } catch { if (app.away) break; app.online = false; $('#offline').hidden = false; await pause(1200); }
  }
  app.online = true;
  $('#offline').hidden = true;
  setInterval(refresh, 1000);
  watchFrames();
}
open();

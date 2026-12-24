'use strict';

// The preview: a sidebar of thumbnails beside one slide at fit, a grid of every slide, or the theme in theme.js, the
// inspector in inspector.js, and present mode, all redrawn whenever the server announces a change.
// Mouse edits on the slide are in edit.js, and comparing against a git revision in compare.js.

const THUMBNAIL_WIDTH = 182;
// The sidebar's padding, number, and gap beside each thumbnail.
const SIDEBAR_CHROME = 50;
const SIDEBAR_WIDTH = [160, 480];
const STRIP_HEIGHT = 140;
const STRIP_HEIGHTS = [100, 320];
// The strip's padding, scrollbar, and border above and below each thumbnail.
const STRIP_CHROME = 48;
const GRID_WIDTH = 300;
const SETTINGS = 'pintura.view';
const INSPECTOR_WIDTH = [300, 640];

const saved = JSON.parse(localStorage.getItem(SETTINGS) || '{}');

const state = {
  deck: null,
  // The cell the book last opened at, which popping the book out opens in a tab.
  traced: null,
  // What the theme view draws, fetched beside the deck.
  themeView: null,
  current: null,
  // The layout whose specimen the slide view shows for its frames, areas, and elements to be moved.
  layout: null,
  view: ['grid', 'theme'].includes(saved.view) ? saved.view : 'slide',
  guides: Boolean(saved.guides),
  inspector: saved.inspector ?? false,
  changes: Boolean(saved.changes),
  changedOnly: Boolean(saved.changedOnly),
  comments: saved.comments ?? true,
  nav: saved.nav ?? true,
  // Whether the slides run along the bottom rather than down the side.
  strip: Boolean(saved.strip),
  theme: saved.theme === 'dark' ? 'dark' : 'light',
  inspectorWidth: saved.inspectorWidth || null,
  sidebarWidth: saved.sidebarWidth || null,
  stripHeight: saved.stripHeight || null,
  issuesHidden: Boolean(saved.issuesHidden),
  // Which inspector sections are folded, by kind and section, when it differs from the default.
  folds: saved.folds || {},
  // The revision compared against, as drawn, and what changed since; its error when there's nothing to compare.
  compare: null,
  // Whether the presentation differs from its last version, the slides the page's own edits are in and whether they
  // reach the files slides share, which Save commits, and the number the next version takes; null outside saving's
  // reach.
  saving: null,
  before: false,
  presenting: false,
  // The slide's zoom over its fit, kept between slides but not between visits.
  zoom: 1,
  gridZoom: saved.gridZoom || 1,
  // The server addresses an item by its place in the slide's drawing order; its id and owner find it again after an
  // edit reorders the slide.
  selected: null,
  // Items picked together, each as selected names it, to move or delete at once; selected is then null.
  group: null,
  detail: null,
  findings: null,
  // Whether the page's event stream is open; null until it first opens or fails.
  live: null
};

function save() {
  const { view, guides, inspector, changes, changedOnly, comments, nav, strip, theme, inspectorWidth, sidebarWidth,
    stripHeight, issuesHidden, folds, gridZoom } = state;
  localStorage.setItem(SETTINGS, JSON.stringify({ view, guides, inspector, changes, changedOnly, comments, nav, strip,
    theme, inspectorWidth, sidebarWidth, stripHeight, issuesHidden, folds, gridZoom }));
}

// A thumbnail fills the sidebar's width, or the strip's height.
function thumbnailWidth(size) {
  if (state.strip) {
    return Math.round(((state.stripHeight || STRIP_HEIGHT) - STRIP_CHROME) * size[0] / size[1]);
  }
  return state.sidebarWidth ? state.sidebarWidth - SIDEBAR_CHROME : THUMBNAIL_WIDTH;
}

function currentSlide() {
  const layout = state.layout && state.themeView?.layouts.find((candidate) => candidate.id === state.layout);
  if (layout) {
    return layout.stage;
  }
  const slides = state.deck.slides;
  return offeredSlide(state.current) || removedSlide(state.current) || slides[0];
}

// Each slide's thumbnail with the payload it drew, so a reload redraws only the slides that changed.
const thumbnails = new Map();
const gridCells = new Map();

// Rescales an existing thumbnail or grid frame without remounting its stage or card.
function scaleFrame(frame, size, width) {
  const scale = width / size[0];
  frame.style.width = `${width}px`;
  frame.style.height = `${size[1] * scale}px`;
  const stage = frame.querySelector(':scope > .stage');
  if (stage) {
    stage.style.transform = `scale(${scale})`;
    stage.style.setProperty('--scale', scale);
  }
  const card = frame.querySelector(':scope > .pick-card');
  if (card) {
    card.style.fontSize = `${Math.max(10, width / 14)}px`;
  }
}

function renderSidebar() {
  const deck = state.deck;
  const title = document.getElementById('deck-title');
  title.textContent = deck.name;
  title.title = deck.name;
  const container = document.getElementById('thumbnails');
  container.replaceChildren();
  // The strip's section names are as wide as a thumbnail.
  container.parentElement.style.setProperty('--thumbnail-width', `${thumbnailWidth(deck.size)}px`);
  const bySection = new Map(deck.slides.map((slide) => [slide.id, slide]));
  const filtering = filteringChanges();
  for (const section of deck.sections) {
    if (section.name) {
      const name = element('div', 'section-name', container);
      element('span', null, name).textContent = section.name;
      name.dataset.section = section.name;
      name.hidden = filtering && !section.slides.some(slideDiff);
    }
    for (const id of section.slides) {
      const slide = bySection.get(id);
      const width = thumbnailWidth(deck.size);
      const drawn = JSON.stringify([deck.size, width, slide, pickOf(slide)]);
      let thumbnail = thumbnails.get(id);
      if (!thumbnail || thumbnail.drawn !== drawn) {
        const button = element('button', 'thumbnail');
        button.type = 'button';
        button.dataset.slide = id;
        element('span', 'number', button);
        mountThumbnail(element('div', 'preview', button), slide, deck.size, width);
        button.dataset.pick = slide.pick || '';
        button.addEventListener('click', () => pickSlide(id));
        thumbnail = { drawn, button };
        thumbnails.set(id, thumbnail);
      }
      const { button } = thumbnail;
      container.append(button);
      button.querySelector('.number').textContent = slide.number;
      button.title = thumbnailTitle(slide) || id;
      delete button.dataset.change;
      markThumbnail(button, id);
      markComments(button.querySelector('.preview'), id);
      button.hidden = filtering && !slideDiff(id);
    }
  }
  for (const id of thumbnails.keys()) {
    if (!bySection.has(id)) {
      thumbnails.delete(id);
    }
  }
  renderRemoved();
  renderStrayComments();
}

function renderToolbar() {
  const pressed = {
    slide: state.view === 'slide' && !state.layout,
    theme: state.view === 'theme' || Boolean(state.layout),
    guides: state.guides,
    inspector: state.inspector,
    before: state.before,
    changes: state.changes,
    present: state.presenting
  };
  for (const button of document.querySelectorAll('.toolbar [data-action]')) {
    button.setAttribute('aria-pressed', String(pressed[button.dataset.action]));
  }
  renderSaving();
  renderStatus();
  for (const button of document.querySelectorAll('.toolbar [data-compare]')) {
    button.hidden = !changesToShow();
    button.title = button.dataset.compare.replace(' since the revision', sinceBase())
      .replace('the revision', namedBase() || 'before the changes');
  }
  const errors = (state.findings?.list || []).filter((finding) => finding.level === 'error').length;
  const badge = document.getElementById('issue-badge');
  badge.hidden = errors === 0;
  badge.textContent = errors;
  badge.title = `${errors} ${errors === 1 ? 'error' : 'errors'} on this slide`;
  document.getElementById('grid-toggle').setAttribute('aria-pressed', String(state.view === 'grid'));
  document.getElementById('nav-show').hidden = state.nav;
  const strip = document.getElementById('strip-toggle');
  strip.title = state.strip ? 'Show the slides beside the slide (|)' : 'Show the slides below the slide (|)';
  strip.setAttribute('aria-label', strip.title);
}

// Everything but the sidebar, which only a new deck changes.
function renderMain() {
  renderToolbar();
  document.getElementById('slide-view').hidden = state.view !== 'slide';
  document.getElementById('grid').hidden = state.view !== 'grid';
  document.getElementById('theme-view').hidden = state.view !== 'theme';
  document.getElementById('inspector').hidden = !state.inspector;
  const layout = document.getElementById('layout');
  layout.classList.toggle('inspecting', state.inspector);
  layout.classList.toggle('nav-hidden', !state.nav);
  layout.classList.toggle('strip', state.strip);
  if (state.view === 'slide') {
    renderSlide();
  } else if (state.view === 'grid') {
    renderGrid();
  } else {
    renderTheme(state.themeView);
  }
  renderCurrent();
  renderPresent();
  renderInspector();
}

function renderSlide() {
  const deck = state.deck;
  const slide = currentSlide();
  if (!slide) {
    return;
  }
  const view = document.getElementById('slide-view');
  const picking = showingPick(slide);
  view.querySelector('.slide-canvas').hidden = picking;
  document.getElementById('pick-view').hidden = !picking;
  if (picking) {
    renderPick(slide);
    return;
  }
  view.classList.toggle('zoomed', state.zoom > 1);
  const available = slideWidth(view);
  const shown = shownSlide(slide);
  const frame = document.getElementById('slide-frame');
  if (hidingRejected(shown)) {
    frame.classList.remove('reviewing', 'layout-overlays', 'layout-bare');
    mountRejected(frame, shown, deck.size, available);
    slideCaption(shown);
    return;
  }
  frame.classList.toggle('reviewing', reviewing(slide));
  frame.classList.toggle('layout-overlays', Boolean(state.layout) && state.guides);
  frame.classList.toggle('layout-bare', Boolean(state.layout) && !state.guides);
  const stage = shown ? mountStage(frame, shown, deck.size, available) : mountAbsent(frame, deck.size, available);
  if (state.guides && shown && !shown.error && !state.layout) {
    renderGuides(shown, stage);
  }
  if (state.changes && comparing()) {
    renderChanges(slide, stage);
  }
  for (const node of stage.querySelectorAll('.item')) {
    const edit = shown.items[node.dataset.index].edit;
    node.classList.toggle('fixed', !edit || Boolean(edit.locked || !(edit.frame || edit.from)));
    node.classList.toggle('rewordable', Boolean(edit?.text));
    node.classList.toggle('placeholder-item', Boolean(shown.items[node.dataset.index].role));
  }
  markSelection();
  if (state.layout) {
    layoutCaption();
    return;
  }
  // Comments stay on a version stepped to, so a round of changes reads against the comments that asked for it.
  const stepped = comparing() && state.compare.head && !state.before && !removedSlide(slide.id);
  if (shown && !shown.error && (!reviewing(slide) || stepped)) {
    renderComments(shown, frame, deck.size);
  }
  slideCaption(shown || slide);
}

// The slide's width on screen at the current zoom.
function slideWidth(view) {
  const size = state.deck.size;
  // Below the strip's slide, the caption shares a row with the status pill floating above the strip.
  const height = view.clientHeight - (state.strip && state.nav ? 96 : 48);
  return state.zoom * Math.max(200, Math.min(view.clientWidth - 48, height * size[0] / size[1]));
}

function slideCaption(drawn) {
  const slide = currentSlide();
  const revision = `as of ${state.before || removedSlide(slide.id) ? namedBase() : namedHead()}`;
  const caption = [`${drawn.number} of ${state.deck.slides.length}`, reviewing(slide) && revision,
    state.zoom !== 1 && `${Math.round(state.zoom * 100)}%`];
  document.getElementById('slide-caption').textContent = caption.filter(Boolean).join(' · ');
}

// Resizes the slide drawn without drawing it again, which would end the rewording of its text.
function scaleSlide() {
  const view = document.getElementById('slide-view');
  view.classList.toggle('zoomed', state.zoom > 1);
  const frame = document.getElementById('slide-frame');
  const stage = slideStage();
  if (!stage) {
    renderSlide();
    return;
  }
  const size = state.deck.size;
  const width = slideWidth(view);
  const scale = width / size[0];
  frame.style.width = `${width}px`;
  frame.style.height = `${size[1] * scale}px`;
  stage.style.transform = `scale(${scale})`;
  stage.style.setProperty('--scale', scale);
  const shown = shownSlide(currentSlide());
  if (frame.querySelector(':scope > .comments')) {
    renderComments(shown, frame, size);
  }
  if (!state.layout) {
    slideCaption(shown);
  }
}

// The layout's stage names the layout, how many slides it moves, and the way back to the theme.
function layoutCaption() {
  const layout = state.themeView.layouts.find((candidate) => candidate.id === state.layout);
  const caption = document.getElementById('slide-caption');
  const name = layout.name || words(layout.id);
  caption.replaceChildren(`${name} layout · used by ${countLabel(layout.slides.length, 'slide')} · `);
  const back = element('button', 'link', caption);
  back.type = 'button';
  element('span', 'link-arrow', back).textContent = '←';
  back.append('Back to the theme');
  back.addEventListener('click', leaveLayout);
}

function renderGuides(slide, stage) {
  const layer = element('div', 'guides', stage);
  for (const guide of slide.guides || []) {
    const node = element('div', `guide ${guide.kind}${guide.used ? ' used' : ''}`, layer);
    place(node, guide.rect);
    element('span', 'guide-label', node).textContent = guide.name;
  }
}

function renderGrid() {
  const deck = state.deck;
  const grid = document.getElementById('grid');
  grid.replaceChildren();
  const byId = new Map(deck.slides.map((slide) => [slide.id, slide]));
  const filtering = filteringChanges();
  const width = GRID_WIDTH * state.gridZoom;
  for (const section of deck.sections) {
    const ids = filtering ? section.slides.filter(slideDiff) : section.slides;
    if (ids.length === 0) {
      continue;
    }
    if (section.name) {
      const head = element('div', 'grid-section', grid);
      head.dataset.section = section.name;
      element('span', null, head).textContent = section.name;
      element('span', 'grid-section-count', head).textContent =
        `${ids.length} ${filtering ? 'changed ' : ''}slide${ids.length === 1 ? '' : 's'}`;
    }
    const row = element('div', 'grid-slides', grid);
    for (const id of ids) {
      const slide = byId.get(id);
      const shown = shownSlide(slide);
      const drawn = JSON.stringify([deck.size, shown, pickOf(slide)]);
      let entry = gridCells.get(id);
      const fresh = !entry || entry.drawn !== drawn;
      if (fresh) {
        const cell = element('button', 'grid-cell');
        cell.type = 'button';
        cell.dataset.slide = id;
        const frame = element('div', 'grid-frame', cell);
        element('div', 'grid-caption', cell);
        cell.addEventListener('click', () => {
          select(id);
          setView('slide');
        });
        entry = { drawn, cell, frame };
        gridCells.set(id, entry);
      }
      const { cell, frame } = entry;
      cell.style.width = `${width}px`;
      row.append(cell);
      if (fresh) {
        if (shown) {
          mountThumbnail(frame, shown, deck.size, width);
        } else {
          mountAbsent(frame, deck.size, width);
        }
      } else {
        scaleFrame(frame, deck.size, width);
      }
      delete cell.dataset.change;
      markThumbnail(cell, id);
      markComments(frame, id);
      cell.dataset.pick = slide.pick || '';
      cell.querySelector('.grid-caption').textContent =
        `${slide.number} · ${thumbnailTitle(slide) || words(slide.id)}`;
    }
  }
  for (const id of gridCells.keys()) {
    if (!byId.has(id)) {
      gridCells.delete(id);
    }
  }
}

// Marks the current slide in the sidebar and the grid, without redrawing either.
function renderCurrent() {
  const slide = currentSlide();
  if (!slide) {
    return;
  }
  const placed = deckSlide(slide).id;
  for (const button of document.querySelectorAll('.thumbnail, .grid-cell')) {
    const current = button.dataset.slide === placed;
    button.classList.toggle('current', current);
    if (current && !button.closest('[hidden]')) {
      button.scrollIntoView({ block: 'nearest' });
    }
  }
  document.title = `Pintura | ${state.deck.name}`;
}

function select(id) {
  flushNudge();
  if (state.layout) {
    state.layout = null;
    state.selected = null;
    state.group = null;
    state.detail = null;
  }
  if (id !== state.current) {
    state.selected = null;
    state.group = null;
    state.detail = null;
    picking.pick = null;
  }
  state.current = id;
  history.replaceState(null, '', `#${encodeURIComponent(id)}`);
  unflipUnchanged();
  if (state.view === 'slide') {
    renderSlide();
  }
  renderToolbar();
  renderCurrent();
  renderPresent();
  renderInspector();
}

// A slide picked in the sidebar shows in place of the theme, which has no slide to show it on.
function pickSlide(id) {
  select(id);
  if (state.view === 'theme') {
    setView('slide');
  }
}

// Filtering to the changed slides narrows stepping through them too, but presenting always shows every slide.
function step(offset) {
  if (state.layout) {
    stepLayout(offset);
    return;
  }
  const slides = state.deck.slides;
  if (filteringChanges() && !state.presenting) {
    const changed = new Set(state.compare.diff.slides.map((slide) => slide.id));
    select(changedStep(slides.map((slide) => slide.id), changed, deckSlide(currentSlide()).id, offset));
    return;
  }
  const index = slides.indexOf(deckSlide(currentSlide()));
  const next = slides[Math.min(Math.max(index + offset, 0), slides.length - 1)];
  select(next.id);
}

function installWheelNavigation(container) {
  container.addEventListener('wheel', (event) => {
    const offset = wheelStep(event, state, editing, container);
    if (offset) {
      event.preventDefault();
      if (!flipVariant(offset)) {
        step(offset);
      }
    }
  }, { passive: false });
}

// #region Zoom

// The steps the current view zooms through.
function zoomSteps() {
  return state.view === 'grid' ? GRID_ZOOM_STEPS : ZOOM_STEPS;
}

function currentZoom() {
  return state.view === 'grid' ? state.gridZoom : state.zoom;
}

function zoomable() {
  return state.deck && ['slide', 'grid'].includes(state.view) && !state.presenting;
}

// Zooms the slide, or the grid's thumbnails, about a point on screen, the middle of the view unless given.
function zoomTo(zoom, pointer) {
  if (!zoomable() || editing.gesture || zoom === currentZoom()) {
    return;
  }
  const grid = state.view === 'grid';
  const view = document.getElementById(grid ? 'grid' : 'slide-view');
  const box = view.getBoundingClientRect();
  const at = pointer ?? { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  // Thumbnails rewrap as they grow, so the grid keeps the one nearest the point under it.
  const frame = grid ? nearestFrame(view, at) : document.getElementById('slide-frame');
  const id = frame?.closest('.grid-cell')?.dataset.slide;
  const before = frame?.getBoundingClientRect();
  if (grid) {
    state.gridZoom = zoom;
    save();
    renderGrid();
  } else {
    state.zoom = zoom;
    if (editing.text) {
      scaleSlide();
    } else {
      renderSlide();
    }
  }
  const after = grid ? view.querySelector(`.grid-cell[data-slide="${CSS.escape(id ?? '')}"] .grid-frame`) : frame;
  if (!before || !after) {
    return;
  }
  const scroll = anchoredScroll({ left: view.scrollLeft, top: view.scrollTop }, at, before,
    after.getBoundingClientRect());
  view.scrollLeft = scroll.left;
  view.scrollTop = scroll.top;
  if (editing.text) {
    showFormatBar(editing.text.node);
  }
}

function nearestFrame(view, point) {
  let nearest = null;
  let distance = Infinity;
  for (const frame of view.querySelectorAll('.grid-frame')) {
    const box = frame.getBoundingClientRect();
    const dx = Math.max(box.left - point.x, 0, point.x - box.right);
    const dy = Math.max(box.top - point.y, 0, point.y - box.bottom);
    if (dx * dx + dy * dy < distance) {
      distance = dx * dx + dy * dy;
      nearest = frame;
    }
  }
  return nearest;
}

// Ctrl and the wheel, or a pinch, zoom the slide or grid rather than the page; frames redraw at most once each.
function installZoom(view) {
  let pending = null;
  view.addEventListener('wheel', (event) => {
    if (!(event.ctrlKey || event.metaKey) || !zoomable()) {
      return;
    }
    event.preventDefault();
    if (!pending) {
      requestAnimationFrame(() => {
        zoomTo(pending.zoom, pending.pointer);
        pending = null;
      });
    }
    pending = { zoom: wheelZoom(pending?.zoom ?? currentZoom(), event, zoomSteps()),
      pointer: { x: event.clientX, y: event.clientY } };
  }, { passive: false });
}

// Ctrl with + or - steps the zoom, and with 0 fits it again, leaving the page's zoom to the browser's menu.
function zoomKey(event) {
  const directions = { '=': 1, '+': 1, '-': -1, '0': 0 };
  if (!(event.ctrlKey || event.metaKey) || event.altKey || !(event.key in directions) || !zoomable()) {
    return false;
  }
  const direction = directions[event.key];
  zoomTo(direction ? zoomStep(currentZoom(), direction, zoomSteps()) : 1);
  return true;
}

// #endregion

function setView(view) {
  flushNudge();
  if (state.layout) {
    state.layout = null;
    state.selected = null;
    state.group = null;
    state.detail = null;
  }
  state.view = view;
  save();
  unflipUnchanged();
  renderMain();
}

// The view a layout link left, which back returns to.
let layoutReturn = null;

function showLayout(id, push = true) {
  if (push) {
    history.pushState({ ...history.state, layout: id }, '');
  }
  layoutReturn = state.view;
  setView('theme');
  const card = document.querySelector(`#theme-view .layout-card[data-layout="${CSS.escape(id)}"]`);
  card?.scrollIntoView({ block: 'center' });
}

// A layout's specimen on the slide view, where dragging its title, placeholders, areas, and elements writes the
// theme's and layout's files.
function editLayout(id) {
  setView('slide');
  state.layout = id;
  renderMain();
}

// The wheel and arrow keys turn through the theme's layouts as they would through slides.
function stepLayout(offset) {
  const layouts = state.themeView.layouts;
  const index = layouts.findIndex((layout) => layout.id === state.layout);
  const next = layouts[Math.min(Math.max(index + offset, 0), layouts.length - 1)];
  if (next.id !== state.layout) {
    editLayout(next.id);
  }
}

function leaveLayout() {
  const id = state.layout;
  setView('theme');
  const card = document.querySelector(`#theme-view .layout-card[data-layout="${CSS.escape(id)}"]`);
  card?.scrollIntoView({ block: 'center' });
}

function toggle(setting) {
  state[setting] = !state[setting];
  save();
  renderMain();
}

function toggleStrip() {
  state.strip = !state.strip;
  state.nav = true;
  save();
  renderSidebar();
  renderMain();
}

// Flipping isn't saved: a reload should never open on the revision, where edits don't write.
function flipBefore() {
  state.before = !state.before;
  renderMain();
}

// A slide with no changes has no revision worth flipping to, so arriving on one flips back.
function unflipUnchanged() {
  if (!changesToShow()) {
    state.before = false;
  }
}

// #region Present mode

function startPresenting() {
  state.presenting = true;
  const present = document.getElementById('present');
  present.hidden = false;
  if (present.requestFullscreen) {
    present.requestFullscreen().catch(() => {});
  }
  renderToolbar();
  renderPresent();
}

function stopPresenting() {
  state.presenting = false;
  document.getElementById('present').hidden = true;
  if (document.fullscreenElement) {
    document.exitFullscreen().catch(() => {});
  }
  renderMain();
}

function renderPresent() {
  if (!state.presenting) {
    return;
  }
  const size = state.deck.size;
  const present = document.getElementById('present');
  const frame = element('div', 'present-frame');
  present.replaceChildren(frame);
  mountStage(frame, deckSlide(currentSlide()), size, Math.min(innerWidth, innerHeight * size[0] / size[1]));
}

// #endregion

// #region Inspector

// Selecting leaves the inspector as it is: opening it would shrink the slide under the pointer mid double click.
function selectItem(selection) {
  flushNudge();
  state.selected = selection;
  state.group = null;
  state.detail = null;
  markSelection();
  renderInspector();
  loadDetail();
}

// Several items, by index, picked on the current slide; fewer than two select the one or none.
function selectGroup(indexes) {
  const slide = currentSlide();
  const items = [...new Set(indexes)].sort((one, other) => one - other)
    .map((index) => ({ slide: slide.id, index, id: slide.items[index].id, owner: slide.items[index].owner }));
  if (items.length < 2) {
    selectItem(items[0] ? { ...items[0], paragraph: null, cell: null } : null);
    return;
  }
  flushNudge();
  state.selected = null;
  state.group = items;
  state.detail = null;
  markSelection();
  renderInspector();
}

// The revision's drawing numbers its items differently, and nothing on it is editable.
function selectionShown(selection) {
  return state.view === 'slide' && selection.slide === currentSlide().id && !reviewing();
}

function selectedNode() {
  const selection = state.selected;
  if (!selection || !selectionShown(selection)) {
    return null;
  }
  return document.querySelector(`#slide-frame .item[data-index="${selection.index}"]`);
}

// The indexes of the selected item or group, where the slide view shows them.
function selectedIndexes() {
  if (state.group) {
    return selectionShown(state.group[0]) ? state.group.map((selection) => selection.index) : [];
  }
  return selectedNode() ? [state.selected.index] : [];
}

function markSelection(indexes = selectedIndexes()) {
  for (const node of document.querySelectorAll('#slide-frame .item.selected')) {
    node.classList.remove('selected');
  }
  for (const index of indexes) {
    document.querySelector(`#slide-frame .item[data-index="${index}"]`)?.classList.add('selected');
  }
  document.getElementById('slide-frame')?.classList.toggle('grouped', indexes.length > 1);
  drawSelection();
}

// After a reload, the selected item is the one with the same id and owner, wherever the slide now draws it.
function reselected(selection) {
  const slide = state.deck.slides.find((candidate) => candidate.id === selection.slide);
  const index = slide && slide.items
    ? slide.items.findIndex((item) => item.id === selection.id && item.owner === selection.owner)
    : -1;
  return index < 0 ? null : { ...selection, index };
}

function reselect() {
  if (state.selected) {
    state.selected = reselected(state.selected);
  }
  if (state.group) {
    const group = state.group.map(reselected).filter(Boolean);
    state.group = group.length > 1 ? group : null;
    state.selected = group.length === 1 ? { ...group[0], paragraph: null, cell: null } : null;
  }
}

async function loadDetail() {
  const selection = state.selected;
  if (!selection) {
    return;
  }
  const query = `${state.layout ? 'layout' : 'slide'}=${encodeURIComponent(selection.slide)}&index=${selection.index}`;
  const response = await fetch(`api/element?${query}`, { cache: 'no-store' });
  const detail = response.ok ? await response.json() : null;
  if (state.selected === selection) {
    state.detail = detail;
    renderInspector();
  }
}

// #endregion

// The cell in Libreta's live page, slid in over the preview at once while Libreta answers. Libreta has its open pages
// select the cell, so a frame already on the book's server follows it without reloading.
async function trace(target) {
  if (bookFrame.dataset.book !== target.book) {
    showInBook('about:blank');
    bookFrame.dataset.book = target.book;
    delete bookFrame.dataset.origin;
  }
  state.traced = target;
  showBook(currentSlide());
  waitForBook(!bookFrame.dataset.origin);
  const response = await fetch('api/trace', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(target)
  });
  if (!response.ok) {
    waitForBook(false);
    closeBook();
    notice((await response.json()).error);
    return;
  }
  const page = await response.json();
  const origin = new URL(page.url).origin;
  if (page.pages === 0 || bookFrame.dataset.origin !== origin) {
    waitForBook(true);
    showInBook(page.url);
    bookFrame.dataset.origin = origin;
  }
}

// The cell in a Libreta tab named for the book, so each one finds the same tab. Only a click may bring a tab forward,
// and only one this page opened, so the tab is claimed before anything is awaited; an open page selects the cell
// itself, and a new or stale tab is sent to it.
async function traceInTab(target) {
  const tab = window.open('', `libreta:${target.book}`);
  tab?.focus();
  const fresh = isBlank(tab);
  if (fresh) {
    tab.document.title = 'Opening Libreta…';
  }
  const response = await fetch('api/trace', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(target)
  });
  if (!response.ok) {
    if (fresh) {
      tab.close();
    }
    notice((await response.json()).error);
    return;
  }
  const page = await response.json();
  if (!tab) {
    window.open(page.url, `libreta:${target.book}`);
  } else if (fresh || page.pages === 0) {
    tab.location = page.url;
  }
}

// A tab this page just opened is blank and readable; one already showing Libreta is another origin's.
function isBlank(tab) {
  try {
    return tab?.location.href === 'about:blank';
  } catch {
    return false;
  }
}

function showError(message) {
  const banner = document.getElementById('error');
  banner.hidden = !message;
  banner.textContent = message || '';
}

// One load runs at a time: a save during it loads again once it ends, so an older answer arriving late never
// draws over a newer one.
const loading = { running: null, again: false };

function load() {
  if (editingActive()) {
    editing.reloadPending = true;
    return Promise.resolve();
  }
  if (loading.running) {
    loading.again = true;
    return loading.running;
  }
  loading.running = (async () => {
    try {
      do {
        loading.again = false;
        await loadOnce();
      } while (loading.again);
    } finally {
      loading.running = null;
    }
  })();
  return loading.running;
}

async function loadOnce() {
  const [response, compare, theme, saving] = await Promise.all([fetch('api/presentation', { cache: 'no-store' }),
    fetchCompare(), fetch('api/theme', { cache: 'no-store' }), fetchSaving()]);
  const deck = await response.json();
  await useFonts(deck.fonts);
  // An edit begun while this waited would have its slide redrawn out from under it.
  if (editingActive()) {
    editing.reloadPending = true;
    return;
  }
  if (theme.ok) {
    state.themeView = await theme.json();
  }
  state.compare = compare;
  state.saving = saving;
  showError(deck.error);
  // A presentation that failed to load keeps showing its last good slides beneath the error.
  if (deck.slides.length === 0 && state.deck) {
    return;
  }
  state.deck = shownDeck(deck, compare.after);
  if (!state.current) {
    state.current = decodeURIComponent(location.hash.slice(1)) || null;
  }
  reselect();
  unflipUnchanged();
  renderSidebar();
  renderMain();
  loadDetail();
}

// Firefox selects a table cell on a Ctrl-press, leaving a cell highlight around the traced number.
document.getElementById('slide-view').addEventListener('mousedown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.target.closest('[data-trace]')) {
    event.preventDefault();
  }
});

document.getElementById('slide-view').addEventListener('click', (event) => {
  // A drag ends in a click, which mustn't select what the pointer was released over.
  if (editing.suppressClick) {
    editing.suppressClick = false;
    return;
  }
  const traced = event.target.closest('[data-trace]');
  if (traced && (event.ctrlKey || event.metaKey)) {
    trace(JSON.parse(traced.dataset.trace));
    return;
  }
  // A click on a linked picture selects it, as on any other; Ctrl-click follows the link, as a traced number does.
  const linked = event.target.closest('a.picture-item');
  if (linked && (event.ctrlKey || event.metaKey)) {
    return;
  }
  if (linked) {
    event.preventDefault();
  }
  if (reviewing()) {
    return;
  }
  const node = event.target.closest('.item');
  if (event.shiftKey || event.ctrlKey || event.metaKey) {
    if (node) {
      const index = Number(node.dataset.index);
      const indexes = selectedIndexes();
      selectGroup(indexes.includes(index) ? indexes.filter((other) => other !== index) : [...indexes, index]);
    }
    return;
  }
  if (!node) {
    selectItem(null);
    return;
  }
  // Clicking an item's text rewords it, as PowerPoint does, and so does clicking the selected item again anywhere.
  const reword = selectedNode() === node || Boolean(event.target.closest('.rewordable .text-flow'));
  const cell = event.target.closest('td');
  const paragraph = cell ? null : event.target.closest('.paragraph');
  const point = event.target.closest('[data-point]');
  selectItem({
    slide: currentSlide().id,
    index: Number(node.dataset.index),
    id: node.dataset.id,
    owner: node.dataset.owner,
    paragraph: paragraph ? Number(paragraph.dataset.paragraph) : null,
    cell: cell ? { row: Number(cell.dataset.row), column: Number(cell.dataset.column) } : null,
    point: point ? { series: Number(point.dataset.series), point: Number(point.dataset.point) } : null
  });
  if (reword) {
    startText(event);
  }
});

// Tab steps through the slide's items in drawing order, wrapping at either end, wherever focus was left by a click; only
// the inspector's controls keep Tab for moving focus.
function tabKey(event) {
  const items = currentSlide()?.items ?? [];
  if (event.key !== 'Tab' || state.view !== 'slide' || state.presenting || reviewing() || items.length === 0
    || event.target.closest('#inspector')) {
    return false;
  }
  // A button left focused would otherwise answer the Space or Enter meant for the slide.
  document.activeElement?.blur();
  const current = selectedNode() ? state.selected.index : event.shiftKey ? 0 : -1;
  const index = (current + (event.shiftKey ? -1 : 1) + items.length) % items.length;
  pickItem(currentSlide(), index);
  return true;
}

// A selected chart shows the value under the pointer that no label gives.
const chartTip = element('div', 'chart-tip', document.body);
chartTip.hidden = true;

document.getElementById('slide-view').addEventListener('pointermove', (event) => {
  const mark = event.target.closest?.('#slide-frame .item.chart.selected [data-hover]');
  if (!mark) {
    chartTip.hidden = true;
    return;
  }
  const { value, of } = JSON.parse(mark.dataset.hover);
  chartTip.replaceChildren();
  element('strong', null, chartTip).textContent = value;
  if (of) {
    element('span', null, chartTip).textContent = of;
  }
  chartTip.hidden = false;
  chartTip.style.left = `${event.clientX + 12}px`;
  chartTip.style.top = `${event.clientY + 14}px`;
});

document.getElementById('slide-view').addEventListener('pointerleave', () => {
  chartTip.hidden = true;
});

function markCtrl(event) {
  document.body.classList.toggle('ctrl-held', event.ctrlKey || event.metaKey);
}

document.addEventListener('keydown', markCtrl);
document.addEventListener('keyup', markCtrl);
// Ctrl released in another window sends no keyup here.
window.addEventListener('blur', () => document.body.classList.remove('ctrl-held'));

document.getElementById('book-pop-out').addEventListener('click', () => {
  closeBook();
  traceInTab(state.traced);
});

installEditing(document.getElementById('slide-frame'), document.getElementById('slide-view'));
installPicks();
installReordering(document.getElementById('thumbnails'), {
  draggable: '.thumbnail',
  picture: '.preview',
  scroller: document.querySelector('.sidebar-scroll'),
  slot: (container, x, y) => (state.strip ? stripSlot : sidebarSlot)(container, x, y)
});
installReordering(document.getElementById('grid'), {
  draggable: '.grid-cell',
  picture: '.grid-frame',
  scroller: document.getElementById('grid'),
  slot: gridSlot
});

document.querySelector('.toolbar').addEventListener('click', (event) => {
  const button = event.target.closest('[data-action]');
  if (!button || !state.deck) {
    return;
  }
  const actions = {
    slide: () => setView('slide'),
    theme: () => setView('theme'),
    inspector: () => toggle('inspector'),
    before: flipBefore,
    changes: () => toggle('changes'),
    present: startPresenting
  };
  actions[button.dataset.action]();
});

document.getElementById('present').addEventListener('click', (event) => {
  // A link opens in its own tab and leaves the slide where it is.
  if (!event.target.closest('a')) {
    step(1);
  }
});
installWheelNavigation(document.getElementById('slide-view'));
installZoom(document.getElementById('slide-view'));
installZoom(document.getElementById('grid'));
installWheelNavigation(document.getElementById('present'));
installComments(document.getElementById('slide-view'));

document.addEventListener('fullscreenchange', () => {
  if (!document.fullscreenElement && state.presenting) {
    stopPresenting();
  }
});

document.addEventListener('keydown', (event) => {
  if (!state.deck || event.target.closest('input, textarea, [contenteditable="true"]')) {
    return;
  }
  // The slides lie hidden under an open book, so only closing it applies.
  if (bookShown()) {
    if (event.key === 'Escape') {
      closeBook();
      event.preventDefault();
    }
    return;
  }
  if (undoKey(event) || zoomKey(event)) {
    event.preventDefault();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey || document.getElementById('shortcuts').open) {
    return;
  }
  if (pickKey(event)) {
    event.preventDefault();
    return;
  }
  // A focused button already answers Space and Enter.
  if (event.target.closest('button') && (event.key === ' ' || event.key === 'Enter')) {
    return;
  }
  const offsets = { ArrowRight: 1, ArrowDown: 1, PageDown: 1, ' ': 1, ArrowLeft: -1, ArrowUp: -1, PageUp: -1 };
  const commands = {
    Home: () => (state.layout ? stepLayout(-Infinity) : select(state.deck.slides[0].id)),
    End: () => (state.layout ? stepLayout(Infinity) : select(state.deck.slides[state.deck.slides.length - 1].id)),
    Enter: () => state.view === 'grid' && setView('slide'),
    Escape: () => (state.presenting ? stopPresenting() : selectItem(null)),
    s: () => setView('slide'),
    g: () => setView('grid'),
    t: () => setView('theme'),
    o: () => toggle('guides'),
    i: () => toggle('inspector'),
    m: () => toggle('comments'),
    n: () => stepComments(1),
    N: () => stepComments(-1),
    b: () => changesToShow() && flipBefore(),
    c: () => changesToShow() && toggle('changes'),
    d: () => !document.getElementById('status').disabled && toggleChangedOnly(),
    '[': () => !document.getElementById('slide-history').hidden && stepSlideChanges(-1),
    ']': () => !document.getElementById('history-newer').disabled &&
      !document.getElementById('slide-history').hidden && stepSlideChanges(1),
    p: () => !state.presenting && startPresenting(),
    F5: () => !state.presenting && startPresenting(),
    '\\': () => toggle('nav'),
    '|': toggleStrip,
    '?': () => document.getElementById('shortcuts').showModal()
  };
  if (tabKey(event) || nudgeKey(event) || deleteSlideKey(event) || deleteKey(event)) {
    event.preventDefault();
    return;
  }
  // The theme view scrolls with the keys that would otherwise turn the slide behind it.
  if (event.key in offsets && state.view === 'theme') {
    return;
  }
  if (event.key in offsets) {
    step(offsets[event.key]);
  } else if (event.key in commands) {
    commands[event.key]();
  } else {
    return;
  }
  event.preventDefault();
});

window.addEventListener('popstate', () => {
  const layout = history.state?.layout;
  if (layout && state.view !== 'theme') {
    showLayout(layout, false);
  } else if (!layout && layoutReturn) {
    setView(layoutReturn);
    layoutReturn = null;
  }
});

window.addEventListener('hashchange', () => {
  const id = decodeURIComponent(location.hash.slice(1));
  if (state.deck && id && id !== state.current) {
    select(id);
  }
});

window.addEventListener('resize', () => {
  if (!state.deck) {
    return;
  }
  resized();
  renderPresent();
});

// #region Export

/** The file name the server gives an export, from its Content-Disposition header. */
function downloadName(disposition, format) {
  const encoded = disposition?.match(/filename\*=UTF-8''([^;]+)/i)?.[1];
  if (encoded) {
    return decodeURIComponent(encoded);
  }
  return disposition?.match(/filename="?([^";]+)"?/i)?.[1] ?? `presentation.${format}`;
}

/** What the export couldn't carry over, from its Pintura-Findings header: a URL-encoded JSON array of strings. */
function exportFindings(header) {
  if (!header) {
    return [];
  }
  try {
    const findings = JSON.parse(decodeURIComponent(header));
    return Array.isArray(findings) ? findings.map(String) : [];
  } catch {
    return [`the export's findings couldn't be read: ${header}`];
  }
}

// Shown until dismissed, rather than as a passing notice, so they are read before the file is handed on.
function showExportFindings(name, findings) {
  const panel = document.getElementById('export-findings');
  panel.hidden = findings.length === 0;
  const count = findings.length === 1 ? 'one thing' : `${findings.length} things`;
  const file = document.createElement('strong');
  file.textContent = name;
  panel.querySelector('p').replaceChildren(file, ` is downloaded, with ${count} it couldn't carry over:`);
  panel.querySelector('ul').replaceChildren(...findings.map((finding) => {
    const item = document.createElement('li');
    item.textContent = finding;
    return item;
  }));
}

document.querySelector('.export-findings-close').addEventListener('click', () => {
  document.getElementById('export-findings').hidden = true;
});

/** The button's label for what the server says the export is doing, such as "Exporting pictures 40%". */
function exportProgressLabel({ stage, fraction }) {
  const step = stage || 'Exporting';
  return fraction == null ? step : `${step} ${Math.round(fraction * 100)}%`;
}

// Fetched rather than linked, so an export that fails says why instead of downloading the error.
async function downloadExport(format) {
  const button = document.getElementById('export-button');
  const label = button.querySelector('.label');
  button.disabled = true;
  button.setAttribute('aria-busy', 'true');
  label.textContent = 'Exporting';
  document.getElementById('export-findings').hidden = true;
  const polling = setInterval(async () => {
    try {
      const progress = await (await fetch('api/export/progress', { cache: 'no-store' })).json();
      if (button.disabled) {
        label.textContent = exportProgressLabel(progress);
      }
    } catch {
      // A missed poll leaves the last step showing.
    }
  }, 500);
  try {
    const response = await fetch(`api/export/${format}`, { method: 'POST', cache: 'no-store' });
    if (!response.ok) {
      const text = await response.text();
      let message = text;
      try {
        message = JSON.parse(text).error;
      } catch {
        // A body that isn't the server's JSON is shown as it came.
      }
      throw new Error(message || `The export failed (${response.status}).`);
    }
    const url = URL.createObjectURL(await response.blob());
    const link = document.createElement('a');
    link.href = url;
    link.download = downloadName(response.headers.get('Content-Disposition'), format);
    link.click();
    // Revoking at once can cancel the download before the browser reads the file.
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    showExportFindings(link.download, exportFindings(response.headers.get('Pintura-Findings')));
  } catch (failure) {
    // The notice lives in the one-slide view, so the grid shows the failure in the banner instead.
    const message = `Export to .${format} failed: ${failure.message}`;
    if (state.view === 'slide') {
      notice(message);
    } else {
      showError(message);
    }
  } finally {
    clearInterval(polling);
    button.disabled = false;
    button.removeAttribute('aria-busy');
    label.textContent = 'Export';
    if (document.activeElement === document.body) {
      button.focus();
    }
  }
}

function exportMenuItems() {
  return [...document.getElementById('export-menu').querySelectorAll('[role="menuitem"]')];
}

// The browser opens and dismisses the popover; placing it under the button's right edge and moving focus is left to
// the page.
document.getElementById('export-menu').addEventListener('toggle', (event) => {
  const open = event.newState === 'open';
  const button = document.getElementById('export-button');
  button.setAttribute('aria-expanded', String(open));
  if (!open) {
    return;
  }
  const anchor = button.getBoundingClientRect();
  const menu = event.target;
  menu.style.top = `${anchor.bottom + 4}px`;
  menu.style.left = `${Math.max(8, anchor.right - menu.offsetWidth)}px`;
  exportMenuItems()[0].focus();
});

// The page's own keys stay out of the menu, or an arrow would change the slide behind it.
document.getElementById('export-menu').addEventListener('keydown', (event) => {
  event.stopPropagation();
  const items = exportMenuItems();
  const current = items.indexOf(document.activeElement);
  const moves = { ArrowDown: current + 1, ArrowUp: current - 1, Home: 0, End: items.length - 1 };
  if (event.key in moves) {
    event.preventDefault();
    items[(moves[event.key] + items.length) % items.length].focus();
  }
});

document.getElementById('export-menu').addEventListener('click', (event) => {
  const format = event.target.closest('[data-format]')?.dataset.format;
  if (format) {
    event.currentTarget.hidePopover();
    downloadExport(format);
  }
});

// #endregion

// #region Versions

function versionItems() {
  return [...document.getElementById('versions-menu').querySelectorAll('[role="menuitemradio"]')];
}

// The latest changes, which follow each save, above the deck's versions to show the changes since instead, newest
// first and under the day each was saved.
async function renderVersions(menu) {
  menu.replaceChildren();
  element('div', 'versions-note', menu).textContent = 'Loading versions…';
  let versions = [];
  try {
    versions = await (await fetch('api/versions', { cache: 'no-store' })).json();
  } catch {
    // An unreachable server leaves the note saying there's nothing to choose.
  }
  if (!menu.matches(':popover-open')) {
    return;
  }
  menu.replaceChildren();
  if (versions.length === 0) {
    element('div', 'versions-note', menu).textContent = 'No saved versions of this presentation yet';
    return;
  }
  if (state.compare?.error) {
    element('div', 'versions-note versions-error', menu).textContent =
      `Can't compare with ${namedBase() || 'that version'}: ${state.compare.error}`;
    element('div', 'versions-rule', menu);
  }
  const chosen = compareBase();
  const following = element('button', 'version', menu);
  following.type = 'button';
  following.setAttribute('role', 'menuitemradio');
  following.setAttribute('aria-checked', String(!chosen));
  following.dataset.commit = '';
  const newest = versions[0].number;
  element('span', 'version-subject', following).textContent = 'Latest changes';
  element('span', 'version-when', following).textContent = state.saving?.unsaved ? `v${newest} → unsaved`
    : `v${newest - 1} → v${newest}`;
  element('div', 'versions-rule', menu);
  let day = null;
  versions.forEach((version, index) => {
    const date = new Date(version.date);
    if (versionDay(date) !== day) {
      day = versionDay(date);
      element('div', 'versions-day', menu).textContent = day;
    }
    const selected = Boolean(chosen) && (chosen === 'HEAD' ? index === 0 : version.commit.startsWith(chosen));
    const button = element('button', 'version', menu);
    button.type = 'button';
    button.setAttribute('role', 'menuitemradio');
    button.setAttribute('aria-checked', String(selected));
    button.dataset.commit = version.commit;
    element('span', 'version-number', button).textContent = `v${version.number}`;
    const subject = element('span', 'version-subject', button);
    subject.textContent = version.subject;
    for (const tag of version.tags) {
      element('span', 'version-tag', button).textContent = tag;
    }
    if (version.byHand) {
      const mark = element('span', 'version-by-hand', button);
      mark.textContent = 'by hand';
      mark.title = 'Saved with the Save button';
    }
    element('span', 'version-when', button).textContent = version.mine ? versionTime(date)
      : `${version.author} · ${versionTime(date)}`;
    // Only a subject cut short says more in a tooltip than the row already does.
    if (subject.scrollWidth > subject.clientWidth) {
      button.title = version.subject;
    }
  });
  versionItems().find((item) => item.getAttribute('aria-checked') === 'true').focus();
  cutVersions(menu);
}

// Ends the menu halfway through a row while more lie below, since an overlay scrollbar hides until scrolled.
function cutVersions(menu) {
  menu.style.maxHeight = '';
  const room = menu.clientHeight;
  const cut = menu.scrollHeight > room && versionItems().find((item) => item.offsetTop + item.offsetHeight > room);
  if (cut) {
    menu.style.maxHeight = `${menu.clientTop + cut.offsetTop + cut.offsetHeight / 2}px`;
  }
}

document.getElementById('versions-menu').addEventListener('toggle', (event) => {
  const open = event.newState === 'open';
  document.getElementById('versions-button').setAttribute('aria-expanded', String(open));
  if (!open) {
    return;
  }
  const menu = event.target;
  placeBelow(menu, document.getElementById('saving'));
  renderVersions(menu);
});

document.getElementById('versions-menu').addEventListener('keydown', (event) => {
  event.stopPropagation();
  const items = versionItems();
  const current = items.indexOf(document.activeElement);
  const moves = { ArrowDown: current + 1, ArrowUp: current - 1, Home: 0, End: items.length - 1 };
  if (items.length > 0 && event.key in moves) {
    event.preventDefault();
    items[(moves[event.key] + items.length) % items.length].focus();
  }
});

document.getElementById('versions-menu').addEventListener('click', async (event) => {
  const item = event.target.closest('[role="menuitemradio"]');
  if (!item) {
    return;
  }
  event.currentTarget.hidePopover();
  chooseBase(item.dataset.commit);
  document.getElementById('versions-label').textContent = '…';
  await load().catch((error) => showError(String(error)));
  renderToolbar();
  if (state.compare?.error) {
    const message = `Can't compare with that version: ${state.compare.error}`;
    if (state.view === 'slide') {
      notice(message);
    } else {
      showError(message);
    }
  }
});

function fitTitle() {
  const toolbar = document.querySelector('.toolbar');
  const [start, end] = toolbar.querySelectorAll(':scope > .group');
  const box = toolbar.getBoundingClientRect();
  const middle = box.left + box.width / 2;
  const room = 2 * Math.min(middle - start.getBoundingClientRect().right, end.getBoundingClientRect().left - middle) -
    24;
  const heading = toolbar.querySelector('.heading');
  heading.style.maxWidth = `${Math.max(0, room)}px`;
  heading.hidden = room < 80;
}

const titleRoom = new ResizeObserver(fitTitle);
for (const node of document.querySelectorAll('.toolbar, .toolbar > .group')) {
  titleRoom.observe(node);
}

function placeBelow(popover, anchor) {
  const box = anchor.getBoundingClientRect();
  popover.style.top = `${box.bottom + 4}px`;
  popover.style.left = `${Math.max(8, Math.min(box.left, innerWidth - popover.offsetWidth - 8))}px`;
}

// #endregion

// #region Saving

async function fetchSaving() {
  try {
    const response = await fetch('api/save', { cache: 'no-store' });
    return response.ok ? await response.json() : null;
  } catch {
    return null;
  }
}

// Saving is the page's word for committing: Save shows while the page's own edits are unsaved, leaving an agent's
// changes for it to commit, and the picker beside it names the version the changes are counted from.
function renderSaving() {
  const saving = state.saving;
  const button = document.getElementById('save-button');
  button.hidden = !saving?.edited;
  for (const warning of document.querySelectorAll('.comment-unsaved')) {
    warning.hidden = !editedSlide(saving, warning.dataset.slide);
  }
  if (saving) {
    button.title = `Save your edits as v${saving.next} (Ctrl+S)`;
  }
  const versions = document.getElementById('versions-button');
  const hasVersions = Boolean(saving && saving.next > 1);
  // A version that failed to compare still shows its picker, to choose another.
  versions.hidden = !comparing() && !compareBase() && !hasVersions;
  versions.classList.toggle('versions-error', !comparing() && Boolean(state.compare?.error));
  document.getElementById('versions-label').textContent = rangeName();
  const later = state.compare?.head || state.compare?.lastSave;
  versions.title = !comparing()
    ? state.compare?.error
      ? `Can't compare with ${namedBase() || 'the last version'}: ${state.compare.error}; choose another version`
      : 'Choose a version to show the changes since'
    : `Showing the changes from ${namedBase()}, ${versionSubject(state.compare.version)}, to ${namedHead()}` +
      (later ? `, ${versionSubject(later)}` : '') + (state.compare.head ? '; edits wait for the latest changes' : '');
  document.getElementById('slide-history').hidden = (!comparing() && !compareBase()) ||
    state.view !== 'slide' || Boolean(state.layout);
  document.getElementById('history-newer').disabled = !state.compare?.head;
}

function versionSubject(version) {
  return version.byHand ? `${version.subject} (saved by hand)` : version.subject;
}

// Steps the comparison to the version before or after the one shown that changed the slide on screen, each version
// beside the one before it, so a round of an agent's changes shows apart from the nudges that followed it. Stepping
// past the newest returns to the latest changes, where edits write.
// Finding the step loads each version passed over that changed files the slide may draw from, a Libreta run or two
// apiece for a book, so one can take many seconds. Presses while it runs are dropped: each would step from the same
// version, and their loads would race to draw.
const historyTimeout = 60000;
let stepping = false;

async function stepSlideChanges(direction) {
  const current = currentSlide()?.id;
  // The server follows the slide from the version stepped from, by the name that version has it under.
  const slide = current && direction < 0 ? earlierName(state.compare?.diff, current) : current;
  const from = direction < 0 ? state.compare?.commit || compareBase() : state.compare?.head?.commit;
  if (!slide || !from || stepping) {
    return;
  }
  stepping = true;
  const panel = document.getElementById('slide-history');
  const button = document.getElementById(direction < 0 ? 'history-older' : 'history-newer');
  panel.setAttribute('aria-busy', 'true');
  button.setAttribute('aria-busy', 'true');
  const label = document.getElementById('versions-label');
  const shown = label.textContent;
  label.textContent = '…';
  try {
    const query = new URLSearchParams({ slide, [direction < 0 ? 'before' : 'after']: from });
    const signal = AbortSignal.timeout(historyTimeout);
    const response = await fetch(`api/history?${query}`, { cache: 'no-store', signal }).catch((error) => error);
    if (response instanceof Error) {
      label.textContent = shown;
      notice(response.name === 'TimeoutError'
        ? `Gave up looking for this slide's ${direction < 0 ? 'previous' : 'next'} change after a minute; ` +
          'stepping again picks up where it stopped'
        : "Can't reach the server to step through versions");
      return;
    }
    const answer = await response.json().catch(() => null);
    const found = response.ok ? answer : null;
    if (!found && direction < 0) {
      label.textContent = shown;
      notice('No earlier version changed this slide');
      return;
    }
    // The version stepped to may have the slide under another name, which is the one to stay on.
    if (answer?.slide && answer.slide !== current) {
      state.current = answer.slide;
      history.replaceState(null, '', `#${encodeURIComponent(answer.slide)}`);
    }
    const newest = found && state.saving && found.head.number === state.saving.next - 1 && !state.saving.unsaved;
    if (!found || newest) {
      chooseBase(null);
    } else {
      chooseBase(found.base.commit, found.head.commit);
    }
    state.before = false;
    await load().catch((error) => showError(String(error)));
    renderToolbar();
  } finally {
    stepping = false;
    panel.removeAttribute('aria-busy');
    button.removeAttribute('aria-busy');
  }
}

document.getElementById('history-older').addEventListener('click', () => stepSlideChanges(-1));
document.getElementById('history-newer').addEventListener('click', () => stepSlideChanges(1));

function openSave() {
  const menu = document.getElementById('save-menu');
  if (menu.matches(':popover-open')) {
    menu.requestSubmit();
  } else if (state.saving?.edited) {
    menu.showPopover();
  }
}

// Opens on a description of the changes, selected so typing replaces it.
document.getElementById('save-menu').addEventListener('toggle', async (event) => {
  const open = event.newState === 'open';
  document.getElementById('save-button').setAttribute('aria-expanded', String(open));
  if (!open) {
    return;
  }
  const menu = event.target;
  placeBelow(menu, document.getElementById('saving'));
  document.getElementById('save-heading').textContent = `Save as v${state.saving.next}`;
  document.getElementById('save-error').hidden = true;
  document.getElementById('save-mixed').hidden = true;
  document.getElementById('save-parts').hidden = true;
  document.getElementById('save-parts').replaceChildren();
  document.getElementById('save-submit').disabled = false;
  const input = document.getElementById('save-message');
  input.value = '';
  input.focus();
  const parts = await draftSave(null);
  // With a single part there's nothing to leave out.
  if (parts?.length > 1 && menu.matches(':popover-open')) {
    const fieldset = document.getElementById('save-parts');
    fieldset.replaceChildren(...parts.map((part) => {
      const label = document.createElement('label');
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = true;
      box.dataset.files = part.files.join('\n');
      label.append(box, part.label);
      return label;
    }));
    fieldset.hidden = false;
  }
});

let saveDraft = '';

// Describes the page's edits in the files given, or all of them, replacing the message unless it was typed, and
// answers with the parts the box can save one by one.
async function draftSave(files) {
  const menu = document.getElementById('save-menu');
  const input = document.getElementById('save-message');
  const query = files ? '?' + new URLSearchParams(files.map((file) => ['files', file])) : '';
  try {
    const response = await fetch(`api/save/draft${query}`, { cache: 'no-store' });
    const { message, mixed, parts } = response.ok ? await response.json() : {};
    if (!menu.matches(':popover-open')) {
      return null;
    }
    if (message && (input.value === '' || input.value === saveDraft)) {
      input.value = message;
      if (document.activeElement === input) {
        input.select();
      }
    }
    saveDraft = message ?? '';
    // Git commits whole files, so a file an agent changed beside the page goes with the page's edits.
    const note = document.getElementById('save-mixed');
    note.textContent = mixed ? `Also saves changes you didn't make to ${mixed}` : '';
    note.hidden = !mixed;
    return parts ?? null;
  } catch {
    // Without a draft the version takes one when it's saved.
    return null;
  }
}

// The files of the parts ticked, or null when every part is, so an edit made while the box is open goes too.
function savedFiles() {
  const boxes = [...document.querySelectorAll('#save-parts input')];
  return boxes.every((box) => box.checked) ? null
    : boxes.filter((box) => box.checked).flatMap((box) => box.dataset.files.split('\n'));
}

document.getElementById('save-parts').addEventListener('change', () => {
  const files = savedFiles();
  document.getElementById('save-submit').disabled = files?.length === 0;
  if (files?.length !== 0) {
    draftSave(files);
  }
});

document.getElementById('save-menu').addEventListener('keydown', (event) => {
  event.stopPropagation();
});

document.getElementById('save-menu').addEventListener('submit', async (event) => {
  event.preventDefault();
  const menu = event.currentTarget;
  const submit = document.getElementById('save-submit');
  submit.disabled = true;
  const response = await fetch('api/save', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ message: document.getElementById('save-message').value, files: savedFiles() })
  }).catch((error) => ({ ok: false, json: async () => ({ error: String(error) }) }));
  const body = await response.json();
  if (!response.ok) {
    const error = document.getElementById('save-error');
    error.textContent = `Couldn't save: ${body.error}`;
    error.hidden = false;
    submit.disabled = false;
    return;
  }
  menu.hidePopover();
  notice(`Saved as v${body.number}`);
  // Git's HEAD moving reloads the page too, but the button shouldn't wait for the watcher to settle.
  state.saving = await fetchSaving();
  renderSaving();
});

// Ahead of the page's own keys, which leave a focused field alone, and the browser's, which would save the page.
document.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 's') {
    event.preventDefault();
    if (state.deck && !bookShown()) {
      openSave();
    }
  }
}, true);

// #endregion

// #region Chrome

function applyTheme() {
  document.documentElement.dataset.theme = state.theme;
  themeBook();
  const button = document.getElementById('theme-toggle');
  const next = state.theme === 'dark' ? 'light' : 'dark';
  button.title = `Switch to the ${next} workspace`;
  button.setAttribute('aria-label', button.title);
}

function applyWidths() {
  const layout = document.getElementById('layout');
  const widths = [['--inspector-width', state.inspectorWidth], ['--sidebar-width', state.sidebarWidth],
    ['--strip-height', state.stripHeight]];
  for (const [property, width] of widths) {
    if (width) {
      layout.style.setProperty(property, `${width}px`);
    } else {
      layout.style.removeProperty(property);
    }
  }
}

function resized() {
  if (!state.deck || state.view !== 'slide') {
    return;
  }
  const slide = currentSlide();
  if (!slide || showingPick(slide)) {
    renderSlide();
  } else {
    scaleSlide();
  }
}

// Scales existing sidebar thumbnails during a drag so the DOM isn't rebuilt each frame.
function scaleSidebar() {
  const deck = state.deck;
  if (!deck) {
    return;
  }
  const width = thumbnailWidth(deck.size);
  const container = document.getElementById('thumbnails');
  container.parentElement.style.setProperty('--thumbnail-width', `${width}px`);
  for (const preview of container.querySelectorAll('.thumbnail .preview')) {
    scaleFrame(preview, deck.size, width);
  }
}

// Dragging the edge of the inspector or the sidebar sets its width, or the top of the strip its height, kept between
// visits; a double click goes back to the default.
function installResizer(id, key, [least, most], width) {
  const resizer = document.getElementById(id);
  const resizesNav = key === 'sidebarWidth' || key === 'stripHeight';
  const apply = (value, dragging = false) => {
    state[key] = value;
    applyWidths();
    resized();
    if (resizesNav && state.deck) {
      if (dragging) {
        scaleSidebar();
      } else {
        renderSidebar();
      }
    }
  };
  resizer.addEventListener('pointerdown', (event) => {
    event.preventDefault();
    resizer.setPointerCapture(event.pointerId);
    document.body.classList.add('resizing');
    document.body.classList.toggle('resizing-rows', resizer.classList.contains('rows'));
    let frame = null;
    const move = (moved) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => apply(Math.round(Math.min(most, Math.max(least, width(moved)))), true));
    };
    const end = () => {
      cancelAnimationFrame(frame);
      document.body.classList.remove('resizing', 'resizing-rows');
      resizer.removeEventListener('pointermove', move);
      if (resizesNav && state.deck) {
        renderSidebar();
      }
      save();
    };
    resizer.addEventListener('pointermove', move);
    resizer.addEventListener('pointerup', end, { once: true });
    resizer.addEventListener('pointercancel', end, { once: true });
  });
  resizer.addEventListener('dblclick', () => {
    apply(null);
    save();
  });
}

function showStatus(live) {
  state.live = live;
  renderStatus();
}

// The dot says whether the page is live, so the words can say how the presentation stands against its revision.
function renderStatus() {
  if (state.live === null) {
    return;
  }
  document.getElementById('status-dot').className = `status-indicator ${state.live ? 'live' : 'down'}`;
  const changed = comparing() ? state.compare.diff.slides.length : 0;
  const text = !state.live ? 'Reconnecting'
    : !comparing() ? 'Live'
    : changed === 0 ? 'No changes'
    : `${changed} ${changed === 1 ? 'slide' : 'slides'} changed`;
  document.getElementById('status-text').textContent = text;
  const button = document.getElementById('status');
  button.disabled = changed === 0;
  button.setAttribute('aria-pressed', String(filteringChanges()));
  const since = comparing() ? sinceBase() : '';
  button.title = changed === 0 ? 'Redraws whenever a file is saved'
    : filteringChanges() ? `Showing only the slides changed${since}; click or press D to show every slide`
    : `Click or press D to show only the slides changed${since}`;
}

function toggleChangedOnly() {
  state.changedOnly = !state.changedOnly;
  save();
  renderSidebar();
  renderMain();
  renderStatus();
}

document.getElementById('status').addEventListener('click', toggleChangedOnly);

document.getElementById('theme-toggle').addEventListener('click', () => {
  state.theme = state.theme === 'dark' ? 'light' : 'dark';
  save();
  applyTheme();
});
document.getElementById('nav-hide').addEventListener('click', () => toggle('nav'));
document.getElementById('nav-show').addEventListener('click', () => toggle('nav'));
document.getElementById('strip-toggle').addEventListener('click', toggleStrip);
document.getElementById('grid-toggle').addEventListener('click', () => {
  if (state.deck) {
    setView(state.view === 'grid' ? 'slide' : 'grid');
  }
});
// A mouse wheel scrolls only up and down, which the strip turns into along it.
document.querySelector('.sidebar-scroll').addEventListener('wheel', (event) => {
  if (state.strip && !event.ctrlKey && Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
    event.currentTarget.scrollLeft += event.deltaY;
    event.preventDefault();
  }
}, { passive: false });
document.getElementById('shortcuts-button').addEventListener('click', () =>
  document.getElementById('shortcuts').showModal());
document.getElementById('shortcuts-close').addEventListener('click', () =>
  document.getElementById('shortcuts').close());
applyTheme();
applyWidths();
installResizer('inspector-resizer', 'inspectorWidth', INSPECTOR_WIDTH, (event) => innerWidth - event.clientX);
installResizer('sidebar-resizer', 'sidebarWidth', SIDEBAR_WIDTH, (event) => event.clientX);
installResizer('strip-resizer', 'stripHeight', STRIP_HEIGHTS, (event) => innerHeight - event.clientY);

// #endregion

const events = new EventSource('api/events');
events.onopen = () => showStatus(true);
events.onerror = () => showStatus(false);
// An edit's own reload has usually drawn the version this announces already.
events.onmessage = (event) => {
  if (state.deck && String(state.deck.version) === event.data) {
    return;
  }
  load().catch((error) => showError(String(error)));
};
events.addEventListener('assets', () => location.reload());
// A commit or checkout changes what the slides compare against without changing them.
events.addEventListener('head', () => load().catch((error) => showError(String(error))));
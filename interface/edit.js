'use strict';

// Mouse edits on the slide view: handles on the selected item, dragging, resizing, and arrow-key nudges that snap to
// the slide, its areas and placeholders, and other items, a box dragged across the slide that selects several items
// to move or delete together, rewording text in place on a click on it or on the selected item, or with its words
// selected by a drag across them, deleting
// an element, and reordering slides by dragging them in the sidebar. An edit goes to the
// server as the values it writes and the source each replaces; the server patches the file, and the page redraws
// from it, so nothing lives only in the page. The server answers each edit with the edit that writes it back, which
// undo and redo send in turn.

const FIELD_MARK = '￼';
const SNAP_PIXELS = 6;
const DRAG_PIXELS = 3;
const NUDGE_DELAY = 400;
const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];

// #region Geometry

function stops(start, length) {
  return [start, start + length / 2, start + length];
}

// The positions moving items snap to, in points: the slide's edges and middle, and the edges and middles of its
// areas, placeholders, and every item but those moving, by index, each by the box it is drawn as.
function snapTargets(slide, size, skip) {
  const targets = { x: [0, size[0] / 2, size[0]], y: [0, size[1] / 2, size[1]] };
  const add = ([left, top, width, height]) => {
    targets.x.push(...stops(left, width));
    targets.y.push(...stops(top, height));
  };
  for (const guide of slide.guides || []) {
    add(guide.rect);
  }
  (slide.items || []).forEach((item, index) => {
    if (skip.includes(index)) {
      return;
    }
    if (item.frame) {
      add(itemBox(item));
    } else if (item.from) {
      targets.x.push(item.from[0], item.to[0]);
      targets.y.push(item.from[1], item.to[1]);
    }
  });
  return targets;
}

// The smallest shift within the threshold that lands one of the values on a target.
function nearest(values, targets, threshold) {
  let best = null;
  for (const value of values) {
    for (const target of targets) {
      const shift = target - value;
      if (Math.abs(shift) <= threshold && (!best || Math.abs(shift) < Math.abs(best.shift))) {
        best = { shift, at: target };
      }
    }
  }
  return best;
}

// The targets that the stops land on, once snapped, as lines.
function landed(values, targets, axis) {
  const at = values.map((value) => targets.find((target) => Math.abs(target - value) < 0.01)).filter((t) => t != null);
  return [...new Set(at)].map((target) => ({ axis, at: target }));
}

// A box moved by dx and dy, snapped on each axis by an edge or its middle, with a line at every edge and middle that
// then lines up with a target; without targets, it doesn't snap. An axis that doesn't snap lands on a whole point.
function moveBox([left, top, width, height], dx, dy, targets, threshold) {
  let x = left + dx;
  let y = top + dy;
  const lines = [];
  const snapX = targets && nearest(stops(x, width), targets.x, threshold);
  const snapY = targets && nearest(stops(y, height), targets.y, threshold);
  if (snapX) {
    x += snapX.shift;
    lines.push(...landed(stops(x, width), targets.x, 'x'));
  } else {
    x = Math.round(x);
  }
  if (snapY) {
    y += snapY.shift;
    lines.push(...landed(stops(y, height), targets.y, 'y'));
  } else {
    y = Math.round(y);
  }
  return { box: [x, y, width, height], lines };
}

// A box resized from a handle such as 'se', its moving edges snapped or on whole points, at least a point wide and
// high. With aspect, a corner keeps the box's proportions, which snapping would break, so it doesn't snap.
function resizeBox(box, handle, dx, dy, targets, threshold, aspect) {
  const [x, y, width, height] = box;
  let left = x;
  let top = y;
  let right = x + width;
  let bottom = y + height;
  const lines = [];
  const snap = (value, axis) => {
    const hit = targets && nearest([value], targets[axis], threshold);
    if (!hit) {
      return Math.round(value);
    }
    lines.push({ axis, at: hit.at });
    return hit.at;
  };
  if (handle.includes('w')) {
    left = snap(left + dx, 'x');
  }
  if (handle.includes('e')) {
    right = snap(right + dx, 'x');
  }
  if (handle.includes('n')) {
    top = snap(top + dy, 'y');
  }
  if (handle.includes('s')) {
    bottom = snap(bottom + dy, 'y');
  }
  if (aspect && handle.length === 2 && width > 0 && height > 0) {
    let newWidth = right - left;
    let newHeight = bottom - top;
    if (Math.abs(newWidth / width) > Math.abs(newHeight / height)) {
      newHeight = newWidth * height / width;
    } else {
      newWidth = newHeight * width / height;
    }
    left = handle.includes('w') ? Math.round(right - newWidth) : left;
    right = handle.includes('w') ? right : Math.round(left + newWidth);
    top = handle.includes('n') ? Math.round(bottom - newHeight) : top;
    bottom = handle.includes('n') ? bottom : Math.round(top + newHeight);
    lines.length = 0;
  }
  if (right - left < 1) {
    [left, right] = handle.includes('w') ? [right - 1, right] : [left, left + 1];
  }
  if (bottom - top < 1) {
    [top, bottom] = handle.includes('n') ? [bottom - 1, bottom] : [top, top + 1];
  }
  return { box: [left, top, right - left, bottom - top], lines };
}

// A line's end moved by dx and dy, snapped on each axis or on a whole point. Kept straight from the line's other end,
// as with shift in PowerPoint, it turns in steps of 45 degrees: level or upright, it keeps that end's other axis
// exactly and snaps only along the line; diagonal, it doesn't snap, which would bend it.
function movePoint([x, y], dx, dy, targets, threshold, anchor) {
  const lines = [];
  const snap = (value, axis) => {
    const hit = targets && nearest([value], targets[axis], threshold);
    if (!hit) {
      return Math.round(value);
    }
    lines.push({ axis, at: hit.at });
    return hit.at;
  };
  if (!anchor) {
    return { point: [snap(x + dx, 'x'), snap(y + dy, 'y')], lines };
  }
  const [ax, ay] = anchor;
  const vx = x + dx - ax;
  const vy = y + dy - ay;
  const step = ((Math.round(Math.atan2(vy, vx) / (Math.PI / 4)) % 4) + 4) % 4;
  if (step === 0) {
    return { point: [snap(x + dx, 'x'), ay], lines };
  }
  if (step === 2) {
    return { point: [ax, snap(y + dy, 'y')], lines };
  }
  const sign = step === 1 ? 1 : -1;
  const along = Math.round((vx + sign * vy) / 2);
  return { point: [ax + along, ay + sign * along], lines };
}

// A whole line moved, snapped by the box its ends span.
function moveLine(from, to, dx, dy, targets, threshold) {
  const box = itemBox({ from, to });
  const moved = moveBox(box, dx, dy, targets, threshold);
  const shiftX = moved.box[0] - box[0];
  const shiftY = moved.box[1] - box[1];
  return {
    from: [from[0] + shiftX, from[1] + shiftY],
    to: [to[0] + shiftX, to[1] + shiftY],
    lines: moved.lines
  };
}

// The box an item spans: the one it is drawn as, which text that grows to fit sizes rather than its frame, or the box
// a line's ends span.
function itemBox(item) {
  if (item.frame) {
    return item.drawn || item.frame;
  }
  const [x1, y1] = item.from;
  const [x2, y2] = item.to;
  return [Math.min(x1, x2), Math.min(y1, y2), Math.abs(x2 - x1), Math.abs(y2 - y1)];
}

function unionBox(boxes) {
  const left = Math.min(...boxes.map((box) => box[0]));
  const top = Math.min(...boxes.map((box) => box[1]));
  const right = Math.max(...boxes.map((box) => box[0] + box[2]));
  const bottom = Math.max(...boxes.map((box) => box[1] + box[3]));
  return [left, top, right - left, bottom - top];
}

function movable(item) {
  return !item.edit.locked && Boolean(item.edit.frame || item.edit.from);
}

// Whether a line crosses a box, by clipping it to the box's edges.
function lineCrosses([x1, y1], [x2, y2], [left, top, width, height]) {
  let start = 0;
  let end = 1;
  const dx = x2 - x1;
  const dy = y2 - y1;
  for (const [p, q] of [[-dx, x1 - left], [dx, left + width - x1], [-dy, y1 - top], [dy, top + height - y1]]) {
    if (p === 0) {
      if (q < 0) {
        return false;
      }
    } else if (p < 0) {
      start = Math.max(start, q / p);
    } else {
      end = Math.min(end, q / p);
    }
  }
  return start <= end;
}

// The movable items a box dragged across the slide touches, by index. One that holds the whole box is passed over,
// since the box was drawn inside it, as over a full-bleed picture.
function boxPicks(items, box) {
  const [left, top, width, height] = box;
  const picked = [];
  items.forEach((item, index) => {
    if (!movable(item)) {
      return;
    }
    if (item.from) {
      if (lineCrosses(item.from, item.to, box)) {
        picked.push(index);
      }
      return;
    }
    const [x, y, w, h] = itemBox(item);
    const touches = x <= left + width && x + w >= left && y <= top + height && y + h >= top;
    const holds = x <= left && y <= top && x + w >= left + width && y + h >= top + height;
    if (touches && !holds) {
      picked.push(index);
    }
  });
  return picked;
}

// Items moved together, snapped by the box around them all as drawn, each frame shifted as that box is.
function moveGroup(items, dx, dy, targets, threshold) {
  const box = unionBox(items.map(itemBox));
  const moved = moveBox(box, dx, dy, targets, threshold);
  const shiftX = moved.box[0] - box[0];
  const shiftY = moved.box[1] - box[1];
  const shift = ([x, y]) => [x + shiftX, y + shiftY];
  const changes = items.map((item) => (item.from
    ? { from: shift(item.from), to: shift(item.to) }
    : { frame: [...shift(item.frame), item.frame[2], item.frame[3]] }));
  return { changes, lines: moved.lines };
}

// #endregion

// #region Editing on the page

const editing = {
  gesture: null,
  nudge: null,
  text: null,
  busy: false,
  reloadPending: false,
  suppressClick: false,
  reorder: null,
  reorderClick: false,
  noticeTimer: null,
  undo: [],
  redo: [],
  // Undos and redos pressed while an edit is in flight, replayed in order once it lands.
  queued: []
};

// While a gesture or a rewording is under way a reload would redraw the slide out from under it, so it waits.
function editingActive() {
  return Boolean((editing.gesture && editing.gesture.started) || (editing.reorder && editing.reorder.started) ||
    editing.nudge || editing.text || editing.busy);
}

function afterEditing() {
  if (!editingActive() && editing.reloadPending) {
    editing.reloadPending = false;
    load();
  }
}

function notice(message) {
  const node = document.getElementById('notice');
  node.textContent = message;
  node.hidden = false;
  clearTimeout(editing.noticeTimer);
  editing.noticeTimer = setTimeout(() => {
    node.hidden = true;
  }, 5000);
}

function slideStage() {
  return document.querySelector('#slide-frame .stage');
}

function stageScale(stage) {
  return stage.getBoundingClientRect().width / stage.offsetWidth;
}

function itemNode(index) {
  return document.querySelector(`#slide-frame .item[data-index="${index}"]`);
}

// Each item that text growing to fit draws other than its frame says the box it is drawn as.
function laidOut(items) {
  return items.map((item, index) => {
    const node = item.frame && item.text?.fit === 'grow' && itemNode(index);
    return node ? { ...item, drawn: drawnBox(node) } : item;
  });
}

function drawnBox(node) {
  const height = parseFloat(node.style.height);
  return [parseFloat(node.style.left), parseFloat(node.style.top), parseFloat(node.style.width),
    Number.isNaN(height) ? node.offsetHeight : height];
}

// Handles on the selected item: eight on a box, one on each end of a line, none on a rotated box or on an item the
// slide doesn't own, and grips along the edges of a box whose words can be reworded. A group has no handles, only a box
// around it all, and a box drawn across the slide shows while it picks one.
function drawSelection() {
  const stage = slideStage();
  stage?.querySelector(':scope > .selection')?.remove();
  if (stage && editing.gesture?.marquee?.box) {
    place(element('div', 'marquee', element('div', 'selection', stage)), editing.gesture.marquee.box);
    return;
  }
  const indexes = selectedIndexes();
  if (stage && indexes.length > 1) {
    const boxes = indexes.map(itemNode).filter(Boolean)
      .map((node) => [node.offsetLeft, node.offsetTop, node.offsetWidth, node.offsetHeight]);
    place(element('div', 'group-box', element('div', 'selection', stage)), unionBox(boxes));
    return;
  }
  const node = selectedNode();
  if (!stage || !node) {
    return;
  }
  const item = currentSlide().items[state.selected.index];
  const layer = element('div', `selection${item.edit.locked ? ' locked' : ''}`, stage);
  if (item.from) {
    if (item.edit.locked) {
      return;
    }
    for (const [end, [x, y]] of [['from', item.from], ['to', item.to]]) {
      const handle = element('div', 'handle end', layer);
      handle.dataset.end = end;
      handle.style.left = `${x}px`;
      handle.style.top = `${y}px`;
    }
    return;
  }
  const box = element('div', 'selection-box', layer);
  place(box, [node.offsetLeft, node.offsetTop, node.offsetWidth, node.offsetHeight]);
  box.style.transform = node.style.transform;
  if (item.edit.locked) {
    return;
  }
  // A press on the box's words selects them, so its edges take the press that moves it.
  if (editing.text || item.edit.text) {
    for (const side of ['n', 'e', 's', 'w']) {
      element('div', `grip ${side}`, box);
    }
  }
  if (item.rotate) {
    return;
  }
  for (const name of HANDLES) {
    element('div', `handle ${name}`, box).dataset.handle = name;
  }
}

function drawSnaps(stage, lines) {
  stage.querySelector(':scope > .snaps')?.remove();
  if (lines.length === 0) {
    return;
  }
  const layer = element('div', 'snaps', stage);
  for (const line of lines) {
    const node = element('div', `snap ${line.axis}`, layer);
    node.style[line.axis === 'x' ? 'left' : 'top'] = `${line.at}px`;
  }
}

// An item drawn again in place with changed geometry, so a resized shape redraws its path and its text rewraps.
function redrawItem(index, node, changed) {
  const stage = slideStage();
  const fresh = renderItem(changed, stage);
  fresh.dataset.index = index;
  fresh.classList.add('selected');
  node.replaceWith(fresh);
  fitText(stage, fresh);
  return fresh;
}

function redraw(gesture, changed) {
  gesture.node = redrawItem(gesture.index, gesture.node, changed);
}

// Items moving together shown where they would land: a box by its place alone, a line drawn again.
function showMoves(move) {
  move.items.forEach((item, at) => {
    const change = move.changes[at];
    if (item.from) {
      move.nodes[at] = redrawItem(move.indexes[at], move.nodes[at], { ...item, ...change });
    } else {
      showMove(move.nodes[at], item, change);
    }
  });
}

// A box shown where it would land, which for text widened to fit is off its frame by as much as before.
function showMove(node, item, change) {
  const [left, top] = itemBox(item);
  node.style.left = `${Math.round(change.frame[0] - item.frame[0] + left)}px`;
  node.style.top = `${Math.round(change.frame[1] - item.frame[1] + top)}px`;
}

// Why an item stays put under the mouse.
function unmoved(item) {
  return item.edit.locked || `${item.id} can't be moved with the mouse`;
}

// Geometry puts what an edit moves on a whole point or a snap target, and leaves the rest as the layout gave it, such
// as an area's 339.64-point width, so this only drops the float noise.
function hundredths(values) {
  return values.map((value) => Math.round(value * 100) / 100);
}

// The values an edit writes, each with the source it replaces.
function valueEdits(item, change) {
  const edits = [];
  for (const key of ['frame', 'from', 'to']) {
    // A drag that ends where it started writes nothing, rather than a frame the layout already gives.
    const was = item[key] && hundredths(item[key]);
    if (change[key] && hundredths(change[key]).some((value, index) => value !== was[index])) {
      edits.push({ path: item.edit[key].path, source: item.edit[key].source, numbers: hundredths(change[key]) });
    }
  }
  return edits;
}

// Edits to the slide's file, and those naming one to the theme's or a layout's, undone from whichever slide made
// them.
function send(slide, edits, kind = 'edit') {
  const layout = state.layout;
  return post('api/edit', { slide, edits },
    (undo) => (undo?.length > 0 ? { slide, layout, edits: undo } : null), kind);
}

// An item's edits, each naming the theme's or layout's file where the item is written there.
function ownEdits(item, edits) {
  return item.edit.file ? edits.map((edit) => ({ ...edit, file: item.edit.file })) : edits;
}

function sendEdits(item, edits) {
  if (edits.length > 0) {
    send(currentSlide().id, ownEdits(item, edits));
  }
}

// What items moved together write, or nothing where none moved.
function sendMoves(slide, move) {
  const edits = move.items.flatMap((item, at) => ownEdits(item, valueEdits(item, move.changes[at])));
  if (edits.length > 0) {
    send(slide, edits);
  } else {
    afterEditing();
  }
}

function sendMove(move, kind = 'edit') {
  return post('api/move', move, (undo) => (undo ? { slide: move.slide, move: undo } : null), kind);
}

// An edit, an undo, or a redo. Each lands its answer on the other's stack, and a new edit forgets what was undone.
// True when the server took it.
async function post(url, request, entry, kind) {
  editing.busy = true;
  let ok = false;
  try {
    const response = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(request)
    });
    const body = await response.json().catch(() => ({}));
    ok = response.ok;
    const undo = ok ? entry(body.undo) : null;
    if (!response.ok) {
      const failed = body.error || `the edit failed (${response.status})`;
      notice(kind === 'edit' ? failed : `couldn't ${kind}: ${failed}`);
    } else if (undo && kind !== 'discard') {
      (kind === 'undo' ? editing.redo : editing.undo).push(undo);
      if (kind === 'edit') {
        editing.redo.length = 0;
      }
    }
  } catch (error) {
    notice(String(error));
  } finally {
    editing.busy = false;
    editing.reloadPending = false;
    await load();
  }
  if (editing.queued.length > 0) {
    stepHistory(editing.queued.shift());
  }
  return ok;
}

// A press on an item starts dragging it, or the whole group where it is one of a group's; outside a group, a press on
// words that can be reworded starts a drag that selects them; on the slide's empty space or the pasteboard around it, a box that picks
// what it touches, adding to the selection with Shift or Ctrl.
function startGesture(event) {
  // Every click follows a press, so what a press before it set no longer stands.
  editing.suppressClick = false;
  flushNudge();
  if (event.button !== 0 || editing.busy || state.view !== 'slide' || reviewing() ||
    event.target.closest('#pick-view')) {
    return;
  }
  if (editing.text) {
    const grip = event.target.closest('.selection .grip, .selection .handle');
    if (grip) {
      gripReworded(event, grip.dataset.handle || null);
    }
    return;
  }
  const handle = event.target.closest('.handle');
  const grip = event.target.closest('.selection .grip');
  const node = handle || grip ? selectedNode() : event.target.closest('#slide-frame .item');
  const slide = currentSlide();
  const stage = slideStage();
  if (!node) {
    const view = event.currentTarget;
    const scrollbar = event.target === view &&
      (event.offsetX >= view.clientWidth || event.offsetY >= view.clientHeight);
    if (stage && !scrollbar && !event.target.closest('button, a, input, textarea, .format-bar')) {
      const added = event.shiftKey || event.ctrlKey || event.metaKey;
      editing.gesture = {
        slide: slide.id,
        pointer: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        started: false,
        marquee: { kept: added ? selectedIndexes() : [], picked: null, box: null }
      };
    }
    return;
  }
  const grouped = selectedIndexes().length > 1 && selectedIndexes().includes(Number(node.dataset.index));
  const words = !handle && !grip && !grouped && !event.shiftKey && !event.ctrlKey && !event.metaKey &&
    event.target.closest('.rewordable .text-flow');
  editing.gesture = words
    ? { pointer: event.pointerId, startX: event.clientX, startY: event.clientY, started: false,
      words: { node, press: event } }
    : itemGesture(event, node, handle ? handle.dataset.handle || handle.dataset.end : null);
}

// The caret nearest a point on the screen, taken in from beyond the flow's edges, as a drag past them selects to the
// line's end, and moved out of a field taking no typing to its nearer side, which a selection takes whole or not at all.
function caretAt(flow, x, y) {
  const box = flow.getBoundingClientRect();
  const caret = document.caretPositionFromPoint?.(Math.min(Math.max(x, box.left + 1), box.right - 1),
    Math.min(Math.max(y, box.top + 1), box.bottom - 1));
  if (!caret || !flow.contains(caret.offsetNode)) {
    return null;
  }
  const bullet = afterBullet(caret.offsetNode, caret.offset);
  if (bullet) {
    return { offsetNode: bullet[0], offset: bullet[1] };
  }
  const node = caret.offsetNode.nodeType === Node.ELEMENT_NODE ? caret.offsetNode : caret.offsetNode.parentElement;
  const field = node.closest('[data-field]');
  if (!field || field.contentEditable !== 'false') {
    return caret;
  }
  const after = caret.offsetNode.nodeType === Node.TEXT_NODE && caret.offset * 2 > caret.offsetNode.length;
  return { offsetNode: field.parentNode, offset: [...field.parentNode.childNodes].indexOf(field) + Number(after) };
}

// The point just after a paragraph's bullet, where a point in the bullet or before it belongs, since the bullet is
// drawn rather than written and a selection ending in it is one the browser won't delete; null for a point past it.
function afterBullet(container, offset) {
  const node = container.nodeType === Node.ELEMENT_NODE ? container : container.parentElement;
  const paragraph = node.closest('.paragraph');
  const bullet = paragraph?.querySelector(':scope > .bullet');
  if (!bullet) {
    return null;
  }
  const after = document.createRange();
  after.setStartAfter(bullet);
  return after.comparePoint(container, offset) < 0 || bullet.contains(container)
    ? [after.startContainer, after.startOffset] : null;
}

// A drag across an item's words selects it, rewords it, and selects the words from the press to the pointer.
function selectWords(gesture, event) {
  const flow = editing.text?.flow;
  if (!gesture.started) {
    gesture.started = true;
    const { node, press } = gesture.words;
    const paragraph = press.target.closest('.paragraph');
    selectItem({
      slide: currentSlide().id,
      index: Number(node.dataset.index),
      id: node.dataset.id,
      owner: node.dataset.owner,
      paragraph: paragraph ? Number(paragraph.dataset.paragraph) : null,
      cell: null,
      point: null
    });
    beginText(node, (begun) => {
      const anchor = caretAt(begun, press.clientX, press.clientY);
      if (anchor) {
        getSelection().collapse(anchor.offsetNode, anchor.offset);
      }
    });
    if (!editing.text) {
      editing.gesture = null;
      return;
    }
    document.getElementById('slide-frame').setPointerCapture(event.pointerId);
    selectWords(gesture, event);
    return;
  }
  const focus = flow && caretAt(flow, event.clientX, event.clientY);
  if (focus) {
    getSelection().extend(focus.offsetNode, focus.offset);
  }
}

function itemGesture(press, node, handle) {
  const slide = currentSlide();
  const index = Number(node.dataset.index);
  const indexes = selectedIndexes();
  const group = !handle && indexes.length > 1 && indexes.includes(index) ? indexes : null;
  const items = laidOut(slide.items);
  return {
    slide: slide.id,
    pointer: press.pointerId,
    startX: press.clientX,
    startY: press.clientY,
    index,
    item: items[index],
    node,
    handle,
    started: false,
    scale: stageScale(slideStage()),
    targets: snapTargets({ ...slide, items }, state.deck.size, group || [index]),
    change: null,
    group: group && { indexes: group, items: group.map((at) => items[at]), nodes: group.map(itemNode) }
  };
}

// A press on a grip or handle of the box being reworded ends the rewording, as in PowerPoint, then moves or resizes
// the box. The page redraws from the file once the words are written, so the gesture waits for that, and is dropped
// if the press ends first.
async function gripReworded(event, handle) {
  event.preventDefault();
  const press = { pointerId: event.pointerId, clientX: event.clientX, clientY: event.clientY };
  const index = Number(editing.text.node.dataset.index);
  const waiting = { pointer: press.pointerId, waiting: true };
  editing.gesture = waiting;
  // The release after a press that never drags clicks the slide, which mustn't take the selection away.
  editing.suppressClick = true;
  await finishText(true);
  const node = itemNode(index);
  if (editing.gesture !== waiting || !node || state.selected?.index !== index) {
    if (editing.gesture === waiting) {
      editing.gesture = null;
    }
    return;
  }
  editing.gesture = itemGesture(press, node, handle);
}

function moveGesture(event) {
  const gesture = editing.gesture;
  if (!gesture || event.pointerId !== gesture.pointer || gesture.waiting) {
    return;
  }
  const screenX = event.clientX - gesture.startX;
  const screenY = event.clientY - gesture.startY;
  if (!gesture.started) {
    if (Math.hypot(screenX, screenY) < DRAG_PIXELS) {
      return;
    }
    if (gesture.words) {
      selectWords(gesture, event);
      return;
    }
    const stuck = gesture.marquee ? null : (gesture.group?.items || [gesture.item]).find((item) => !movable(item));
    if (stuck) {
      notice(unmoved(stuck));
      editing.gesture = null;
      return;
    }
    gesture.started = true;
    document.getElementById('slide-frame').setPointerCapture(event.pointerId);
    if (gesture.marquee) {
      moveMarquee(gesture, event);
      return;
    }
    if (!gesture.handle) {
      document.body.classList.add('moving');
    }
    if (!gesture.group && (!state.selected || state.selected.index !== gesture.index)) {
      const { item } = gesture;
      state.selected = { slide: currentSlide().id, index: gesture.index, id: item.id, owner: item.owner };
      state.group = null;
      state.detail = null;
      markSelection();
      renderInspector();
      loadDetail();
    }
  }
  if (gesture.words) {
    selectWords(gesture, event);
    return;
  }
  gesture.pendingMove = { clientX: event.clientX, clientY: event.clientY, shiftKey: event.shiftKey,
    altKey: event.altKey };
  if (!gesture.moveFrame) {
    gesture.moveFrame = requestAnimationFrame(() => {
      gesture.moveFrame = null;
      if (editing.gesture === gesture && gesture.pendingMove) {
        const pending = gesture.pendingMove;
        gesture.pendingMove = null;
        applyGestureMove(gesture, pending);
      }
    });
  }
}

function applyGestureMove(gesture, event) {
  if (gesture.marquee) {
    moveMarquee(gesture, event);
    return;
  }
  let dx = (event.clientX - gesture.startX) / gesture.scale;
  let dy = (event.clientY - gesture.startY) / gesture.scale;
  if (event.shiftKey && !gesture.handle) {
    [dx, dy] = Math.abs(dx) > Math.abs(dy) ? [dx, 0] : [0, dy];
  }
  const targets = event.altKey ? null : gesture.targets;
  const threshold = SNAP_PIXELS / gesture.scale;
  const { item } = gesture;
  let lines;
  if (gesture.group) {
    const moved = moveGroup(gesture.group.items, dx, dy, targets, threshold);
    gesture.group.changes = moved.changes;
    lines = moved.lines;
    showMoves(gesture.group);
  } else if (item.from) {
    const moved = gesture.handle
      ? movePoint(item[gesture.handle], dx, dy, targets, threshold,
        event.shiftKey ? item[gesture.handle === 'from' ? 'to' : 'from'] : null)
      : moveLine(item.from, item.to, dx, dy, targets, threshold);
    gesture.change = gesture.handle ? { [gesture.handle]: moved.point } : { from: moved.from, to: moved.to };
    lines = moved.lines;
    redraw(gesture, { ...item, ...gesture.change });
  } else if (gesture.handle) {
    const resized = resizeBox(item.frame, gesture.handle, dx, dy, targets, threshold, event.shiftKey);
    gesture.change = { frame: resized.box };
    lines = resized.lines;
    redraw(gesture, { ...item, frame: resized.box });
  } else {
    const moved = moveGroup([item], dx, dy, targets, threshold);
    gesture.change = moved.changes[0];
    lines = moved.lines;
    showMove(gesture.node, item, gesture.change);
  }
  drawSnaps(slideStage(), lines);
  drawSelection();
}

// The box from where the press began to the pointer, in the slide's points, outlining what it picks as it goes.
function moveMarquee(gesture, event) {
  const stage = slideStage();
  const scale = stageScale(stage);
  const origin = stage.getBoundingClientRect();
  const x = [gesture.startX, event.clientX].map((value) => (value - origin.left) / scale);
  const y = [gesture.startY, event.clientY].map((value) => (value - origin.top) / scale);
  const marquee = gesture.marquee;
  marquee.box = [Math.min(...x), Math.min(...y), Math.abs(x[1] - x[0]), Math.abs(y[1] - y[0])];
  marquee.picked = [...new Set([...marquee.kept, ...boxPicks(laidOut(currentSlide().items || []), marquee.box)])];
  markSelection(marquee.picked);
}

function endGesture(event) {
  const gesture = editing.gesture;
  if (!gesture || event.pointerId !== gesture.pointer) {
    return;
  }
  if (gesture.moveFrame) {
    cancelAnimationFrame(gesture.moveFrame);
    gesture.moveFrame = null;
  }
  if (gesture.started && gesture.pendingMove) {
    const pending = gesture.pendingMove;
    gesture.pendingMove = null;
    applyGestureMove(gesture, pending);
  }
  editing.gesture = null;
  if (!gesture.started) {
    return;
  }
  editing.suppressClick = true;
  if (gesture.words) {
    return;
  }
  if (gesture.marquee) {
    selectGroup(gesture.marquee.picked);
    afterEditing();
    return;
  }
  document.body.classList.remove('moving');
  drawSnaps(slideStage(), []);
  if (gesture.group) {
    sendMoves(gesture.slide, gesture.group);
    return;
  }
  const edits = gesture.change ? valueEdits(gesture.item, gesture.change) : [];
  if (edits.length > 0) {
    send(gesture.slide, ownEdits(gesture.item, edits));
  } else {
    afterEditing();
  }
}

// Arrow keys nudge the selected item or group a point, or ten with Shift, and write once the keys rest. Returns
// whether the key was a nudge.
function nudgeKey(event) {
  const steps = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  const indexes = selectedIndexes();
  if (!(event.key in steps) || indexes.length === 0 || state.presenting) {
    return false;
  }
  if (editing.busy) {
    return true;
  }
  const slide = currentSlide();
  const drawn = laidOut(slide.items);
  const items = indexes.map((index) => drawn[index]);
  const stuck = items.find((item) => !movable(item));
  if (stuck) {
    notice(unmoved(stuck));
    return true;
  }
  const key = `${slide.id} ${indexes.join(' ')}`;
  if (editing.nudge && editing.nudge.key !== key) {
    flushNudge();
    return true;
  }
  const size = event.shiftKey ? 10 : 1;
  const nudge = editing.nudge ||
    { key, slide: slide.id, indexes, items, nodes: indexes.map(itemNode), dx: 0, dy: 0 };
  editing.nudge = nudge;
  nudge.dx += steps[event.key][0] * size;
  nudge.dy += steps[event.key][1] * size;
  nudge.changes = moveGroup(items, nudge.dx, nudge.dy, null, 0).changes;
  showMoves(nudge);
  drawSelection();
  clearTimeout(nudge.timer);
  nudge.timer = setTimeout(flushNudge, NUDGE_DELAY);
  return true;
}

// Writes a nudge still waiting for the keys to rest. Whatever changes the selection calls this first, so the next
// arrow key starts a nudge of its own rather than adding to the last one's.
function flushNudge() {
  const nudge = editing.nudge;
  if (!nudge) {
    return;
  }
  clearTimeout(nudge.timer);
  editing.nudge = null;
  sendMoves(nudge.slide, nudge);
}

// Delete or Backspace removes the selected elements from the slide's file, leaving those the layout or theme gives,
// or on a layout's stage from the layout's file. Returns whether the key was one of them.
function deleteKey(event) {
  const indexes = selectedIndexes();
  if (!(event.key === 'Delete' || event.key === 'Backspace') || indexes.length === 0 || state.presenting) {
    return false;
  }
  if (editingActive()) {
    return true;
  }
  const slide = currentSlide();
  const items = indexes.map((index) => slide.items[index]);
  const kept = items.filter((item) => !item.edit.delete);
  if (kept.length > 0 && state.layout) {
    notice(`${kept.map(elementName).join(', ')} ${kept.length > 1 ? 'stay' : 'stays'}: only elements are deleted ` +
      'here, and the rest come from the layout or theme');
  } else if (kept.length > 0) {
    notice(kept.length > 1
      ? `${kept.map(elementName).join(', ')} stay: the layout or theme gives them`
      : kept[0].edit.locked || `${kept[0].id} is a placeholder the layout gives, so it can't be deleted; empty its text instead`);
  }
  const deleted = items.filter((item) => item.edit.delete);
  if (deleted.length === 0) {
    return true;
  }
  selectItem(null);
  send(slide.id, deleted.flatMap((item) =>
    ownEdits(item, [{ path: item.edit.delete.path, source: item.edit.delete.source, delete: true }])));
  return true;
}

// Delete or Backspace on a slide focused in the sidebar, or the current one in the grid, removes it and its file,
// showing the slide after it. Returns whether the key was one of them.
function deleteSlideKey(event) {
  if (!(event.key === 'Delete' || event.key === 'Backspace') || state.presenting || reviewing()) {
    return false;
  }
  const container = document.getElementById(state.view === 'grid' ? 'grid' : 'thumbnails');
  const node = state.view === 'grid'
    ? container.querySelector(`[data-slide="${CSS.escape(currentSlide().id)}"]`)
    : event.target.closest('#thumbnails [data-slide]');
  if (!node) {
    return false;
  }
  if (editingActive()) {
    return true;
  }
  if (node.dataset.pick) {
    notice('Keep one of its variants, or none, rather than deleting a pick');
    return true;
  }
  const slides = state.deck.slides;
  const index = slides.findIndex((slide) => slide.id === node.dataset.slide);
  const next = slides[index + 1] || slides[index - 1];
  if (next) {
    select(next.id);
  }
  sendMove({ slide: node.dataset.slide, from: listEntry(nodeBefore(container, node)), to: null, delete: true });
  return true;
}

// Ctrl+Z undoes the last edit on any slide, showing that slide, and Ctrl+Shift+Z or Ctrl+Y redoes it. Returns
// whether the key was one of them.
function undoKey(event) {
  const key = event.key.toLowerCase();
  if (!(event.ctrlKey || event.metaKey) || event.altKey || !(key === 'z' || key === 'y') || state.presenting) {
    return false;
  }
  const kind = key === 'y' || event.shiftKey ? 'redo' : 'undo';
  if (editing.busy && !editing.text) {
    editing.queued.push(kind);
    return true;
  }
  if (editingActive()) {
    return true;
  }
  stepHistory(kind);
  return true;
}

// An item, or with no id the whole slide, written back as the revision compared against has it, undone as an edit.
function revert(slide, id, owner) {
  if (editingActive()) {
    return;
  }
  post('api/revert', { base: state.compare.commit, slide, id, owner },
    (undo) => (undo?.length > 0 ? { slide, edits: undo } : null), 'edit');
}

function stepHistory(kind) {
  const entry = editing[kind].pop();
  if (entry) {
    if (entry.layout && entry.layout !== state.layout) {
      editLayout(entry.layout);
    } else if (!entry.layout && (state.layout || entry.slide !== state.current)) {
      select(entry.slide);
    }
    if (entry.move) {
      sendMove(entry.move, kind);
    } else if (entry.pick) {
      sendPick(entry.pick, entry.first, kind);
    } else if (entry.comment) {
      sendComment(entry.comment, entry.slide, kind);
    } else {
      send(entry.slide, entry.edits, kind);
    }
  } else {
    editing.queued.length = 0;
  }
}

// #endregion

// #region Rewording text

// A paragraph's text as the server reads it back: fields as FIELD_MARK, without bullets or the placeholder that
// keeps an empty paragraph's height.
function paragraphText(node) {
  let text = '';
  for (const child of node.childNodes) {
    if (child.nodeType === Node.TEXT_NODE) {
      text += child.data;
    } else if (child.nodeName === 'BR') {
      text += '\n';
    } else if (child.nodeType !== Node.ELEMENT_NODE || child.classList.contains('bullet')) {
      continue;
    } else if (child.dataset.field !== undefined) {
      text += FIELD_MARK;
    } else {
      text += paragraphText(child);
    }
  }
  return text.replace(/​/g, '');
}

// The fields left in the text, in the order their marks stand in its paragraphs, so the file keeps those the page kept.
function fieldNames(flow) {
  return [...flow.querySelectorAll('.paragraph [data-field]')].map((span) => span.dataset.field);
}

// A paragraph's last <br> draws no line; the browser leaves one to hold open a paragraph whose words are deleted.
function paragraphTexts(flow) {
  return [...flow.querySelectorAll('.paragraph')].map((paragraph) => {
    const text = paragraphText(paragraph);
    return paragraph.lastChild?.nodeName === 'BR' ? text.replace(/\n$/, '') : text;
  });
}

function startText(event) {
  const node = event.target.closest('#slide-frame .item');
  if (!node || editing.busy || editing.text || reviewing()) {
    return;
  }
  // A double click has already selected the word under it; keep that, or else put the caret where it landed.
  beginText(node, (flow) => {
    const selection = getSelection();
    if (selection.isCollapsed || !flow.contains(selection.anchorNode)) {
      const caret = document.caretPositionFromPoint?.(event.clientX, event.clientY);
      if (caret && flow.contains(caret.offsetNode)) {
        selection.collapse(caret.offsetNode, caret.offset);
      }
    }
  });
}

function beginText(node, place) {
  const item = currentSlide().items[Number(node.dataset.index)];
  const flow = node.querySelector(':scope > .text-box > .text-flow');
  if (!item.edit.text) {
    if (flow || item.edit.textLocked) {
      notice(item.edit.textLocked || item.edit.locked || `${item.id}'s text can't be edited on the slide`);
    }
    return;
  }
  if (!flow) {
    return;
  }
  const fields = [];
  for (const fixed of flow.querySelectorAll('.bullet, [data-field]')) {
    if (fixed.dataset.fieldEdit && fixed.children.length === 0) {
      fields.push({ span: fixed, edit: JSON.parse(fixed.dataset.fieldEdit), before: fieldText(fixed) });
      if (!fixed.firstChild) {
        fixed.append('\u200B');
      }
    } else {
      fixed.contentEditable = 'false';
    }
  }
  holdCarets(flow);
  editing.text = { slide: currentSlide().id, node, item, flow, fields, before: paragraphTexts(flow),
    shell: flow.querySelector('.paragraph')?.cloneNode(false) };
  node.classList.add('editing');
  drawSelection();
  flow.contentEditable = 'true';
  flow.focus();
  place(flow);
  showFormatBar(node);
  flow.addEventListener('keydown', textKey);
  flow.addEventListener('beforeinput', textInput);
  flow.addEventListener('paste', textPaste);
  flow.addEventListener('input', keepParagraph);
  flow.addEventListener('blur', () => finishText(true), { once: true });
}

// Firefox puts no caret beside a field without text there to hold it. Where there is text, a zero-width space would
// only break the kerning across it, which can wrap the lines differently from how the slide draws them.
function holdCarets(flow) {
  for (const field of flow.querySelectorAll('.paragraph [data-field]')) {
    if (!textBeside(field, false)) {
      field.before('\u200B');
    }
    if (!textBeside(field, true)) {
      field.after('\u200B');
    }
  }
}

// The text node touching a field, in whichever run holds it, or null where a bullet, a break, another field, or
// nothing does.
function textBeside(field, forward) {
  let node = forward ? field.nextSibling : field.previousSibling;
  while (node && node.nodeType !== Node.TEXT_NODE) {
    if (node.nodeType !== Node.ELEMENT_NODE || node.matches('.bullet, [data-field]')) {
      return null;
    }
    node = forward ? node.firstChild : node.lastChild;
  }
  return node?.length > 0 ? node : null;
}

function textKey(event) {
  event.stopPropagation();
  if (zoomKey(event)) {
    event.preventDefault();
    return;
  }
  const marks = { b: 'bold', i: 'italic', u: 'underline' };
  const mark = (event.ctrlKey || event.metaKey) && !event.altKey && marks[event.key.toLowerCase()];
  if (!mark && (event.key.length === 1 || event.key === 'Backspace' || event.key === 'Delete')) {
    settleSelection();
  }
  const locked = caretField('false');
  if (mark) {
    event.preventDefault();
    formatText(mark);
  } else if (locked && event.key.length === 1 && !event.ctrlKey && !event.metaKey) {
    event.preventDefault();
    notice(lockedField(locked));
  } else if (event.key === 'Enter' && !event.isComposing) {
    event.preventDefault();
    if (!stepOutOfField()) {
      return;
    }
    // The title and placeholders are a paragraph each, so Enter breaks the line there.
    if (editing.text.item.role) {
      breakLine();
    } else {
      splitParagraph();
    }
  } else if ((event.key === 'Backspace' || event.key === 'Delete') && joinParagraphs(event.key === 'Delete')) {
    event.preventDefault();
  } else if (locked && (event.key === 'Backspace' || event.key === 'Delete') &&
    !leaveField(locked, event.key === 'Delete')) {
    event.preventDefault();
    notice(lockedField(locked));
  } else if (event.key === 'Escape') {
    event.preventDefault();
    finishText(true);
  } else if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !event.ctrlKey && !event.metaKey &&
    !event.altKey && (event.shiftKey || getSelection().isCollapsed)) {
    event.preventDefault();
    stepCaret(event.key === 'ArrowLeft' ? 'backward' : 'forward', event.shiftKey);
  }
}

// The zero-width spaces holding the caret beside a field draw nothing, so an arrow steps over them as well as the
// character it would otherwise seem to skip.
function stepCaret(direction, extend) {
  const selection = getSelection();
  for (let steps = 0; steps < 4; steps++) {
    const node = selection.focusNode;
    const offset = selection.focusOffset;
    selection.modify(extend ? 'extend' : 'move', direction, 'character');
    const crossed = document.createRange();
    crossed.setStart(node, offset);
    crossed.setEnd(selection.focusNode, selection.focusOffset);
    if (crossed.collapsed) {
      crossed.setStart(selection.focusNode, selection.focusOffset);
      crossed.setEnd(node, offset);
    }
    const text = crossed.toString();
    if (text === '' && node === selection.focusNode && offset === selection.focusOffset) {
      return;
    }
    if (text.replace(/​/g, '') !== '') {
      return;
    }
  }
}

// A selection reaching into a field taking no typing from outside it takes the whole field, so deleting or typing
// over it replaces the field rather than being refused for the part of it selected, and one reaching into a bullet
// ends after it.
function settleSelection() {
  const selection = getSelection();
  if (selection.isCollapsed || selection.rangeCount === 0) {
    return;
  }
  const range = selection.getRangeAt(0);
  const locked = (node) => {
    const field = (node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement).closest('[data-field]');
    return field && editing.text.flow.contains(field) && field.contentEditable === 'false' ? field : null;
  };
  const first = locked(range.startContainer);
  const last = locked(range.endContainer);
  if (first && first === last) {
    return;
  }
  const anchor = document.createRange();
  anchor.setStart(selection.anchorNode, selection.anchorOffset);
  const backward = anchor.comparePoint(selection.focusNode, selection.focusOffset) < 0;
  const start = afterBullet(range.startContainer, range.startOffset);
  const end = afterBullet(range.endContainer, range.endOffset);
  if (first) {
    range.setStartBefore(first);
  } else if (start) {
    range.setStart(...start);
  }
  if (last) {
    range.setEndAfter(last);
  } else if (end) {
    range.setEnd(...end);
  }
  const [from, to] = backward ? [[range.endContainer, range.endOffset], [range.startContainer, range.startOffset]]
    : [[range.startContainer, range.startOffset], [range.endContainer, range.endOffset]];
  selection.setBaseAndExtent(...from, ...to);
}

// A caret at the start of a field taking no typing, before Backspace, or at its end, before Delete, moves out past any
// character holding the caret there, so the key takes the text beside the field, which the browser won't from inside
// it. True when it moved.
function leaveField(span, forward) {
  const selection = getSelection();
  const at = selection.isCollapsed ? fieldOffset(span, selection.anchorNode, selection.anchorOffset, true) : null;
  if (at !== (forward ? fieldText(span).length : 0)) {
    return false;
  }
  const holder = textBeside(span, forward);
  if (!holder) {
    return false;
  }
  const held = forward ? holder.data.startsWith('​') : holder.data.endsWith('​');
  selection.collapse(holder, forward ? Number(held) : holder.length - Number(held));
  return true;
}

function breakLine() {
  const selection = getSelection();
  const range = selection.getRangeAt(0);
  range.deleteContents();
  dropSpaces(range);
  // The caret has no place after a break that ends the text without something there to hold it.
  const holder = document.createTextNode('\u200B');
  range.insertNode(holder);
  range.insertNode(document.createElement('br'));
  selection.collapse(holder, 1);
}

// The spaces where a line breaks would only trail one line or lead the next, in whichever runs hold them, though not in
// a field, whose text is its value.
function dropSpaces(range) {
  const paragraph = caretParagraph(range);
  if (!paragraph) {
    return;
  }
  const walker = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
  const before = [];
  const after = [];
  while (walker.nextNode()) {
    const node = walker.currentNode;
    if (node === range.startContainer) {
      before.unshift(node);
      after.push(node);
    } else if (range.comparePoint(node, 0) < 0) {
      before.unshift(node);
    } else {
      after.push(node);
    }
  }
  // From the caret outward, past the zero-width spaces that hold a caret beside a field.
  const trim = (nodes, forward) => {
    for (const node of nodes) {
      if (node.parentElement.closest('[data-field], .bullet')) {
        return;
      }
      let at = node === range.startContainer ? range.startOffset : forward ? 0 : node.length;
      while (forward ? at < node.length : at > 0) {
        const index = forward ? at : at - 1;
        if (node.data[index] === ' ') {
          node.deleteData(index, 1);
        } else if (node.data[index] !== '\u200B') {
          return;
        } else if (forward) {
          at++;
        }
        if (!forward) {
          at--;
        }
      }
    }
  };
  trim(before, false);
  trim(after, true);
}

function caretParagraph(range) {
  const node = range.startContainer;
  const paragraph = (node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement).closest('.paragraph');
  return editing.text.flow.contains(paragraph) ? paragraph : null;
}

// The paragraph splits at the caret, its second half taking its bullet until the file redraws it.
function splitParagraph() {
  const selection = getSelection();
  const range = selection.getRangeAt(0);
  const paragraph = caretParagraph(range);
  if (!paragraph) {
    return;
  }
  range.deleteContents();
  dropSpaces(range);
  const bullet = paragraph.querySelector(':scope > .bullet');
  // A caret before the bullet, as Home leaves it, splits after it, so the bullet stays whole.
  if (bullet && range.comparePoint(paragraph, [...paragraph.childNodes].indexOf(bullet) + 1) > 0) {
    range.setStartAfter(bullet);
    range.collapse(true);
  }
  const tail = document.createRange();
  tail.setStart(range.startContainer, range.startOffset);
  tail.setEnd(paragraph, paragraph.childNodes.length);
  const moved = tail.extractContents();
  const next = paragraph.cloneNode(false);
  if (bullet) {
    next.append(bullet.cloneNode(true));
  }
  next.append(moved);
  // A half left empty keeps none of the runs split from the other, such as a bold one, since the file writes what is
  // typed there in the paragraph's own style, and it would show it in theirs until then.
  for (const half of [paragraph, next]) {
    if (paragraphText(half).length === 0) {
      half.replaceChildren(...[...half.children].filter((child) => child.classList.contains('bullet')), '\u200B');
    }
  }
  paragraph.after(next);
  selection.collapse(next, bullet ? 1 : 0);
}

// Backspace at a paragraph's start, or Delete at its end, joins it to its neighbour; true when it did.
function joinParagraphs(forward) {
  const selection = getSelection();
  const range = selection.rangeCount > 0 ? selection.getRangeAt(0) : null;
  const paragraph = range?.collapsed && caretParagraph(range);
  if (!paragraph || editing.text.item.role) {
    return false;
  }
  const at = textOffset(paragraph, range.startContainer, range.startOffset);
  const [first, second] = forward ? [paragraph, paragraph.nextElementSibling]
    : [paragraph.previousElementSibling, paragraph];
  if (at !== (forward ? paragraphText(paragraph).length : 0) || !second?.classList.contains('paragraph') ||
    !first?.classList.contains('paragraph')) {
    return false;
  }
  const join = document.createRange();
  join.selectNodeContents(first);
  join.collapse(false);
  for (const child of [...second.childNodes]) {
    if (!child.classList?.contains('bullet')) {
      first.append(child);
    }
  }
  second.remove();
  selection.removeAllRanges();
  selection.addRange(join);
  return true;
}

// Editing on the slide rewords paragraphs; adding one is an edit to the file.
function textInput(event) {
  if (event.inputType === 'insertParagraph' || event.inputType === 'insertLineBreak') {
    event.preventDefault();
    return;
  }
  const typing = event.inputType === 'insertText' || event.inputType === 'insertReplacementText';
  const target = event.getTargetRanges()[0];
  if (event.isComposing || !target || !(typing || event.inputType.startsWith('delete'))) {
    return;
  }
  const range = document.createRange();
  range.setStart(target.startContainer, target.startOffset);
  range.setEnd(target.endContainer, target.endOffset);
  const data = typing ? event.data ?? event.dataTransfer?.getData('text/plain') ?? '' : '';
  if (fieldInput(range, data)) {
    event.preventDefault();
  }
}

// Deleting every word takes the paragraph holding them with it, and what is typed next would land outside any, so the
// flow gets an empty one again, in the first paragraph's style, to type into.
function keepParagraph() {
  const { flow, shell } = editing.text ?? {};
  if (!flow || !shell) {
    return;
  }
  if (flow.querySelector('.paragraph')) {
    holdCarets(flow);
    return;
  }
  const paragraph = shell.cloneNode(false);
  paragraph.append(...flow.childNodes);
  if (!paragraph.firstChild) {
    paragraph.append('​');
  }
  flow.append(paragraph);
  getSelection().collapse(paragraph, paragraph.childNodes.length - Number(paragraph.lastChild.nodeName === 'BR'));
}

function textPaste(event) {
  event.preventDefault();
  const text = event.clipboardData.getData('text/plain').replace(/\s*\n\s*/g, ' ');
  const selection = getSelection();
  if (selection.rangeCount === 0 || !fieldInput(selection.getRangeAt(0), text)) {
    document.execCommand('insertText', false, text);
  }
}

function fieldText(span) {
  return span.textContent.replace(/\u200B/g, '');
}

// Typing over a field's text rewrites the field's value, so text typed in a field, or over the whole of one, is
// written into it here: the browser would drop a field emptied of its text, and the field with it. True when it was.
function fieldInput(range, data) {
  for (const { span } of editing.text.fields) {
    if (!span.isConnected || !range.intersectsNode(span)) {
      continue;
    }
    const start = fieldOffset(span, range.startContainer, range.startOffset, true);
    const end = fieldOffset(span, range.endContainer, range.endOffset, false);
    const text = fieldText(span);
    if (start === null || end === null) {
      return false;
    }
    // Deleting nothing is moving past the characters that hold the caret, except in an emptied field, which stays.
    if (start === end && data === '') {
      return text === '';
    }
    const typed = text.slice(0, start) + data + text.slice(end);
    // An emptied field keeps a character to hold the caret, so what is typed next goes into it.
    span.textContent = typed || '\u200B';
    getSelection().collapse(span.firstChild, typed ? start + data.length : 1);
    return true;
  }
  return false;
}

// Characters of a field's text before a range's edge, or null where the range takes in text outside the field; an
// edge outside it, past only the characters that hold the caret, is the field's start or end.
function fieldOffset(span, container, offset, start) {
  const length = fieldText(span).length;
  if (span.contains(container)) {
    return container.nodeType === Node.TEXT_NODE ? container.data.slice(0, offset).replace(/\u200B/g, '').length
      : offset === 0 ? 0 : length;
  }
  const between = document.createRange();
  if (start) {
    between.setStart(container, offset);
    between.setEndBefore(span);
  } else {
    between.setStartAfter(span);
    between.setEnd(container, offset);
  }
  return between.toString().replace(/\u200B/g, '') === '' ? (start ? 0 : length) : null;
}

// A caret at either end of a field moves just outside it, so a break typed there leaves the field whole; false, with a
// notice, when the caret is inside the field, whose value is one line.
function stepOutOfField() {
  const field = caretField('false') ?? caretField('inherit');
  if (!field) {
    return true;
  }
  const selection = getSelection();
  const at = selection.isCollapsed ? fieldOffset(field, selection.focusNode, selection.focusOffset, true) : null;
  if (at !== 0 && at !== fieldText(field).length) {
    notice(`${fieldText(field)} is one value, so a line can't break inside it`);
    return false;
  }
  const range = document.createRange();
  if (at === 0) {
    range.setStartBefore(field);
  } else {
    range.setStartAfter(field);
  }
  selection.collapse(range.startContainer, range.startOffset);
  return true;
}

// The field the caret is in, among those taking no typing ('false') or those that do ('inherit').
function caretField(editable) {
  const node = getSelection().focusNode;
  const field = (node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement)?.closest('[data-field]');
  return field && editing.text.flow.contains(field) && field.contentEditable === editable ? field : null;
}

function lockedField(span) {
  const name = `\${${span.dataset.field}}`;
  return span.dataset.field === 'slide' ? `${name} is the slide's number`
    : span.dataset.trace ? `${name} reads from a book; change it there`
    : `${name} can't be typed over on the slide`;
}

// The values of the fields typed over, each written where presentation.yaml defines it, once however often it shows.
function fieldEdits(editor) {
  const edits = new Map();
  for (const { span, edit, before } of editor.fields) {
    const value = span.isConnected ? fieldText(span).trim() : before;
    if (value === before.trim()) {
      continue;
    }
    if (value === '') {
      notice(`\${${span.dataset.field}} can't be empty, so it keeps its value`);
      continue;
    }
    edits.set(edit.path, { file: edit.file, path: edit.path, source: edit.source, value });
  }
  return [...edits.values()];
}

function finishText(commit) {
  const editor = editing.text;
  if (!editor) {
    return;
  }
  editing.text = null;
  hideFormatBar();
  const after = paragraphTexts(editor.flow);
  editor.flow.contentEditable = 'false';
  const changed = after.length !== editor.before.length || after.some((text, index) => text !== editor.before[index]);
  const edits = commit ? fieldEdits(editor) : [];
  if (commit && changed) {
    const formats = armedFormats(editor.flow);
    edits.unshift({ path: editor.item.edit.text.path, source: editor.item.edit.text.source, paragraphs: after,
      fields: fieldNames(editor.flow), ...(formats.length > 0 && { formats }) });
  }
  if (edits.length > 0) {
    return sendRewording(editor.slide, edits);
  }
  if (editing.reloadPending) {
    afterEditing();
  } else {
    renderSlide();
  }
}

// Formatting the file refuses, such as unbolding text its style makes bold, would take the words typed with it, so
// once the refusal shows, the words are sent again without it.
async function sendRewording(slide, edits) {
  if (!(await send(slide, edits)) && edits.some((edit) => edit.formats)) {
    await send(slide, edits.map(({ formats, ...edit }) => edit));
  }
}

// #endregion

// #region Formatting text

const FORMAT_MARKS = [['bold', 'B', 'Bold (Ctrl+B)'], ['italic', 'I', 'Italic (Ctrl+I)'],
  ['underline', 'U', 'Underline (Ctrl+U)']];

// A bar above the text being reworded; pressing a button keeps the selection, since it takes no focus.
function showFormatBar(node) {
  hideFormatBar();
  const view = document.getElementById('slide-view');
  const bar = element('div', 'format-bar', view);
  bar.id = 'format-bar';
  for (const [mark, label, title] of FORMAT_MARKS) {
    const button = element('button', `format-${mark}`, bar);
    button.type = 'button';
    button.textContent = label;
    button.title = title;
    button.setAttribute('aria-label', title);
    button.addEventListener('pointerdown', (event) => event.preventDefault());
    button.addEventListener('click', () => formatText(mark));
  }
  const box = node.getBoundingClientRect();
  const frame = view.getBoundingClientRect();
  const top = box.top - frame.top - bar.offsetHeight - 8;
  bar.style.left = `${Math.max(4, box.left - frame.left) + view.scrollLeft}px`;
  bar.style.top = `${(top < 4 ? box.bottom - frame.top + 8 : top) + view.scrollTop}px`;
}

function hideFormatBar() {
  document.getElementById('format-bar')?.remove();
}

// Characters of a paragraph's text, as paragraphText counts them, before a point in it.
function textOffset(paragraph, container, offset) {
  const range = document.createRange();
  range.setStart(paragraph, 0);
  range.setEnd(container, offset);
  return paragraphText(range.cloneContents()).length;
}

// Characters before a selection's edge, as textOffset counts them, where an edge in a field's text takes in the whole
// field, which formats as one character.
function formatOffset(paragraph, container, offset, start) {
  const node = container.nodeType === Node.ELEMENT_NODE ? container : container.parentElement;
  const field = node.closest('[data-field]');
  if (!field || !paragraph.contains(field)) {
    return textOffset(paragraph, container, offset);
  }
  const at = fieldOffset(field, container, offset, start);
  const after = start ? at === fieldText(field).length : at !== 0;
  return textOffset(paragraph, field.parentNode, [...field.parentNode.childNodes].indexOf(field) + (after ? 1 : 0));
}

// The point in a paragraph after that many of its characters, a field or a line break counting as one.
function textPoint(paragraph, count) {
  let left = count;
  const walk = (node) => {
    for (const child of node.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        let seen = 0;
        for (let at = 0; at <= child.data.length; at++) {
          if (seen === left) {
            return [child, at];
          }
          if (at < child.data.length && child.data[at] !== '\u200B') {
            seen++;
          }
        }
        left -= seen;
      } else if (child.nodeType === Node.ELEMENT_NODE && !child.classList.contains('bullet')) {
        if (child.dataset.field !== undefined || child.nodeName === 'BR') {
          left -= 1;
          if (left === 0) {
            return [child.parentNode, [...child.parentNode.childNodes].indexOf(child) + 1];
          }
        } else {
          const found = walk(child);
          if (found) {
            return found;
          }
        }
      }
    }
    return null;
  };
  return walk(paragraph) || [paragraph, paragraph.childNodes.length];
}

// The text nodes a range takes in more than spaces of, leaving out bullets and a node it only touches at an edge,
// such as the next run's start where a selection ends after a bold run that closes mid-word.
function selectedTexts(range) {
  const texts = [];
  const walker = document.createTreeWalker(range.commonAncestorContainer, NodeFilter.SHOW_TEXT);
  for (let node = walker.currentNode; node; node = walker.nextNode()) {
    if (node.nodeType !== Node.TEXT_NODE || !range.intersectsNode(node) || node.parentElement.closest('.bullet')) {
      continue;
    }
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : node.length;
    if (node.data.slice(from, to).replace(/\u200B/g, '').trim()) {
      texts.push(node);
    }
  }
  return texts;
}

// Each button shows as pressed while all the selected text has its mark.
function markFormatBar() {
  const bar = document.getElementById('format-bar');
  const selection = getSelection();
  if (!bar || !editing.text || selection.rangeCount === 0) {
    return;
  }
  const inside = editing.text.flow.contains(selection.anchorNode);
  const texts = inside ? selectedTexts(selection.getRangeAt(0)) : [];
  for (const [mark] of FORMAT_MARKS) {
    const armed = inside && selection.isCollapsed ? armedMark(selection.anchorNode, mark) : null;
    const pressed = armed ?? (texts.length > 0 && texts.every((node) => marked(node, mark, editing.text.flow)));
    bar.querySelector(`.format-${mark}`).setAttribute('aria-pressed', String(pressed));
  }
}

function marked(node, mark, flow) {
  const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
  const style = getComputedStyle(element);
  if (mark === 'bold') {
    return Number(style.fontWeight) >= 600;
  }
  if (mark === 'italic') {
    return style.fontStyle === 'italic';
  }
  for (let at = element; at && at !== flow.parentElement; at = at.parentElement) {
    if (getComputedStyle(at).textDecorationLine.includes('underline')) {
      return true;
    }
  }
  return false;
}

// Turns the mark off where all the selected text has it, and on otherwise, writing what was typed with it, then
// rewords on with the same text selected.
async function formatText(mark) {
  const editor = editing.text;
  const selection = getSelection();
  if (!editor || editing.busy) {
    return;
  }
  if (!editor.flow.contains(selection.anchorNode) || !editor.flow.contains(selection.focusNode)) {
    notice('Select the text to format first');
    return;
  }
  if (selection.isCollapsed) {
    armCaret(mark);
    return;
  }
  const range = selection.getRangeAt(0);
  const paragraphs = [...editor.flow.querySelectorAll('.paragraph')];
  const ranges = [];
  paragraphs.forEach((paragraph, index) => {
    if (!range.intersectsNode(paragraph)) {
      return;
    }
    const start = paragraph.contains(range.startContainer)
      ? formatOffset(paragraph, range.startContainer, range.startOffset, true) : 0;
    const end = paragraph.contains(range.endContainer)
      ? formatOffset(paragraph, range.endContainer, range.endOffset, false) : paragraphText(paragraph).length;
    if (end > start) {
      ranges.push({ paragraph: index, start, end });
    }
  });
  const texts = selectedTexts(range);
  if (ranges.length === 0) {
    return;
  }
  const on = !texts.every((node) => marked(node, mark, editor.flow));
  const { item } = editor;
  editing.text = null;
  hideFormatBar();
  const edit = { path: item.edit.text.path, source: item.edit.text.source, paragraphs: paragraphTexts(editor.flow),
    fields: fieldNames(editor.flow), formats: [...armedFormats(editor.flow), { mark, on, ranges }] };
  editor.flow.contentEditable = 'false';
  await sendRewording(editor.slide, [edit]);
  const fresh = currentSlide().id === editor.slide &&
    [...slideStage().querySelectorAll('.item')].find((candidate) => {
      const drawn = currentSlide().items[Number(candidate.dataset.index)];
      return drawn.id === item.id && drawn.owner === item.owner;
    });
  if (!fresh || !currentSlide().items[Number(fresh.dataset.index)].edit.text) {
    return;
  }
  const first = ranges[0];
  const last = ranges[ranges.length - 1];
  beginText(fresh, (flow) => {
    const drawn = [...flow.querySelectorAll('.paragraph')];
    if (!drawn[first.paragraph] || !drawn[last.paragraph]) {
      return;
    }
    const restored = document.createRange();
    restored.setStart(...textPoint(drawn[first.paragraph], first.start));
    restored.setEnd(...textPoint(drawn[last.paragraph], last.end));
    getSelection().removeAllRanges();
    getSelection().addRange(restored);
  });
}

// A mark turned on or off at the caret, as Word does with nothing selected, takes in what is typed there next: the
// caret moves into a span drawn with the marks it was armed with, listed in its data-marks, and the text the span
// holds is formatted with them once written.
function armCaret(mark) {
  const selection = getSelection();
  const node = selection.anchorNode;
  if (caretField('inherit') || caretField('false')) {
    notice('Select the field to format it');
    return;
  }
  const holder = (node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement).closest('.armed');
  let span = holder && holder.textContent.replace(/\u200B/g, '') === '' ? holder : null;
  const on = !(armedMark(node, mark) ?? marked(node, mark, editing.text.flow));
  if (!span) {
    span = document.createElement('span');
    span.className = 'armed';
    span.dataset.marks = '{}';
    // The caret has no place in an empty span without something there to hold it.
    span.append('\u200B');
    selection.getRangeAt(0).insertNode(span);
  }
  const marks = { ...JSON.parse(span.dataset.marks), [mark]: on };
  span.dataset.marks = JSON.stringify(marks);
  span.style.fontWeight = marks.bold === undefined ? '' : marks.bold ? 'bold' : 'normal';
  span.style.fontStyle = marks.italic === undefined ? '' : marks.italic ? 'italic' : 'normal';
  // An underline drawn under the text around the span can't be taken off inside it, so turning one off shows on
  // the button, and in the text only once written.
  span.style.textDecorationLine = marks.underline ? 'underline' : '';
  selection.collapse(span.firstChild, span.firstChild.length);
  markFormatBar();
}

// Whether the nearest armed span around a node turns a mark on or off, or null where none sets it.
function armedMark(node, mark) {
  const flow = editing.text.flow;
  for (let at = node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement; at && at !== flow;
    at = at.parentElement) {
    const marks = at.classList.contains('armed') ? JSON.parse(at.dataset.marks) : {};
    if (mark in marks) {
      return marks[mark];
    }
  }
  return null;
}

// Each armed span's marks over the text typed in it, outer spans first, so one armed inside another has the last word.
function armedFormats(flow) {
  const paragraphs = [...flow.querySelectorAll('.paragraph')];
  const formats = [];
  for (const span of flow.querySelectorAll('.armed')) {
    const paragraph = span.closest('.paragraph');
    const start = textOffset(paragraph, span, 0);
    const end = textOffset(paragraph, span, span.childNodes.length);
    if (end <= start) {
      continue;
    }
    for (const [mark, on] of Object.entries(JSON.parse(span.dataset.marks))) {
      formats.push({ mark, on, ranges: [{ paragraph: paragraphs.indexOf(paragraph), start, end }] });
    }
  }
  return formats;
}

// #endregion

// #region Reordering slides

// The entry in presentation.yaml's slides that a sidebar or grid node stands for, or null for the top of the list.
function listEntry(node) {
  if (!node) {
    return null;
  }
  if (node.dataset.pick) {
    return { pick: node.dataset.pick };
  }
  return node.dataset.slide !== undefined ? { slide: node.dataset.slide } : { section: node.dataset.section };
}

function sameEntry(one, other) {
  return (one?.slide ?? null) === (other?.slide ?? null) && (one?.section ?? null) === (other?.section ?? null) &&
    (one?.pick ?? null) === (other?.pick ?? null);
}

// The sidebar and the grid list slides and section names in the order presentation.yaml does.
function listNodes(container) {
  return [...container.querySelectorAll('[data-slide], [data-section]')];
}

function nodeBefore(container, node) {
  const nodes = listNodes(container);
  return nodes[nodes.indexOf(node) - 1] || null;
}

// Showing only the changed slides hides the rest, which still hold their places in the list. A gap between two shown
// nodes puts the slide just before the lower one, or just after the last one at the bottom; `beside` holds the two.
function shownSlot(container, nodes, index) {
  const below = nodes[index];
  const after = below ? nodeBefore(container, below) : nodes[index - 1] || null;
  return { after, beside: [nodes[index - 1], below] };
}

// The sidebar's gap nearest the pointer, and a line across the sidebar where it is.
function sidebarSlot(container, x, y) {
  const nodes = listNodes(container).filter((node) => !node.hidden);
  const bounds = nodes.map((node) => node.getBoundingClientRect());
  const index = bounds.filter((bound) => bound.top + bound.height / 2 < y).length;
  const above = bounds[index - 1];
  const below = bounds[index];
  const at = !above ? below.top - 4 : !below ? above.bottom + 4 : (above.bottom + below.top) / 2;
  const box = container.getBoundingClientRect();
  return { ...shownSlot(container, nodes, index), line: { left: box.left, top: at - 1, width: box.width, height: 2 } };
}

// The strip's gap nearest the pointer, and an upright line across the strip where it is.
function stripSlot(container, x) {
  const nodes = listNodes(container).filter((node) => !node.hidden);
  const bounds = nodes.map((node) => node.getBoundingClientRect());
  const index = bounds.filter((bound) => bound.left + bound.width / 2 < x).length;
  const left = bounds[index - 1];
  const right = bounds[index];
  const at = !left ? right.left - 5 : !right ? left.right + 5 : (left.right + right.left) / 2;
  const box = container.getBoundingClientRect();
  return { ...shownSlot(container, nodes, index), line: { left: at - 1, top: box.top, width: 2, height: box.height } };
}

// The grid's gap nearest the pointer: in the section under it, the row of cells nearest it, and the gap in that row
// nearest it, drawn as an upright line between cells.
function gridSlot(container, x, y) {
  const rows = [...container.querySelectorAll('.grid-slides')];
  const distance = (row) => {
    const header = row.previousElementSibling?.classList.contains('grid-section') ? row.previousElementSibling : null;
    const top = (header || row).getBoundingClientRect().top;
    const bottom = row.getBoundingClientRect().bottom;
    return y < top ? top - y : y > bottom ? y - bottom : 0;
  };
  const row = rows.reduce((best, candidate) => (distance(candidate) < distance(best) ? candidate : best));
  const header = row.previousElementSibling?.classList.contains('grid-section') ? row.previousElementSibling : null;
  const cells = [...row.querySelectorAll('.grid-cell')];
  if (cells.length === 0) {
    const box = (header || row).getBoundingClientRect();
    return { after: header, line: { left: box.left, top: box.bottom + 2, width: 60, height: 2 } };
  }
  // Cells wrap, so the gap is found in the visual line nearest the pointer.
  const lines = [];
  for (const cell of cells) {
    const box = cell.getBoundingClientRect();
    const last = lines[lines.length - 1];
    if (last && Math.abs(last.top - box.top) < 1) {
      last.cells.push({ cell, box });
    } else {
      lines.push({ top: box.top, bottom: box.bottom, cells: [{ cell, box }] });
    }
  }
  const line = lines.reduce((best, candidate) => {
    const gap = (entry) => (y < entry.top ? entry.top - y : y > entry.bottom ? y - entry.bottom : 0);
    return gap(candidate) < gap(best) ? candidate : best;
  });
  const index = line.cells.filter(({ box }) => box.left + box.width / 2 < x).length;
  const before = line.cells[index - 1];
  const next = line.cells[index];
  const at = !before ? next.box.left - 8 : !next ? before.box.right + 8 : (before.box.right + next.box.left) / 2;
  const first = cells.indexOf(line.cells[0].cell) + index;
  return {
    after: first === 0 ? header : cells[first - 1],
    line: { left: at - 1, top: line.top, width: 2, height: line.bottom - line.top }
  };
}

function startReorder(event, surface) {
  const node = event.target.closest(surface.draggable);
  editing.reorderClick = false;
  if (event.button !== 0 || !node || editing.busy || editing.text || state.deck.error) {
    return;
  }
  editing.reorder = {
    surface,
    pointer: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    node,
    started: false,
    to: undefined
  };
}

// A dimmed copy of the slide's picture, held where it was grabbed, follows the pointer.
function dragGhost(reorder) {
  const picture = reorder.node.querySelector(reorder.surface.picture);
  const box = picture.getBoundingClientRect();
  const scale = Math.min(1, 120 / box.width);
  const ghost = picture.cloneNode(true);
  ghost.classList.add('drag-ghost');
  ghost.style.width = `${box.width}px`;
  ghost.style.transform = `scale(${scale})`;
  document.body.append(ghost);
  reorder.grab = { x: (reorder.startX - box.left) * scale, y: (reorder.startY - box.top) * scale };
  return ghost;
}

function moveReorder(event) {
  const reorder = editing.reorder;
  if (!reorder || event.pointerId !== reorder.pointer) {
    return;
  }
  const { container, scroller, slot } = reorder.surface;
  if (!reorder.started) {
    if (Math.hypot(event.clientX - reorder.startX, event.clientY - reorder.startY) < DRAG_PIXELS * 2) {
      return;
    }
    reorder.started = true;
    container.setPointerCapture(event.pointerId);
    reorder.node.classList.add('dragging');
    document.body.classList.add('reordering');
    reorder.ghost = dragGhost(reorder);
    reorder.line = element('div', 'drop-line', document.body);
  }
  reorder.ghost.style.left = `${event.clientX - reorder.grab.x}px`;
  reorder.ghost.style.top = `${event.clientY - reorder.grab.y}px`;
  const edges = scroller.getBoundingClientRect();
  if (event.clientY < edges.top + 32) {
    scroller.scrollTop -= 12;
  } else if (event.clientY > edges.bottom - 32) {
    scroller.scrollTop += 12;
  }
  if (event.clientX < edges.left + 32) {
    scroller.scrollLeft -= 12;
  } else if (event.clientX > edges.right - 32) {
    scroller.scrollLeft += 12;
  }
  const { after, beside, line } = slot(container, event.clientX, event.clientY);
  const to = listEntry(after);
  // Dropped beside itself, the slide stays where it is.
  reorder.to = after === reorder.node || beside?.includes(reorder.node) ||
    sameEntry(to, listEntry(nodeBefore(container, reorder.node))) ? undefined : to;
  reorder.line.hidden = reorder.to === undefined;
  Object.assign(reorder.line.style, {
    left: `${line.left}px`, top: `${line.top}px`, width: `${line.width}px`, height: `${line.height}px`
  });
}

function endReorder(event) {
  const reorder = editing.reorder;
  if (!reorder || event.pointerId !== reorder.pointer) {
    return;
  }
  editing.reorder = null;
  if (!reorder.started) {
    return;
  }
  editing.reorderClick = true;
  reorder.node.classList.remove('dragging');
  document.body.classList.remove('reordering');
  reorder.ghost.remove();
  reorder.line.remove();
  if (event.type === 'pointerup' && reorder.to !== undefined) {
    const from = listEntry(nodeBefore(reorder.surface.container, reorder.node));
    sendMove({ slide: reorder.node.dataset.slide, pick: reorder.node.dataset.pick || null, from, to: reorder.to });
  } else {
    afterEditing();
  }
}

// Drag and drop on the sidebar or the grid: the nodes that drag, the picture of the slide the ghost copies, and how
// the gap under the pointer is found.
function installReordering(container, { draggable, picture, scroller, slot }) {
  const surface = { container, draggable, picture, scroller, slot };
  container.addEventListener('pointerdown', (event) => startReorder(event, surface));
  container.addEventListener('pointermove', moveReorder);
  container.addEventListener('pointerup', endReorder);
  container.addEventListener('pointercancel', endReorder);
  container.addEventListener('dragstart', (event) => event.preventDefault());
  // A drag ends in a click, which mustn't show the slide it was released over.
  container.addEventListener('click', (event) => {
    if (editing.reorderClick) {
      editing.reorderClick = false;
      event.stopPropagation();
    }
  }, true);
}

// #endregion

function installEditing(frame, view) {
  view.addEventListener('pointerdown', startGesture);
  view.addEventListener('pointermove', moveGesture);
  view.addEventListener('pointerup', endGesture);
  view.addEventListener('pointercancel', endGesture);
  frame.addEventListener('dblclick', startText);
  document.addEventListener('selectionchange', markFormatBar);
  // Firefox drags a picture as an image to drop elsewhere, which cancels the pointer's events.
  frame.addEventListener('dragstart', (event) => event.preventDefault());
}

if (typeof module !== 'undefined') {
  module.exports = { snapTargets, moveBox, resizeBox, movePoint, moveLine, moveGroup, boxPicks, valueEdits };
}
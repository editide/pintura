const assert = require('node:assert/strict');
const path = require('node:path');
const test = require('node:test');

const { countLines, overflow, fitted, shadowFilter, runt, shortLastLine, widened, ruleRuns } = require(path.join(__dirname, '..', 'Pintura', 'wwwroot', 'render.js'));
const { inkMargins, parseColor } = require(path.join(__dirname, '..', 'Pintura', 'wwwroot', 'measure.js'));

test('runs side by side on one line count once', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 19 }, { top: 0, bottom: 19 }, { top: 0, bottom: 19 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 1);
});

test('a wrapped paragraph counts a line per band of rectangles', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 19 }, { top: 19.2, bottom: 38.2 }, { top: 38.4, bottom: 57.4 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 3);
});

test('a small run beside a large one shares its line', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 46 }, { top: 26, bottom: 40 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 1);
});

test('tight line spacing overlaps neighbouring lines without merging them', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 19 }, { top: 15.4, bottom: 34.4 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 2);
});

test('text continuing at the top of the next column starts a new line', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 19 }, { top: 19, bottom: 38 }, { top: 0, bottom: 19 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 3);
});

test('empty rectangles are ignored', () => {
  // Arrange
  const rects = [{ top: 0, bottom: 19 }, { top: 40, bottom: 40 }];

  // Act
  const lines = countLines(rects);

  // Assert
  assert.equal(lines, 1);
});

test('unfitted text reaching into the insets stays inside its frame', () => {
  // Arrange
  const frame = { top: 0, bottom: 14.4 };
  const content = { top: 3.6, bottom: 10.8 };
  const text = { top: 1.2, bottom: 13.2 };

  // Act
  const past = overflow('none', text, frame, content);

  // Assert
  assert.equal(past, 0);
});

test('unfitted text centred in a short frame runs past it on both sides by half', () => {
  // Arrange
  const frame = { top: 0, bottom: 10 };
  const content = { top: 2, bottom: 8 };
  const text = { top: -3, bottom: 13 };

  // Act
  const past = overflow('none', text, frame, content);

  // Assert
  assert.equal(past, 3);
});

test('unfitted text anchored at the top runs past the bottom of its frame', () => {
  // Arrange
  const frame = { top: 0, bottom: 40 };
  const content = { top: 3.6, bottom: 36.4 };
  const text = { top: 3.6, bottom: 62.8 };

  // Act
  const past = overflow('none', text, frame, content);

  // Assert
  assert.equal(past, 22.8);
});

test('shrunk text must fit inside the insets, as PowerPoint shrinks it to', () => {
  // Arrange
  const frame = { top: 0, bottom: 14.4 };
  const content = { top: 3.6, bottom: 10.8 };
  const text = { top: 1.2, bottom: 13.2 };

  // Act
  const past = overflow('shrink', text, frame, content);

  // Assert
  assert.equal(past, 4.8);
});

test('text that grows its shape never overflows', () => {
  // Arrange
  const frame = { top: 0, bottom: 10 };
  const content = { top: 2, bottom: 8 };
  const text = { top: 2, bottom: 30 };

  // Act
  const past = overflow('grow', text, frame, content);

  // Assert
  assert.equal(past, 0);
});

test('an unwrapped box grows from the side its text aligns to, or about its centre', () => {
  // Act
  const left = widened('left', 100, 50, 80);
  const centred = widened('center', 100, 50, 80);
  const right = widened('right', 100, 50, 80);
  const narrowed = widened('right', 100, 50, 30);

  // Assert
  assert.equal(left, 100);
  assert.equal(centred, 85);
  assert.equal(right, 70);
  assert.equal(narrowed, 120);
});

test('a contained picture is outlined where it is drawn, and a covered or stretched one at its frame', () => {
  // Act
  const contained = fitted('contain', 200, 100, [400, 400]);
  const covered = fitted('cover', 200, 100, [400, 400]);
  const stretched = fitted('stretch', 200, 100, [400, 400]);

  // Assert
  assert.deepEqual(contained, [50, 0, 100, 100]);
  assert.deepEqual(covered, [0, 0, 200, 100]);
  assert.deepEqual(stretched, [0, 0, 200, 100]);
});


test('a shadow falls toward its angle on the slide, however its item is rotated', () => {
  // Arrange
  const shadow = { color: '#1B1B1B', opacity: 40, blur: 4, distance: 3, angle: 90 };

  // Act
  const upright = shadowFilter(shadow);
  const rotated = shadowFilter(shadow, 90);

  // Assert
  assert.equal(upright, 'drop-shadow(0px 3px 4px rgba(27, 27, 27, 0.4))');
  assert.equal(rotated, 'drop-shadow(3px 0px 4px rgba(27, 27, 27, 0.4))');
});

// An RGBA image of the given size, opaque inside [left, top, right, bottom) and transparent around it.
function image(width, height, [left, top, right, bottom]) {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let y = top; y < bottom; y++) {
    for (let x = left; x < right; x++) {
      data[(y * width + x) * 4 + 3] = 255;
    }
  }
  return data;
}

test("an image's transparent margins are fractions of its width and height", () => {
  // Arrange
  const data = image(100, 40, [4, 8, 96, 30]);

  // Act
  const margins = inkMargins(data, 100, 40);

  // Assert
  assert.deepEqual(margins, [0.04, 0.2, 0.04, 0.25]);
});

test("faint antialiasing at an image's edge is not ink", () => {
  // Arrange
  const data = image(10, 10, [2, 2, 8, 8]);
  data[3] = 4;

  // Act
  const margins = inkMargins(data, 10, 10);

  // Assert
  assert.deepEqual(margins, [0.2, 0.2, 0.2, 0.2]);
});

test('a blank image has no margins to report', () => {
  // Arrange
  const data = new Uint8ClampedArray(10 * 10 * 4);

  // Act
  const margins = inkMargins(data, 10, 10);

  // Assert
  assert.equal(margins, null);
});

// Whether two characters share a line, for a paragraph wrapped once, at start.
const sameLineFrom = (start) => (first, second) => (first >= start) === (second >= start);

test('a wrapped paragraph ending on two words starts its last line at the first of them', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe';
  const start = text.indexOf('by');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, start);
});

test('a last line of three words is not short', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe';
  const start = text.indexOf('led');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, null);
});

test('a last line of two words is not short where one word is the most allowed', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe';
  const start = text.indexOf('by');

  // Act
  const line = shortLastLine(text, sameLineFrom(start), 1);

  // Assert
  assert.equal(line, null);
});

test('a cell wrapping onto one word starts its last line at it', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe';
  const start = text.indexOf('Europe');

  // Act
  const line = shortLastLine(text, sameLineFrom(start), 1);

  // Assert
  assert.equal(line, start);
});

test('a paragraph on one line has no short last line', () => {
  // Arrange
  const text = 'Revenue grew';

  // Act
  const line = shortLastLine(text, () => true);

  // Assert
  assert.equal(line, null);
});

test('a line break the writer typed is not a wrap', () => {
  // Arrange
  const text = 'Revenue grew in every region\nEurope';
  const start = text.indexOf('Europe');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, null);
});

test('a word wrapped at its hyphen leaves its last part as the last line', () => {
  // Arrange
  const text = 'Margins improved year-over-year';
  const start = text.lastIndexOf('year');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, start);
});

test('spaces trailing a paragraph are not a word', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe  ';
  const start = text.indexOf('Europe');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, start);
});

test('a label wrapped a word to a line has no short last line', () => {
  // Arrange
  const text = 'Equipment purchases';
  const start = text.indexOf('purchases');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, null);
});

test('a last line holding as many words as the line above it is not short', () => {
  // Arrange
  const text = 'Operating cash flow';
  const start = text.indexOf('cash');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, null);
});

test('a word wrapped at its hyphen counts as one word on its line', () => {
  // Arrange
  const text = 'Margins improved in every region by year-over-year';
  const start = text.indexOf('by');

  // Act
  const line = shortLastLine(text, sameLineFrom(start));

  // Assert
  assert.equal(line, start);
});

test('a long word filling a narrow card is not a short last line', () => {
  // Arrange
  const text = 'Verifica la publicación';
  const start = text.indexOf('publicación');

  // Act
  const line = shortLastLine(text, sameLineFrom(start), 2, () => 54, 63);

  // Assert
  assert.equal(line, null);
});

test('a last line filling at least 40% of its available width is not short', () => {
  // Arrange
  const text = 'Revenue grew in every region, led by Europe';
  const start = text.indexOf('by');

  // Act
  const atLimit = shortLastLine(text, sameLineFrom(start), 2, () => 40, 100);
  const underLimit = shortLastLine(text, sameLineFrom(start), 2, () => 39, 100);

  // Assert
  assert.equal(atLimit, null);
  assert.equal(underLimit, start);
});

test('a wide prose box ending on a short last line still flags it', () => {
  // Arrange
  const text = 'CoreWeave must build data centers before earning revenue.';
  const start = text.indexOf('earning');

  // Act
  const line = shortLastLine(text, sameLineFrom(start), 2, () => 88, 274);

  // Assert
  assert.equal(line, start);
});

test('runt measures a wrapped trailing emoji using UTF-16 DOM offsets', () => {
  // Arrange
  const text = 'one two 🚀';
  const wrapAt = text.indexOf('🚀');
  const textNode = { nodeType: 3, nodeName: '#text', data: text };
  const paragraph = { clientWidth: 200, dataset: { paragraph: '0' } };
  const saved = {
    document: globalThis.document,
    Node: globalThis.Node,
    NodeFilter: globalThis.NodeFilter,
    getComputedStyle: globalThis.getComputedStyle
  };
  let startOffset = 0;
  let endOffset = 0;
  globalThis.Node = { TEXT_NODE: 3 };
  globalThis.NodeFilter = { SHOW_TEXT: 4, SHOW_ELEMENT: 1, FILTER_ACCEPT: 1, FILTER_REJECT: 2 };
  globalThis.getComputedStyle = () => ({ paddingLeft: '0', paddingRight: '0' });
  globalThis.document = {
    createTreeWalker: () => {
      let done = false;
      return {
        nextNode: () => {
          if (done) {
            return null;
          }
          done = true;
          return textNode;
        }
      };
    },
    createRange: () => ({
      setStart: (node, offset) => {
        assert.equal(node, textNode);
        assert.ok(offset >= 0 && offset <= text.length);
        startOffset = offset;
      },
      setEnd: (node, offset) => {
        assert.equal(node, textNode);
        assert.ok(offset >= startOffset && offset <= text.length);
        endOffset = offset;
      },
      getBoundingClientRect: () => {
        const line = startOffset >= wrapAt ? 1 : 0;
        return { top: line * 20, bottom: line * 20 + 18, height: 18, width: (endOffset - startOffset) * 8 };
      }
    })
  };

  try {
    // Act
    const result = runt(paragraph, 2, 1);

    // Assert
    assert.deepEqual(result, { paragraph: 0, text: '🚀' });
  } finally {
    Object.assign(globalThis, saved);
  }
});

test('a computed color parses to its channels and alpha, and a gradient to nothing', () => {
  assert.deepEqual(parseColor('rgb(32, 179, 216)'), [32, 179, 216, 1]);
  assert.deepEqual(parseColor('rgba(0, 0, 0, 0)'), [0, 0, 0, 0]);
  assert.deepEqual(parseColor('rgb(255 255 255 / 50%)'), [255, 255, 255, 0.5]);
  assert.equal(parseColor('url("#fade")'), null);
});
const dotted = { color: '#000000', width: 1, dash: 'dot' };
const dashed = { color: '#000000', width: 1, dash: 'dash' };

test('edges meeting in one stroke along one rule run as one line', () => {
  // Arrange
  const edges = [
    { axis: 'h', at: 20, from: 100, to: 250, stroke: dotted },
    { axis: 'h', at: 20, from: 0, to: 100, stroke: dotted },
    { axis: 'h', at: 20, from: 100, to: 250, stroke: dotted }
  ];

  // Act
  const runs = ruleRuns(edges);

  // Assert
  assert.deepEqual(runs, [{ axis: 'h', at: 20, from: 0, to: 250, stroke: dotted }]);
});

test('a gap, another stroke, or another rule starts a run of its own', () => {
  // Arrange
  const edges = [
    { axis: 'h', at: 20, from: 0, to: 100, stroke: dotted },
    { axis: 'h', at: 20, from: 150, to: 250, stroke: dotted },
    { axis: 'h', at: 20, from: 250, to: 300, stroke: dashed },
    { axis: 'v', at: 100, from: 0, to: 20, stroke: dotted }
  ];

  // Act
  const runs = ruleRuns(edges);

  // Assert
  assert.equal(runs.length, 4);
});

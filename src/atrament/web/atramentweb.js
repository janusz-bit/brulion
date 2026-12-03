// The page's half of Atrament's browser platform (src/atrament/web/webplatform.cpp; docs/ATRAMENT.md
// "M4, the browser"), an Emscripten --js-library. The page has a <canvas id="atrament"> filling it;
// this adds a hidden <textarea> that takes the keyboard (an input method composes in it, a phone
// shows its keyboard for it), hands the DOM's events to the C++ side as numbers and UTF-16 strings,
// and shows the frames the CPU renderer drew with putImageData.
//
// The textarea mirrors the focused field's text around the caret (WebInput::mirror: what Gboard
// reads for autocorrect and suggestions), with a sentinel space at the field's start so a Backspace
// there is an edit too; its edits go back as the field's ranges (WebInput::mirrorEdited).
addToLibrary({
  $AtramentWeb: {
    canvas: null,
    area: null,
    ctx: null,
    framePending: false,
    clipboard: '',
    touchId: null,
    // For tests and measurements (tests/atrament/web/atrament-web.mjs): frames shown, when the first
    // was, how long each took (the elements, layout, scene, CPU raster and putImageData; ms).
    frames: 0,
    firstFrameAt: null,
    scale: null, // device px per CSS px of the canvas (its ResizeObserver), null: devicePixelRatio
    frameTimes: [],

    mods(e) {
      return (e.ctrlKey ? 1 : 0) | (e.altKey ? 2 : 0) | (e.shiftKey ? 4 : 0) | (e.metaKey ? 8 : 0) |
          (e.getModifierState && e.getModifierState('AltGraph') ? 16 : 0);
    },
    // Calls f(pointer, length) with `s` as UTF-16 in the module's memory.
    withString(s, f) {
      const bytes = s.length * 2 + 2;
      const p = _malloc(bytes);
      stringToUTF16(s, p, bytes);
      try {
        return f(p, s.length);
      } finally {
        _free(p);
      }
    },
    // Calls f(pointer) with `s` as UTF-8 (null-terminated) in the module's memory.
    withUtf8(s, f) {
      const bytes = lengthBytesUTF8(s) + 1;
      const p = _malloc(bytes);
      stringToUTF8(s, p, bytes);
      try {
        return f(p);
      } finally {
        _free(p);
      }
    },
    // A file's name as a path part: no separators, no newlines, never "." or "..".
    safeName(name) {
      const s = name.replace(/[\/\n\r\0]/g, '_');
      return s === '.' || s === '..' || !s ? '_' : s;
    },
    // Files written into the module's file system under `root` (folders kept: a picked folder's
    // relative paths); their paths.
    async writeFiles(root, files) {
      const paths = [];
      for (const file of files) {
        const parts = (file.webkitRelativePath || file.name).split('/').map(AtramentWeb.safeName);
        const path = `${root}/${parts.join('/')}`;
        FS.mkdirTree(path.slice(0, path.lastIndexOf('/')));
        FS.writeFile(path, new Uint8Array(await file.arrayBuffer()));
        paths.push(path);
      }
      return paths;
    },
    drops: 0,
    // A drag's answer (DropAction's bits) as the DragEvent's dropEffect.
    effects: { 1: 'copy', 2: 'move', 4: 'link' },
    at(e) {
      const r = AtramentWeb.canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    },
    // The system's look and motion as the page's media queries say (webinput.h AppearanceBit).
    queries: [['(prefers-color-scheme: dark)', 1], ['(prefers-reduced-motion: reduce)', 2],
      ['(prefers-contrast: more)', 4], ['(forced-colors: active)', 4]],
    appearance() {
      return AtramentWeb.queries.reduce((bits, [q, bit]) => (matchMedia(q).matches ? bits | bit : bits), 0);
    },
    // A picker for the tests (atrament_web_pick_for_test): its answer lands in testPicked.
    pickForTest(kind, mime) {
      AtramentWeb.testPicked = null;
      return AtramentWeb.withString(mime || '', (p, n) => _atrament_web_pick_for_test(kind, p, n));
    },
    // decodeImageAsync for the tests: its answer lands in testDecoded.
    decodeForTest(bytes, maxSide) {
      const W = AtramentWeb;
      W.testDecoded = null;
      const p = _malloc(bytes.length);
      HEAPU8.set(bytes, p);
      try {
        _atrament_web_decode_for_test(p, bytes.length, maxSide);
      } finally {
        _free(p);
      }
    },
    // A file of the module's file system as text (tests).
    readFile(path) {
      return FS.readFile(path, { encoding: 'utf8' });
    },
    // The module's linear memory (measurements).
    memoryBytes() {
      return HEAPU8.length;
    },
    // The focused field's text (tests), or null when no element takes text.
    focusedText() {
      const cap = 1 << 16, p = _malloc(cap * 2);
      try {
        const n = _atrament_web_focused_text(p, cap);
        return n < 0 ? null : UTF16ToString(p, n * 2);
      } finally {
        _free(p);
      }
    },
    // The field's mirror as last given (atrament_web_mirror) or edited here.
    mirror: { base: 0, text: '' },
    composing: false,
    composition: '',
    // The textarea changed: the field follows (its mirror then comes back, set where it differs).
    mirrorEdited(composing) {
      const W = AtramentWeb, a = W.area;
      const after = a.value;
      W.withString(W.mirror.text, (bp, bn) => W.withString(after, (ap, an) => W.withString(W.composition,
          (cp, cn) => _atrament_web_mirror_edited(bp, bn, W.mirror.base, ap, an, a.selectionStart, a.selectionEnd,
              composing ? 1 : 0, cp, cn))));
      W.mirror.text = after;
    },
    text(kind, s) {
      return AtramentWeb.withString(s || '', (p, n) => _atrament_web_text(kind, p, n));
    },
    key(down, e) {
      return AtramentWeb.withString(e.key || '', (kp, kn) => AtramentWeb.withString(e.code || '',
          (cp, cn) => _atrament_web_key(down, kp, kn, cp, cn, AtramentWeb.mods(e), e.repeat ? 1 : 0)));
    },
    keydown(e) {
      if (e.isComposing || e.keyCode === 229)
        return; // the input method's: composition and `input` events follow
      const shortcut = (e.ctrlKey || e.metaKey) && !e.altKey;
      if (shortcut && e.code === 'KeyV')
        return; // the `paste` event brings the text, then ctrl-v
      const handled = AtramentWeb.key(1, e);
      if (shortcut && (e.code === 'KeyC' || e.code === 'KeyX'))
        return; // the `copy` / `cut` event takes what the app copied
      const types = [...(e.key || '')].length === 1 && !e.ctrlKey && !e.metaKey;
      if (handled || types)
        e.preventDefault();
    },
    // --- accessibility: the hidden DOM (src/atrament/web/webaccessibility.h)
    a11y: null,
    a11yNodes: new Map(),
    // One snapshot row: [id, parent, role, flags, x, y, w, h, level, now, min, max, name, value].
    a11yRows(text) {
      const unescape = (f) => f.replace(/\\([tn\\])/g, (_, c) => (c === 't' ? '\t' : c === 'n' ? '\n' : '\\'));
      return text.split('\n').filter((l) => l).map((l) => l.split('\t').map(unescape));
    },
    a11yAction(id, action) {
      return AtramentWeb.withString(id, (p, n) => _atrament_web_a11y_action(p, n, action));
    },
    a11yElement(id) {
      const W = AtramentWeb;
      let el = W.a11yNodes.get(id);
      if (!el) {
        el = document.createElement('div');
        el.id = `atrament-node-${id}`;
        el.style.cssText = 'position:absolute;margin:0;padding:0;overflow:hidden;color:transparent;' +
            'font-size:1px;white-space:pre;pointer-events:none;';
        // A screen reader's activation and its focus come back as Atrament's actions.
        el.addEventListener('click', (e) => {
          e.preventDefault();
          W.a11yAction(id, 0);
        });
        el.addEventListener('focus', () => W.a11yAction(id, 1));
        W.a11yNodes.set(id, el);
      }
      return el;
    },
    a11ySet(el, name, value) {
      if (value === null || value === undefined || value === '')
        el.removeAttribute(name);
      else if (el.getAttribute(name) !== String(value))
        el.setAttribute(name, value);
    },
    // `origin`: the window position of the element it is placed in (an absolute box is placed
    // within its parent's).
    a11yApply(el, row, origin) {
      const W = AtramentWeb;
      const [, , role, flags, x, y, w, h, level, now, min, max, name, value] = row;
      const has = (f) => flags.includes(f);
      el.atX = Number(x);
      el.atY = Number(y);
      el.style.left = `${el.atX - origin[0]}px`;
      el.style.top = `${el.atY - origin[1]}px`;
      el.style.width = `${w}px`;
      el.style.height = `${h}px`;
      W.a11ySet(el, 'role', role);
      // Static text is its text; any other node is named by its label (and its value, a field's text).
      if (!role) {
        if (el.textContent !== name)
          el.textContent = name;
      } else {
        W.a11ySet(el, 'aria-label', name);
      }
      W.a11ySet(el, 'aria-level', level !== '0' ? level : null);
      W.a11ySet(el, 'aria-checked', has('c') ? (has('m') ? 'mixed' : has('C') ? 'true' : 'false') : null);
      W.a11ySet(el, 'aria-selected', has('s') ? (has('S') ? 'true' : 'false') : null);
      W.a11ySet(el, 'aria-disabled', has('d') ? 'true' : null);
      W.a11ySet(el, 'aria-expanded', has('e') ? (has('E') ? 'true' : 'false') : null);
      W.a11ySet(el, 'aria-multiline', has('M') ? 'true' : null);
      W.a11ySet(el, 'aria-readonly', role === 'textbox' && !has('t') ? 'true' : null);
      W.a11ySet(el, 'aria-valuenow', has('r') ? now : null);
      W.a11ySet(el, 'aria-valuemin', has('r') ? min : null);
      W.a11ySet(el, 'aria-valuemax', has('r') ? max : null);
      W.a11ySet(el, 'aria-valuetext', role === 'textbox' ? null : value || null);
      W.a11ySet(el, 'data-value', role === 'textbox' ? value : null);
      W.a11ySet(el, 'tabindex', has('f') ? '-1' : null);
    },
    a11yUpdate(text) {
      const W = AtramentWeb;
      const rows = W.a11yRows(text);
      const seen = new Set();
      const placed = new Map(); // a parent element → how many of its children are in place
      let focused = null;
      for (const row of rows) {
        const [id, parent] = row;
        seen.add(id);
        const el = W.a11yElement(id);
        // In tree order under its parent (moved only when it is not where it belongs, so a
        // screen reader sees no change for a frame that changed nothing).
        const box = (parent && W.a11yNodes.get(parent)) || W.a11y;
        W.a11yApply(el, row, box === W.a11y ? [0, 0] : [box.atX, box.atY]);
        const i = placed.get(box) || 0;
        placed.set(box, i + 1);
        const at = [...box.childNodes].filter((c) => c.nodeType === 1)[i] || null;
        if (at !== el)
          box.insertBefore(el, at);
        if (row[3].includes('F'))
          focused = el;
      }
      for (const [id, el] of W.a11yNodes)
        if (!seen.has(id)) {
          el.remove();
          W.a11yNodes.delete(id);
        }
      // The focused node: the canvas's (and the textarea's) active descendant, the field's name
      // on the textarea that takes its text.
      W.a11ySet(W.canvas, 'aria-activedescendant', focused ? focused.id : null);
      W.a11ySet(W.area, 'aria-label', focused ? focused.getAttribute('aria-label') : null);
    },

    listen() {
      const W = AtramentWeb, c = W.canvas, a = W.area;
      const passive = { passive: false };
      c.addEventListener('mousedown', (e) => {
        const [x, y] = W.at(e);
        e.preventDefault(); // (the textarea or the canvas keeps the keyboard)
        if (document.activeElement !== a)
          c.focus({ preventScroll: true });
        _atrament_web_pointer(0, 0, x, y, e.button, e.detail, W.mods(e), e.timeStamp);
      });
      window.addEventListener('mouseup', (e) => {
        const [x, y] = W.at(e);
        _atrament_web_pointer(0, 1, x, y, e.button, e.detail, W.mods(e), e.timeStamp);
      });
      window.addEventListener('mousemove', (e) => {
        const [x, y] = W.at(e);
        _atrament_web_pointer(0, 2, x, y, 0, 0, W.mods(e), e.timeStamp);
      });
      c.addEventListener('mouseleave', (e) => {
        const [x, y] = W.at(e);
        _atrament_web_pointer(0, 3, x, y, 0, 0, W.mods(e), e.timeStamp);
      });
      c.addEventListener('contextmenu', (e) => e.preventDefault());
      // Drag and drop onto the canvas (WebInput's drag*): the offer's types and allowed effects in,
      // the action Atrament's element takes out as the dropEffect (none: the browser's default
      // stays — no drop here). At the drop its texts, then its files written under /dropped/<n>/
      // (as a picker's), their paths.
      const drag = (kind) => (e) => {
        const [x, y] = W.at(e);
        const dt = e.dataTransfer;
        const action = W.withUtf8([...dt.types].join('\n'), (types) =>
          W.withUtf8(dt.effectAllowed || 'uninitialized', (allowed) => _atrament_web_drag(kind, x, y, types, allowed)));
        dt.dropEffect = W.effects[action] || 'none';
        if (action)
          e.preventDefault();
      };
      c.addEventListener('dragenter', drag(0));
      c.addEventListener('dragover', drag(1));
      c.addEventListener('dragleave', () => _atrament_web_drag_leave());
      c.addEventListener('drop', async (e) => {
        e.preventDefault();
        const [x, y] = W.at(e);
        const dt = e.dataTransfer;
        // (The data is readable only now, before the files are read.)
        for (const type of dt.types)
          if (type !== 'Files')
            W.withUtf8(type, (mime) => W.withString(dt.getData(type), (p, n) => _atrament_web_drop_text(mime, p, n)));
        const paths = await W.writeFiles(`/dropped/${++W.drops}`, [...dt.files]);
        W.withUtf8(paths.join('\n'), (p) => _atrament_web_drop(x, y, p));
      });
      c.addEventListener('wheel', (e) => {
        const [x, y] = W.at(e);
        const handled = _atrament_web_wheel(x, y, e.deltaX, e.deltaY, e.deltaMode, W.mods(e));
        if (handled)
          e.preventDefault(); // (a pinch: not the page's zoom)
        if (handled === 2) {
          clearTimeout(W.pinchTimer);
          W.pinchTimer = setTimeout(() => _atrament_web_pinch_end(), 150);
        }
      }, passive);
      const touch = (action) => (e) => {
        e.preventDefault(); // no mouse events after it, no scrolling of the page
        // Two fingers: a pinch until they are lifted (the first finger's touch cancelled).
        if (e.touches.length >= 2 && action <= 1) {
          const [a, b] = [W.at(e.touches[0]), W.at(e.touches[1])];
          W.pinching = true;
          W.touchId = null;
          _atrament_web_fingers(a[0], a[1], b[0], b[1], e.timeStamp);
          return;
        }
        if (W.pinching) {
          if (e.touches.length < 2) {
            _atrament_web_fingers_up();
            W.pinching = e.touches.length > 0; // (until every finger is up: no stray drag)
          }
          return;
        }
        const t = [...e.changedTouches].find((t) => action === 0 ? W.touchId === null : t.identifier === W.touchId);
        if (!t)
          return;
        W.touchId = action === 0 ? t.identifier : action >= 2 ? null : W.touchId;
        const [x, y] = W.at(t);
        _atrament_web_pointer(1, action, x, y, 0, 0, 0, e.timeStamp);
      };
      c.addEventListener('touchstart', touch(0), passive);
      c.addEventListener('touchmove', touch(1), passive);
      c.addEventListener('touchend', touch(2), passive);
      c.addEventListener('touchcancel', touch(3), passive);
      for (const el of [a, c]) {
        el.addEventListener('keydown', (e) => W.keydown(e));
        el.addEventListener('keyup', (e) => {
          if (!e.isComposing && e.keyCode !== 229)
            W.key(0, e);
        });
        el.addEventListener('focus', () => _atrament_web_focus(1));
        el.addEventListener('blur', () => _atrament_web_focus(0));
      }
      a.addEventListener('compositionstart', () => {
        W.composing = true;
        W.composition = '';
      });
      a.addEventListener('compositionupdate', (e) => {
        W.composition = e.data || '';
      });
      a.addEventListener('compositionend', (e) => {
        W.composing = false;
        W.composition = '';
        W.text(2, e.data); // committed where it was composed
        W.mirror.text = a.value;
      });
      a.addEventListener('input', (e) => {
        if (e.inputType === 'insertLineBreak' || e.inputType === 'insertParagraph') {
          W.text(4, ''); // Enter: the field's own (a line, or a submit)
          return;
        }
        if (!W.composing && /Composition/.test(e.inputType || ''))
          return; // (the composition's commit: compositionend did it)
        W.mirrorEdited(W.composing || e.isComposing);
      });
      const copy = (e) => {
        e.clipboardData.setData('text/plain', W.clipboard);
        e.preventDefault();
      };
      a.addEventListener('copy', copy);
      a.addEventListener('cut', copy);
      a.addEventListener('paste', (e) => {
        e.preventDefault();
        W.text(5, e.clipboardData.getData('text/plain'));
      });
      document.addEventListener('copy', (e) => {
        if (document.activeElement === c)
          copy(e);
      });
      document.addEventListener('paste', (e) => {
        if (document.activeElement === c) {
          e.preventDefault();
          W.text(5, e.clipboardData.getData('text/plain'));
        }
      });
      for (const [q] of W.queries)
        matchMedia(q).addEventListener('change', () => _atrament_web_appearance_changed());
      // The canvas's size in device pixels: its CSS size or the device pixel ratio changed (a
      // resize, zoom, another screen) — one observer for both.
      // Its scale is what the observer says: device pixels over CSS pixels (CSS zoom included);
      // a browser without the device-pixel box (Safari) observes the CSS box, the scale then
      // devicePixelRatio (and a change of it alone unseen there).
      const observer = new ResizeObserver((entries) => {
        const e = entries[entries.length - 1];
        const device = e.devicePixelContentBoxSize && e.devicePixelContentBoxSize[0];
        const css = e.contentBoxSize && e.contentBoxSize[0];
        W.scale = device && css && css.inlineSize > 0 ? device.inlineSize / css.inlineSize : null;
        _atrament_web_resized();
      });
      try {
        observer.observe(c, { box: 'device-pixel-content-box' });
      } catch {
        observer.observe(c);
      }
    },
  },

  atrament_web_attach__deps: ['$AtramentWeb', '$stringToUTF16', '$UTF16ToString', '$FS', '$stringToUTF8',
    '$lengthBytesUTF8', 'malloc', 'free'],
  atrament_web_attach: function () {
    const W = AtramentWeb;
    W.canvas = document.getElementById('atrament');
    W.canvas.tabIndex = 0;
    const a = document.createElement('textarea');
    a.setAttribute('autocapitalize', 'sentences');
    a.setAttribute('autocomplete', 'off'); // (no password manager over a note's field)
    a.setAttribute('translate', 'no');
    a.setAttribute('aria-hidden', 'true');
    a.tabIndex = -1;
    a.style.cssText = 'position:fixed;left:0;top:0;width:1px;height:1em;padding:0;border:0;margin:0;' +
        'opacity:0;resize:none;overflow:hidden;font-size:16px;caret-color:transparent;pointer-events:none;';
    document.body.appendChild(a);
    W.area = a;
    W.listen();
    window.atramentWeb = W; // (tests and measurements)
  },

  atrament_web_a11y_offer: function () {
    const W = AtramentWeb;
    if (W.a11y)
      return;
    W.a11y = document.createElement('div');
    W.a11y.id = 'atrament-a11y';
    // The nodes' names are the canvas's text: a page translator must not change them alone.
    W.a11y.setAttribute('translate', 'no');
    W.a11y.style.cssText = 'position:fixed;left:0;top:0;width:0;height:0;overflow:visible;pointer-events:none;';
    // Keys pressed while a screen reader's focus is on a node go to Atrament, as from the canvas.
    W.a11y.addEventListener('keydown', (e) => W.keydown(e));
    W.a11y.addEventListener('keyup', (e) => {
      if (!e.isComposing && e.keyCode !== 229)
        W.key(0, e);
    });
    document.body.appendChild(W.a11y);
    // The enable button: out of sight until the keyboard reaches it (a skip link's pattern).
    const style = document.createElement('style');
    style.textContent = '#atrament-a11y-enable:not(:focus-visible){position:fixed;left:-10000px;top:0;' +
        'width:1px;height:1px;overflow:hidden}#atrament-a11y-enable:focus-visible{position:fixed;left:8px;top:8px;' +
        'z-index:1;padding:8px 12px;font:inherit;background:Canvas;color:CanvasText;outline:2px solid Highlight;' +
        'outline-offset:2px}';
    document.head.appendChild(style);
    // The page's own button (its language), else one of ours: visually hidden, the first thing a
    // screen reader finds; activating it turns the tree on.
    let button = document.getElementById('atrament-a11y-enable');
    if (!button) {
      button = document.createElement('button');
      button.id = 'atrament-a11y-enable';
      button.textContent = 'Enable accessibility';
      document.body.insertBefore(button, document.body.firstChild);
    }
    button.addEventListener('click', () => {
      _atrament_web_a11y_enable(1);
      button.remove();
      _atrament_web_frame();
    }, { once: true });
  },

  atrament_web_a11y_update__deps: ['$UTF16ToString'],
  atrament_web_a11y_update: function (text, length) {
    AtramentWeb.a11yUpdate(UTF16ToString(text, length * 2));
  },

  atrament_web_appearance: () => AtramentWeb.appearance(),

  // A file input for WebPlatform::pickFiles: the chosen files written under /picked/<id>/ (their
  // folders kept for a folder's), their paths back to atrament_web_picked; nothing chosen
  // (cancelled): an empty answer.
  atrament_web_pick__deps: ['$AtramentWeb', '$UTF16ToString', '$FS', '$stringToUTF8', '$lengthBytesUTF8', 'malloc',
    'free'],
  atrament_web_pick: function (id, accept, acceptLength, multiple, directory) {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = UTF16ToString(accept, acceptLength * 2);
    input.multiple = !!multiple;
    input.webkitdirectory = !!directory;
    input.style.display = 'none';
    document.body.appendChild(input);
    const answer = (paths) => {
      input.remove();
      const text = paths.join('\n');
      const bytes = lengthBytesUTF8(text) + 1;
      const p = _malloc(bytes);
      stringToUTF8(text, p, bytes);
      try {
        _atrament_web_picked(id, p);
      } finally {
        _free(p);
      }
    };
    input.addEventListener('change', async () => answer(await AtramentWeb.writeFiles(`/picked/${id}`, input.files)),
      { once: true });
    input.addEventListener('cancel', () => answer([]), { once: true });
    input.click();
  },

  // WebPlatform::decodeImageAsync: the bytes copied out at once (the caller's for the call only),
  // decoded by createImageBitmap (its EXIF orientation applied, scaled to fit maxSide, sRGB), else
  // by an <img>, drawn on an OffscreenCanvas (or a canvas) and read back as ImageData (straight
  // RGBA, which C++ premultiplies); a broken or unknown picture answers no pixels.
  atrament_web_decode__deps: ['malloc', 'free'],
  atrament_web_decode: function (id, bytes, length, maxSide) {
    const blob = new Blob([HEAPU8.slice(bytes, bytes + length)]);
    const fit = (w, h) => {
      const longer = Math.max(w, h);
      if (!maxSide || longer <= maxSide)
        return [w, h];
      const k = maxSide / longer;
      return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
    };
    const viaImg = () => new Promise((resolve, reject) => {
      const url = URL.createObjectURL(blob);
      const img = new Image();
      img.onload = () => { URL.revokeObjectURL(url); resolve(img); };
      img.onerror = () => { URL.revokeObjectURL(url); reject(new Error('not a picture')); };
      img.src = url;
    });
    const source = typeof createImageBitmap === 'function'
      ? createImageBitmap(blob, { imageOrientation: 'from-image', premultiplyAlpha: 'none', colorSpaceConversion: 'default' })
      : viaImg();
    source.then((picture) => {
      const [w, h] = fit(picture.width, picture.height);
      const canvas = typeof OffscreenCanvas === 'function' ? new OffscreenCanvas(w, h)
                                                           : Object.assign(document.createElement('canvas'), { width: w, height: h });
      const ctx = canvas.getContext('2d', { colorSpace: 'srgb' });
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(picture, 0, 0, w, h);
      if (picture.close)
        picture.close();
      const data = ctx.getImageData(0, 0, w, h).data;
      const p = _malloc(data.length);
      HEAPU8.set(data, p);
      try {
        _atrament_web_decoded(id, w, h, p);
      } finally {
        _free(p);
      }
    }).catch(() => _atrament_web_decoded(id, 0, 0, 0));
  },

  atrament_web_test_decoded: function (width, height, rgba) {
    AtramentWeb.testDecoded = { width, height, pixels: rgba ? Array.from(HEAPU8.slice(rgba, rgba + width * height * 4)) : null };
  },

  atrament_web_test_picked__deps: ['$UTF8ToString'],
  atrament_web_test_picked: function (paths) {
    const text = UTF8ToString(paths);
    AtramentWeb.testPicked = text ? text.split('\n') : [];
  },

  atrament_web_width: () => AtramentWeb.canvas.clientWidth,
  atrament_web_height: () => AtramentWeb.canvas.clientHeight,
  atrament_web_dpr: () => AtramentWeb.scale || window.devicePixelRatio || 1,

  atrament_web_request_frame: function () {
    const W = AtramentWeb;
    if (W.framePending)
      return;
    W.framePending = true;
    requestAnimationFrame(() => {
      W.framePending = false;
      const t0 = performance.now();
      _atrament_web_frame();
      if (W.frameTimes.length < 100000)
        W.frameTimes.push(performance.now() - t0);
    });
  },

  // The frame's pixels; only the rectangle x, y, putWidth × putHeight (what changed) is put.
  atrament_web_present: function (rgba, width, height, x, y, putWidth, putHeight) {
    const W = AtramentWeb, c = W.canvas;
    if (c.width !== width)
      c.width = width;
    if (c.height !== height)
      c.height = height;
    W.ctx = W.ctx || c.getContext('2d', { alpha: false });
    const image = new ImageData(new Uint8ClampedArray(HEAPU8.buffer, rgba, width * height * 4), width, height);
    W.ctx.putImageData(image, 0, 0, x, y, putWidth, putHeight);
    W.putPixels = (W.putPixels || 0) + putWidth * putHeight;
    if (!W.frames++)
      W.firstFrameAt = performance.now();
  },

  atrament_web_gpu_presented: function () {
    const W = AtramentWeb;
    W.gpuFrames = (W.gpuFrames || 0) + 1;
    if (!W.frames++)
      W.firstFrameAt = performance.now();
  },

  atrament_web_set_cursor__deps: ['$UTF8ToString'],
  atrament_web_set_cursor: function (css) {
    AtramentWeb.canvas.style.cursor = UTF8ToString(css);
  },

  atrament_web_set_title__deps: ['$UTF16ToString'],
  atrament_web_set_title: function (text, length) {
    if (length > 0)
      document.title = UTF16ToString(text, length * 2);
  },

  atrament_web_open_url__deps: ['$UTF8ToString'],
  atrament_web_open_url: function (url) {
    const s = UTF8ToString(url);
    if (!/^(https?|mailto):/i.test(s))
      return 0;
    window.open(s, '_blank', 'noopener,noreferrer');
    return 1;
  },

  atrament_web_write_clipboard__deps: ['$UTF16ToString'],
  atrament_web_write_clipboard: function (text, length) {
    const s = UTF16ToString(text, length * 2);
    AtramentWeb.clipboard = s;
    // Outside a `copy` event (a menu's Copy): the async API, where the page may use it.
    if (navigator.clipboard && navigator.clipboard.writeText)
      navigator.clipboard.writeText(s).catch(() => {});
  },

  atrament_web_mirror__deps: ['$UTF16ToString'],
  atrament_web_mirror: function (text, length, base, anchor, focus) {
    const W = AtramentWeb, a = W.area;
    const value = UTF16ToString(text, length * 2);
    W.mirror = { base, text: value };
    if (W.composing)
      return; // (an input method's composition owns the textarea until it ends)
    const start = Math.min(anchor, focus), end = Math.max(anchor, focus);
    if (a.value !== value)
      a.value = value;
    if (a.selectionStart !== start || a.selectionEnd !== end)
      a.setSelectionRange(start, end, anchor > focus ? 'backward' : 'forward');
  },

  atrament_web_text_input: function (on, x, y, width, height, purpose) {
    const W = AtramentWeb, a = W.area;
    if (!on) {
      if (document.activeElement === a)
        W.canvas.focus({ preventScroll: true });
      return;
    }
    // (InputHandler::Purpose: Text, Url, Email, Number, Password, Multiline, Search.)
    a.inputMode = ['text', 'url', 'email', 'decimal', 'text', 'text', 'search'][purpose] || 'text';
    a.enterKeyHint = purpose === 6 ? 'search' : '';
    a.style.left = `${x}px`;
    a.style.top = `${y}px`;
    a.style.height = `${Math.max(1, height)}px`;
    if (document.activeElement !== a)
      a.focus({ preventScroll: true });
  },
});

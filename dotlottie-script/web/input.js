// Hands what people do on a page to a script. A start to copy: an app may well want some
// of it another way.

/** A key's number on the USB keyboard page, by its `KeyboardEvent.code`. */
const KEYS = new Map([
  ...[..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].map((key) => `Key${key}`),
  ...[..."1234567890"].map((key) => `Digit${key}`),
  "Enter", "Escape", "Backspace", "Tab", "Space", "Minus", "Equal", "BracketLeft",
  "BracketRight", "Backslash", "", "Semicolon", "Quote", "Backquote", "Comma", "Period",
  "Slash", "CapsLock",
  ...Array.from({ length: 12 }, (_, nth) => `F${nth + 1}`),
  "PrintScreen", "ScrollLock", "Pause", "Insert", "Home", "PageUp", "Delete", "End",
  "PageDown", "ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "NumLock", "NumpadDivide",
  "NumpadMultiply", "NumpadSubtract", "NumpadAdd", "NumpadEnter",
  ...[..."1234567890"].map((key) => `Numpad${key}`),
  "NumpadDecimal", "IntlBackslash",
].map((code, nth) => [code, nth + 4]));
["ControlLeft", "ShiftLeft", "AltLeft", "MetaLeft", "ControlRight", "ShiftRight", "AltRight", "MetaRight"]
  .forEach((code, nth) => KEYS.set(code, nth + 224));
// Of a key that it does not know a browser says that.
KEYS.delete("");

const [MOVE, DOWN, UP, LEAVE, CANCEL, WHEEL, KEY_DOWN, KEY_UP, TEXT, BLUR] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
/** What each `button` is in `buttons`. */
const BUTTONS = [1, 4, 2, 8, 16];

/**
 * Gathers what happens on `canvas` for the script of `player`. Call `send` before each
 * `player.tick`, and `stop` when done.
 *
 * With `keeps` the page does not scroll or zoom by what is done on the canvas. A script
 * is told of an event only in the next frame, so it cannot say so itself. Keys arrive
 * while the canvas has the focus, which it is given when it is pressed.
 */
export function listen(canvas, player, { keeps = false } = {}) {
  const ending = new AbortController();
  const waiting = [];
  const pointers = new Map();
  const keys = new Set();
  const on = (target, name, handle, passive = true) =>
    target.addEventListener(name, handle, { passive, signal: ending.signal });

  const add = (event, kind, { pointer = 0, code = 0, x = 0, y = 0, dx = 0, dy = 0, pressure = 0 } = {}) => {
    const modifiers =
      event.shiftKey | event.ctrlKey << 1 | event.altKey << 2 | event.metaKey << 3 | (event.repeat ?? false) << 4;
    waiting.push([event.timeStamp, kind, modifiers, pointer, code, x, y, dx, dy, pressure]);
  };
  // From the page to pixels of the canvas, whatever size that is shown at.
  const placer = () => {
    const { left, top, width, height } = canvas.getBoundingClientRect();
    const [across, down] = [canvas.width / (width || 1), canvas.height / (height || 1)];
    return { across, down, place: (event) => [(event.clientX - left) * across, (event.clientY - top) * down] };
  };

  const point = (event) => {
    const pointer = event.pointerType === "touch" ? (event.pointerId & 0xffff) || 1 : 0;
    const { place } = placer();
    const last = pointers.get(pointer) ?? { at: place(event), buttons: 0 };
    pointers.set(pointer, last);
    const send = (event, kind, code = 0) => {
      const [x, y] = place(event);
      const [dx, dy] = [x - last.at[0], y - last.at[1]];
      last.at = [x, y];
      add(event, kind, { pointer, code, x, y, dx, dy, pressure: event.pressure });
    };

    const changed = event.type === "pointercancel" ? 0 : event.buttons ^ last.buttons;
    if (event.type === "pointermove" && !changed) {
      // A browser has one event for all the moves of a frame.
      const all = event.getCoalescedEvents?.() ?? [];
      for (const each of all.length > 0 ? all : [event]) send(each, MOVE);
    }
    if (event.type === "pointercancel") {
      last.buttons = 0;
      send(event, CANCEL);
    }
    // While one button is held, a browser has another only as a move.
    BUTTONS.forEach((bit, button) => {
      if (changed & bit) send(event, event.buttons & bit ? DOWN : UP, button);
    });
    last.buttons ^= changed;
    if (event.type === "pointerleave" && pointer === 0) send(event, LEAVE);
    if (pointer !== 0 && last.buttons === 0) pointers.delete(pointer);
  };
  // A button that is held as the mouse comes in was pressed elsewhere.
  on(canvas, "pointerenter", (event) => {
    if (event.pointerType === "mouse") pointers.set(0, { at: placer().place(event), buttons: event.buttons });
  });
  for (const name of ["move", "down", "up", "leave", "cancel"]) on(canvas, `pointer${name}`, point);
  on(canvas, "pointerdown", (event) => {
    canvas.focus({ preventScroll: true });
    // So that it is heard of where it is let go, also if that is somewhere else.
    canvas.setPointerCapture(event.pointerId);
  });

  on(canvas, "wheel", (event) => {
    if (keeps) event.preventDefault();
    const { across, down, place } = placer();
    const [x, y] = place(event);
    const unit = [1, 16, canvas.clientHeight][event.deltaMode];
    add(event, WHEEL, { x, y, dx: event.deltaX * unit * across, dy: event.deltaY * unit * down });
  }, !keeps);

  on(canvas, "keydown", (event) => {
    const code = KEYS.get(event.code);
    if (code) {
      keys.add(code);
      add(event, KEY_DOWN, { code });
    }
    const [character, ...more] = event.key;
    if (more.length === 0 && !event.ctrlKey && !event.metaKey) add(event, TEXT, { code: character.codePointAt(0) });
    // Tab still leaves the canvas.
    if (keeps && /^(Arrow|Space|Page|Home|End)/.test(event.code)) event.preventDefault();
  }, !keeps);
  on(canvas, "keyup", (event) => {
    const code = KEYS.get(event.code);
    // A Mac says nothing of a key that is let go while Command is held.
    for (const gone of event.key === "Meta" ? [...keys] : [code]) {
      if (keys.delete(gone)) add(event, KEY_UP, { code: gone });
    }
  });

  const blur = (event) => {
    keys.clear();
    add(event, BLUR);
  };
  on(canvas, "blur", blur);
  on(window, "blur", blur);

  if (canvas.tabIndex < 0) canvas.tabIndex = 0;
  if (keeps) canvas.style.touchAction = "none";

  return {
    send() {
      const now = performance.now();
      for (const [time, ...event] of waiting) player.script_device_event(...event, Math.max(0, now - time) / 1000);
      waiting.length = 0;
    },
    stop: () => ending.abort(),
  };
}

const [TICKET, COUNT, DONE, FAILED, FUEL, STACKS, SPENT, SAID, SCRIPT, MAIL] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
const scripts = new Map();
let index, ints, said;
let read = 0;

// An instance of a script, and what runs a job of it.
const start = ({ module, memory, kept }) => {
  const flush = () => {
    throw new Error('a job called the player');
  };
  const { exports } = new WebAssembly.Instance(module, { dotlottie: { flush, memory } });
  const { 'dotlottie:job': job, 'dotlottie:fuel': fuel, 'dotlottie:stack': stack } = exports;
  const numbers = new Float64Array(kept);
  const wide = new BigInt64Array(kept);
  const globals = [];
  for (let global; (global = exports[`dotlottie:global:${globals.length}`]); )
    globals.push([global, typeof global.value === 'bigint' ? wide : numbers]);

  // As `stack_top` and `STACK_ROOM` in `link.rs`.
  const top = () => ints[STACKS] + (index + 1) * 65536;

  return {
    run(nth) {
      globals.forEach(([global, from], at) => (global.value = from[at]));
      if (stack) stack.value = top();
      const left = ints[FUEL] - 16 * Atomics.load(ints, SPENT);
      fuel.value = left;
      if (left < 0) throw new Error();
      job(nth);
      Atomics.add(ints, SPENT, (left - fuel.value + 15) >> 4);
    },
    // Which number `FAILED` is to be.
    why: () => (fuel.value < 0 ? 1 : stack && stack.value < top() - (65536 - 128) ? 4 : 2),
  };
};

// Runs jobs until there is a message to read, which takes leaving this.
const attend = () => {
  for (;;) {
    // Before it looks for a message, or it could sleep through one.
    const ticket = Atomics.load(ints, TICKET);
    if (Atomics.load(ints, MAIL) !== read) return;
    const left = ticket & 0xffff;
    const script = left && scripts.get(Atomics.load(ints, SCRIPT));
    if (!script) {
      const end = performance.now() + 0.02;
      while (Atomics.load(ints, TICKET) === ticket && performance.now() < end)
        for (let looks = 8; looks-- && Atomics.load(ints, TICKET) === ticket; );
      Atomics.wait(ints, TICKET, ticket);
      continue;
    }
    if (Atomics.compareExchange(ints, TICKET, ticket, ticket - 1) !== ticket) continue;
    if (Atomics.load(ints, FAILED) === 0) {
      try {
        script.run(ints[COUNT] - left);
      } catch (error) {
        if (Atomics.compareExchange(ints, FAILED, 0, script.why()) === 0) {
          const words = new TextEncoder().encode(`${error.message}`).slice(0, 128);
          said.set(words);
          ints[SAID] = words.length;
        }
      }
    }
    Atomics.add(ints, DONE, 1);
  }
};

onmessage = ({ data }) => {
  if (data.control) {
    index = data.index;
    ints = new Int32Array(data.control, 0, 10);
    said = new Uint8Array(data.control, 40, 128);
  } else if (data.module) {
    try {
      scripts.set(data.script, start(data));
    } catch {
      // The other threads do its jobs.
    }
  } else {
    scripts.delete(data.script);
  }
  read++;
  attend();
};

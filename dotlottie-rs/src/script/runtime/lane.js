onmessage = ({ data: { module, memory, control, index } }) => {
  const [TICKET, COUNT, DONE, FAILED, FUEL, STACKS, SPENT, SAID] = [0, 1, 2, 3, 4, 5, 6, 7];
  const ints = new Int32Array(control, 0, 8);
  const said = new Uint8Array(control, 32, 128);
  const numbers = new Float64Array(control, 160);
  const wide = new BigInt64Array(control, 160);
  const flush = () => {
    throw new Error('a job called the player');
  };
  const { exports } = new WebAssembly.Instance(module, { dotlottie: { flush, memory } });
  const { 'dotlottie:job': job, 'dotlottie:fuel': fuel, 'dotlottie:stack': stack } = exports;
  const globals = [];
  for (let global; (global = exports[`dotlottie:global:${globals.length}`]); )
    globals.push([global, typeof global.value === 'bigint' ? wide : numbers]);

  // As `stack_top` and `STACK_ROOM` in `link.rs`.
  const top = () => ints[STACKS] + (index + 1) * 65536;
  const isOver = () => stack && stack.value < top() - (65536 - 128);

  const run = (nth) => {
    globals.forEach(([global, from], at) => (global.value = from[at]));
    if (stack) stack.value = top();
    const left = ints[FUEL] - 16 * Atomics.load(ints, SPENT);
    fuel.value = left;
    if (left < 0) throw new Error();
    job(nth);
    Atomics.add(ints, SPENT, (left - fuel.value + 15) >> 4);
  };
  for (;;) {
    const ticket = Atomics.load(ints, TICKET);
    const left = ticket & 0xffff;
    if (left === 0) {
      const end = performance.now() + 0.02;
      while (Atomics.load(ints, TICKET) === ticket && performance.now() < end)
        for (let looks = 8; looks-- && Atomics.load(ints, TICKET) === ticket; );
      Atomics.wait(ints, TICKET, ticket);
      continue;
    }
    if (Atomics.compareExchange(ints, TICKET, ticket, ticket - 1) !== ticket) continue;
    if (Atomics.load(ints, FAILED) === 0) {
      try {
        run(ints[COUNT] - left);
      } catch (error) {
        if (Atomics.compareExchange(ints, FAILED, 0, fuel.value < 0 ? 1 : isOver() ? 4 : 2) === 0) {
          const words = new TextEncoder().encode(`${error.message}`).slice(0, 128);
          said.set(words);
          ints[SAID] = words.length;
        }
      }
    }
    Atomics.add(ints, DONE, 1);
  }
};

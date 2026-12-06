import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import studio from '../../apps/studio/serial_screen.js';

const { ScreenSession } = studio;
const flush = () => new Promise(resolve => setImmediate(resolve));
function fixture(rejectFast = false) {
  const writes = [], baud = [], packets = [], states = [];
  let time = 0;
  const port = {
    isOpen: true,
    write(text) { writes.push(text); },
    update({ baudRate }, done) {
      baud.push(baudRate);
      queueMicrotask(() => done(rejectFast && baudRate !== 115200 ? Error('Driver rejected baud rate') : null));
    },
  };
  const link = new ScreenSession(port, {
    resetParser() {},
    readPackets(bytes) { packets.push(bytes); return ''; },
    status(phase, detail) { states.push({ phase, ...detail }); },
    now: () => time,
    sleep: async ms => { time += ms; },
  });
  return { link, port, writes, baud, packets, states, advance: ms => { time += ms; link.tick(); } };
}

const greeting = Buffer.from('#SCR 1985294\r\n');
const frame = Buffer.from([0, 70, 2, 0, 1, 0]);

test('the compatibility mode requests Q and allows a full initial frame at 115200 baud', async () => {
  const f = fixture();
  f.link.start(true);
  assert.deepEqual(f.writes, ['Q']);
  f.link.feed(Buffer.from('#SCR 115200\r\n'));
  f.advance(5000);
  assert.equal(f.link.phase, 'waiting-frame');
  f.link.feed(frame);
  f.link.frame();
  assert.deepEqual(f.states.at(-1), { phase: 'live', slow: true, baud: 115200 });
  assert.deepEqual(f.baud, []);
  await f.link.stop();
});

test('Studio handles a split greeting and keeps a paused live picture connected', async () => {
  const f = fixture();
  f.link.start();
  assert.deepEqual(f.writes, ['W']);
  f.link.feed(greeting.subarray(0, -1));
  assert.deepEqual(f.baud, []);
  f.link.feed(greeting.subarray(-1));
  assert.deepEqual(f.baud, []);
  await flush();
  assert.deepEqual(f.baud, [2000000]);
  assert.equal(f.writes.at(-1), '.');
  assert.equal(f.link.ready, false);
  f.link.feed(frame);
  f.link.frame();
  assert.deepEqual(f.states.at(-1), { phase: 'live', slow: false, baud: 2000000 });
  f.advance(10000); // menus can stay paused indefinitely without new frames
  assert.equal(f.link.ready, true);
  assert.equal(f.writes.at(-1), '.');
  await f.link.stop();
  assert.equal(f.writes.at(-1), 'v');
  assert.deepEqual(f.baud, [2000000, 115200]);
  assert.equal(f.states.at(-1).phase, 'off');
});

test('a rejected fast baud falls back to Q and consumes binary data after the slow greeting', async () => {
  const f = fixture(true);
  f.link.start();
  f.link.feed(greeting);
  await flush();
  assert.deepEqual(f.baud, [2000000]);
  assert.deepEqual(f.writes, ['W', 'Q']);
  assert.equal(f.states.at(-1).slow, true);
  f.link.feed(Buffer.concat([Buffer.from('#SCR 115200\r\n'), frame]));
  assert.deepEqual(f.packets, [frame]);
  f.link.frame();
  assert.deepEqual(f.states.at(-1), { phase: 'live', slow: true, baud: 115200 });
  await f.link.stop();
});

test('a bridge accepting the fast baud with no frames is recovered at 115200', async () => {
  const f = fixture();
  f.link.start();
  f.link.feed(greeting);
  await flush();
  f.advance(3001);
  await flush();
  assert.deepEqual(f.baud, [2000000, 115200]);
  assert.deepEqual(f.writes, ['W', '.', 'v', 'Q']);
  f.advance(3801); // no reply even at the safe rate
  await flush();
  assert.match(f.states.at(-1).message, /No video response at 115200/);
  assert.equal(f.link.active, false);
});

// Adapt the existing firmware model to the Verilator simulator's pipe protocol.
// GPUI owns the views, keyboard events and filesystem controls.
'use strict';
const fs = require('node:fs');
const {performance} = require('node:perf_hooks');
const readline = require('node:readline');
const {Board, K} = require('../studio/sim/board.js');
const {RV32E} = require('../studio/sim/cpu.js');
const {Sim} = require('../studio/sim/sim.js');

const [, , flashFlag, flashPath, sdFlag, sdPath] = process.argv;
if (flashFlag !== '--flash' || sdFlag !== '--sd' || !flashPath || !sdPath) {
  throw new Error('Expected --flash <path> --sd <path>');
}
const flash = fs.readFileSync(flashPath);
const sd = fs.readFileSync(sdPath);
let uart = '';
let awaitingOutput = false;
const model = new Sim(Board, RV32E, {
  flash, sd, onUart: char => { uart += char; },
  onBeep: word => {
    const data = Buffer.alloc(4);
    data.writeUInt32LE(word);
    packet('A', data);
  },
});
const board = model.board;
function packet(tag, data) {
  const size = Buffer.alloc(5);
  size.write(tag);
  size.writeUInt32LE(data.length, 1);
  process.stdout.write(size);
  if (!process.stdout.write(data)) awaitingOutput = true;
}
process.stdout.on('drain', () => { awaitingOutput = false; });
function cells(layer, flags) {
  if ((flags & 1) === 0) return Buffer.from([flags]);
  const data = Buffer.alloc(1 + layer.length * 2);
  data[0] = flags;
  layer.forEach((value, index) => data.writeUInt16LE(value, 1 + index * 2));
  return data;
}
function persist() {
  if (board.flash.dirty) {
    fs.writeFileSync(flashPath, flash);
    board.flash.dirty = false;
  }
  if (board.sd.dirty) {
    fs.writeFileSync(sdPath, sd);
    board.sd.dirty = false;
  }
}
const map = [K.UP, K.DOWN, K.LEFT, K.RIGHT, K.A, K.B, K.SEL, K.START, K.S1, K.S2];
const input = readline.createInterface({input: process.stdin, terminal: false});
input.on('line', line => {
  if (line === 'Q') input.close();
  else if (line.startsWith('K ')) {
    const bits = Number.parseInt(line.slice(2), 16);
    board.setKeys(map.reduce((state, key, index) => state | (bits & (1 << index) ? key : 0), 0));
  }
});
const start = performance.now();
let lastSave = start;
let oldOsd = Buffer.alloc(0);
let oldLcd = Buffer.alloc(0);
const samples = setInterval(() => {
  if (awaitingOutput) return;
  const now = performance.now();
  model.runUntil(now - start);
  if (uart) {
    packet('L', Buffer.from(uart, 'latin1'));
    uart = '';
  }
  const flags = ((board.ctrl & 0x20) ? 1 : 0) | ((board.ctrl & 0x40) ? 2 : 0);
  const osd = cells(board.osd, flags);
  const lcd = cells(board.lcd.subarray(0, 16 * 12), flags);
  if (!oldOsd.equals(osd) || !oldLcd.equals(lcd)) {
    packet('O', osd);
    packet('D', lcd);
    const frame = Buffer.alloc(2);
    frame.writeUInt16LE(board.frames & 0xffff);
    packet('F', frame);
    oldOsd = osd;
    oldLcd = lcd;
  }
  const time = Buffer.alloc(4);
  time.writeUInt32LE(board.ms());
  packet('T', time);
  if (now - lastSave > 1500) {
    persist();
    lastSave = now;
  }
}, 32);
input.once('close', () => {
  clearInterval(samples);
  persist();
});

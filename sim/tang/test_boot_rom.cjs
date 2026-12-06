const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { RV32E } = require('../../apps/studio/sim/cpu');

const boot = fs.readFileSync(path.join(__dirname, '../../rtl/sys/bootrom.vh'), 'utf8');
const instructions = new Map(Array.from(boot.matchAll(/7'd(\d+): bootrom = 32'h([0-9a-f]+);/g),
    ([, address, word]) => [Number(address), parseInt(word, 16)]));
const io = 0x02000000;
const entry = 0x780000;

function runBoot(length, startAsleep) {
    const commands = [];
    const uart = [];
    const payload = [0x00ff7743, 0xbc501feb, 0x12345678];
    const expectedRead = [0x03, 0x10, 0, 0];
    const stored = [];
    let selected = false;
    let asleep = startAsleep;
    let now = 0xffffffff;
    let wokeAt = now;
    let word = 0;
    let jumped = false;
    let waited = false;
    const memory = {
        fetch(address) {
            if (address === entry) {
                jumped = true;
                return 0x0000006f; // Stop at the firmware entry.
            }
            return instructions.get((address - 0x01000000) >>> 2) ?? 0x00000013;
        },
        load(address) {
            if (address === io + 8) { now = (now + 1) >>> 0; return now; }
            if (address === io + 0x20) { assert.deepEqual(commands, [0xab]); waited = true; return 0; }
            assert.equal(address, io + 0x24);
            assert.ok(selected && !asleep && ((now - wokeAt) >>> 0) >= 2);
            assert.deepEqual(commands, expectedRead);
            return word++ === 0 ? length : payload[word - 2];
        },
        store(address, size, value) {
            assert.equal(size, 4);
            if (address === io + 0x28) {
                selected = !!value;
                if (selected) commands.length = 0;
                else if (commands[0] === 0xab) {
                    assert.ok(waited);
                    asleep = false;
                    wokeAt = now;
                }
            } else if (address === io + 0x20) {
                assert.ok(selected);
                commands.push(value);
            } else if (address === io + 0x30) {
                assert.equal(selected, false);
                uart.push(value);
            } else {
                assert.equal(address, entry + stored.length * 4);
                stored.push(value >>> 0);
            }
        },
    };
    const cpu = new RV32E(memory);
    cpu.reset(0x01000000);
    cpu.run(150);
    assert.ok(!selected);
    if (length === payload.length * 4) {
        assert.equal(jumped, true);
        assert.deepEqual(stored, payload);
        assert.deepEqual(uart, []);
    } else {
        assert.equal(jumped, false);
        assert.deepEqual(stored, []);
        assert.deepEqual(uart, [33, 10]);
    }
}

runBoot(12, true);
runBoot(12, false);
for (const length of [0, 7, 0x70004, 0xffffffff]) runBoot(length, true);
console.log('Boot ROM woke SPI flash, loaded a valid image, and rejected invalid lengths without writing SDRAM.');

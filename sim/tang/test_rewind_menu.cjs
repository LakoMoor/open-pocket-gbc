// Build fw/build/fw.bin before running this menu regression.
const fs = require('node:fs');
const assert = require('node:assert/strict');
const {Board,K} = require('../../apps/studio/sim/board');
const {RV32E} = require('../../apps/studio/sim/cpu');
const {Sim} = require('../../apps/studio/sim/sim');
const {join} = require('node:path');
const root = join(__dirname, '../..');

function checkHistory(type, ramCode, stride, slotCount, layout = 0xb14a) {
    const flash = Buffer.alloc(8 << 20, 255);
    const rom = fs.readFileSync(join(root, 'games/libbet.gb'));
    rom[0x147] = type;
    rom[0x149] = ramCode;
    fs.readFileSync(join(root, 'fw/build/fw.bin')).copy(flash, 0x100000);
    const directory = Buffer.alloc(48);
    directory.write('GBCP');
    directory.writeUInt32LE(1, 4);
    directory.write('Rewind Test', 16);
    directory.writeUInt32LE(4096, 40);
    directory.writeUInt32LE(rom.length, 44);
    directory.copy(flash, 0x200000);
    rom.copy(flash, 0x201000);
    const commands = [];
    class SnapshotBoard extends Board {
        readyAt = 0;
        operation = null;
        loaded = false;
        io(offset) {
            if (offset === 0) return 0x4f471e75;
            if (offset === 0x88) {
                if (this.operation !== null && this.vms >= this.readyAt) {
                    const unit = this.operation >>> 3;
                    const base = 0x640000 + unit * 0x10000;
                    if (this.operation & 4) {
                        this.loaded = this.dv.getUint32(base+4,true) === layout;
                    } else {
                        assert.equal(this.dv.getUint32(base+4,true),0, 'old destination is invalidated before capture');
                        this.dv.setUint32(base, commands.length, true);
                        this.dv.setUint32(base+4, layout, true);
                    }
                    this.operation = null;
                }
                return this.operation === null ? this.loaded ? 2 : 0 : 1;
            }
            return super.io(offset);
        }
        iow(offset, val) {
            if (offset !== 0x88) return super.iow(offset, val);
            assert.ok(val < 96 && (val >>> 3) % stride === 0, 'snapshot command stays aligned within the arena');
            if (val & 4) assert.ok(this.ctrl & 2, 'core remains paused through restore completion');
            this.loaded = false;
            this.operation = val;
            this.readyAt = this.vms + 9;
            commands.push(val);
        }
    }
    let logs = '';
    const sim = new Sim(SnapshotBoard, RV32E, {flash,onUart:c=>logs+=c});
    const wait = (ms) => sim.runUntil(sim.board.vms + ms);
    const tap = (keys) => { sim.board.setKeys(keys); wait(150); sim.board.setKeys(0); wait(180); };
    const osd = () => Array.from(sim.board.osd, x => (x&127) >= 32 ? String.fromCharCode(x&127) : ' ').join('');
    wait(3700);
    assert.match(logs,/loaded Rewind Test/);
    const index = type ? 4 : 3;
    tap(K.S1); tap(K.RIGHT);
    assert.match(osd(),/Rewind/);
    for (let i=0;i<index;i++) tap(K.DOWN);
    tap(K.A); wait(1100);
    assert.match(logs,/State saved/);
    const manual = sim.board.dv.getUint32(0x640000,true);
    tap(K.DOWN); tap(K.DOWN); tap(K.RIGHT); // Rewind Off -> On
    wait(1000);
    assert.deepEqual(commands,[0], 'paused menus do not record history');
    tap(K.START); wait(6500);
    const captures = commands.slice(1);
    assert.ok(captures.length > slotCount, captures);
    assert.deepEqual([...new Set(captures)].sort((a,b)=>a-b), Array.from({length:slotCount},(_,i)=>(i+1)*stride*8));
    assert.equal(sim.board.dv.getUint32(0x640000,true),manual);
    const firstRewind = commands.length;
    sim.board.setKeys(K.SEL | K.LEFT);
    wait(740);
    const restored = commands.slice(firstRewind);
    assert.ok(restored.length >= Math.min(slotCount,3),restored);
    assert.deepEqual(restored, captures.slice(-restored.length).reverse().map(v=>v|4));
    const rewrite = commands.length;
    sim.board.setKeys(0); wait(1200);
    assert.equal(commands[rewrite],restored.at(-1)&~4, 'new timeline overwrites discarded future states');
    assert.equal(sim.board.dv.getUint32(0x640000,true),manual);
    tap(K.S1); tap(K.RIGHT);
    for (let i=0;i<index+1;i++) tap(K.DOWN);
    tap(K.A); wait(1000);
    assert.match(logs,/State loaded/);
    assert.equal(commands.at(-1),4);
    console.log(`Rewind restored from ${slotCount} slots and preserved the manual snapshot`);
}

checkHistory(0, 0, 1, 11);
checkHistory(0, 0, 1, 11, 0xb0ca);
checkHistory(0x1b, 5, 2, 5);
checkHistory(0x1b, 4, 4, 2);

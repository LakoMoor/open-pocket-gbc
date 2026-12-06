// The firmware waits for one byte at the new speed after #SCR. If the fast
// stream never produces a frame, stop keepalives so its watchdog can reset it.
const DEFAULT_BAUD = 115200;
const FIRMWARE_TIMEOUT = 2200;
const SWITCH_DELAY = 90; // Firmware waits 40 ms after transmitting its greeting.
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

class ScreenSession {
  constructor(port, { resetParser, readPackets, status, now = Date.now, sleep = delay }) {
    this.port = port;
    this.resetParser = resetParser;
    this.readPackets = readPackets;
    this.status = status;
    this.now = now;
    this.sleep = sleep;
    this.baud = DEFAULT_BAUD;
    this.phase = 'idle';
    this.speedChange = Promise.resolve();
  }

  get active() { return this.phase !== 'idle'; }
  get ready() { return this.phase === 'live'; }

  request(slow) {
    this.slow = slow;
    this.phase = 'requesting';
    this.pending = '';
    this.tries = 0;
    this.deadline = this.now() + (slow ? 3800 : 3600);
    this.resetParser();
    this.status('waiting', { slow });
    this.port.write(slow ? 'Q' : 'W');
  }

  start(slow = false) {
    if (this.active) return;
    this.request(slow);
    this.timer = setInterval(() => this.tick(), 330);
  }

  tick() {
    if (!this.port.isOpen) return this.disconnect();
    if (this.phase === 'requesting') {
      if (this.now() > this.deadline) {
        if (this.slow) void this.fail('No video response at 115200 baud. Check the UART connection and firmware.');
        else void this.fallback();
      } else {
        this.tries++;
        this.port.write(this.slow ? 'Q' : this.tries > 6 && this.tries % 2 ? 'V' : 'W');
      }
    } else if (this.phase === 'waiting-frame' && this.now() > this.deadline) {
      if (this.slow) void this.fail('No video frames arrived at 115200 baud. Check the UART connection.');
      else void this.fallback();
    } else if (this.phase === 'waiting-frame' || this.phase === 'live') {
      this.port.write('.');
    }
  }

  feed(bytes) {
    if (this.phase === 'waiting-frame' || this.phase === 'live') return this.readPackets(bytes);
    if (this.phase !== 'requesting') return this.active ? '' : bytes.toString('latin1');
    this.pending += bytes.toString('latin1');
    const reply = /(?:^|\n)#SCR (\d+)\r?\n/.exec(this.pending);
    if (!reply) {
      const end = this.pending.lastIndexOf('\n') + 1;
      const text = this.pending.slice(0, end);
      this.pending = this.pending.slice(end).slice(-4096);
      return text;
    }
    const end = reply.index + reply[0].length;
    const text = this.pending.slice(0, end);
    const rest = Buffer.from(this.pending.slice(end), 'latin1');
    this.pending = '';
    const advertised = Number(reply[1]);
    if (advertised === DEFAULT_BAUD) {
      this.slow = true;
      this.awaitFrame();
      return text + (rest.length ? this.readPackets(rest) : '');
    }
    if (!Number.isSafeInteger(advertised) || advertised < 250000 || advertised > 5000000) {
      void this.fallback();
      return text;
    }
    this.phase = 'switching';
    // The bridge uses standard host baud values. The firmware's divider is
    // close to 2 Mbaud and reports the exact FPGA rate in its greeting.
    void this.switchSpeed(Math.round(advertised / 50000) * 50000);
    return text;
  }

  async switchSpeed(baud) {
    await this.sleep(SWITCH_DELAY);
    if (this.phase !== 'switching' || !this.port.isOpen) return;
    try {
      await this.setBaud(baud);
      if (this.phase === 'switching') this.awaitFrame();
    } catch {
      if (this.phase === 'switching') void this.fallback();
    }
  }

  awaitFrame() {
    this.resetParser();
    this.phase = 'waiting-frame';
    // At 115200 even one uncompressed initial frame can take over four seconds.
    this.deadline = this.now() + (this.slow ? 9000 : 3000);
    this.port.write('.');
  }

  frame() {
    if (this.phase !== 'waiting-frame' && this.phase !== 'live') return;
    if (this.phase !== 'live') {
      this.phase = 'live';
      this.status('live', { slow: this.slow, baud: this.baud });
    }
  }

  setBaud(baud) {
    if (baud === this.baud) return Promise.resolve();
    this.speedChange = new Promise((resolve, reject) => this.port.update({ baudRate: baud }, error => {
      if (error) reject(error);
      else { this.baud = baud; resolve(); }
    }));
    return this.speedChange;
  }

  async fallback() {
    this.phase = 'recovering';
    if (this.port.isOpen && this.baud !== DEFAULT_BAUD) this.port.write('v');
    this.status('waiting', { slow: true });
    // Wait out the firmware watchdog even if the driver rejected the fast rate.
    await this.sleep(FIRMWARE_TIMEOUT);
    if (this.phase !== 'recovering' || !this.port.isOpen) return;
    try {
      await this.setBaud(DEFAULT_BAUD);
      if (this.phase === 'recovering' && this.port.isOpen) this.request(true);
    } catch (error) { await this.fail(`Could not restore 115200 baud: ${error.message}`); }
  }

  stop() {
    if (this.phase === 'idle') return Promise.resolve();
    if (this.phase === 'stopping') return this.stopping;
    const needsWatchdog = this.phase !== 'live' && this.phase !== 'waiting-frame';
    this.phase = 'stopping';
    clearInterval(this.timer);
    this.stopping = this.finishStop(needsWatchdog);
    return this.stopping;
  }

  async finishStop(needsWatchdog) {
    try {
      await this.speedChange.catch(() => {});
      if (this.port.isOpen) {
        this.port.write('v');
        await this.sleep(needsWatchdog ? FIRMWARE_TIMEOUT : 650);
        if (this.port.isOpen) await this.setBaud(DEFAULT_BAUD);
      }
    } finally { this.disconnect(); }
  }

  async fail(message) {
    await this.stop().catch(() => {});
    this.status('error', { message });
  }

  disconnect() {
    if (this.phase === 'idle') return;
    clearInterval(this.timer);
    this.phase = 'idle';
    this.resetParser();
    this.status('off');
  }
}

module.exports = { ScreenSession };

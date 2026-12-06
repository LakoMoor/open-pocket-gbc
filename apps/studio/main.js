// Open Pocket Studio, main process: serial port (remote, log, menu dumps), openFPGALoader
// installs with progress, SD update files and downloads from GitHub Releases.
const { app, BrowserWindow, ipcMain, dialog, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const https = require('https');
const { spawn, execFile } = require('child_process');
const { SerialPort } = require('serialport');
const { ScreenSession } = require('./serial_screen');

const REPO = 'LakoMoor/open-pocket-gbc';
const USER_DATA = app.getPath('userData');
const CACHE = path.join(USER_DATA, 'release');
const ROOT_FILE = path.join(USER_DATA, 'checkout.txt');
const EXE = process.platform === 'win32' ? '.exe' : '';
const BASH = process.platform !== 'win32' ? 'bash'
  : ['C:/Program Files/Git/bin/bash.exe', 'C:/Program Files (x86)/Git/bin/bash.exe'].find(fs.existsSync) || 'bash.exe';

function isCheckout(dir) {
  return !!dir && ['build.sh', 'fw/build.sh', 'rtl/files.f'].every(file => fs.existsSync(path.join(dir, file)));
}

let savedRoot = '';
try { savedRoot = fs.readFileSync(ROOT_FILE, 'utf8').trim(); } catch {}
let ROOT = [process.env.OPGBC_ROOT, savedRoot, path.resolve(__dirname, '..', '..')].find(isCheckout) ||
           path.join(USER_DATA, 'no-checkout');

function buildFiles() {
  return {
    bitstream: path.join(ROOT, 'build', 'gbc_top', 'gbc_top.fs'),
    bitstreamMinimal: path.join(ROOT, 'build', 'minimal-states', 'gbc_top.fs'),
    firmware: path.join(ROOT, 'fw', 'build', 'fw.bin'),
    games: path.join(ROOT, 'build', 'games.bin'),
  };
}

function ghdlPath() {
  const standalone = path.join(ROOT, 'build', 'toolchain', 'ghdl-official');
  const installed = fs.existsSync(standalone) ? fs.readdirSync(standalone).sort().reverse()
    .map(dir => path.join(standalone, dir, 'bin', 'ghdl')) : [];
  return ['/opt/homebrew/bin/ghdl', '/usr/local/bin/ghdl', ...installed].find(file => {
    try { fs.accessSync(file, fs.constants.X_OK); return true; } catch { return false; }
  });
}

function toolchainPath() {
  const local = [
    path.join(ROOT, 'build', 'toolchain', 'oss-cad-suite'),
    path.join(os.homedir(), 'oss-cad-suite'), '/opt/oss-cad-suite', 'E:/tools/oss-cad-suite',
  ];
  return process.env.TOOLS || local.find(dir => fs.existsSync(path.join(dir, 'bin')));
}

function toolEnv() {
  const tools = toolchainPath();
  const paths = tools ? [path.join(tools, 'bin'), path.join(tools, 'lib')] : [];
  if (process.platform === 'darwin') paths.push('/opt/homebrew/bin', '/usr/local/bin');
  return { ...process.env, PATH: [...paths, process.env.PATH].filter(Boolean).join(path.delimiter) };
}

let win;
const send = (ch, data) => { if (win && !win.isDestroyed()) win.webContents.send(ch, data); };
const log = text => send('log', text);

// ---------------------------------------------------------------- openFPGALoader
// .fs (text, one char per bit) -> the bytes the SPI flash holds
function fsToBin(fsPath) {
  const bits = fs.readFileSync(fsPath, 'ascii').split(/\r?\n/).filter(l => l && !l.startsWith('//')).join('');
  const out = Buffer.alloc(Math.ceil(bits.length / 8));
  for (let i = 0; i < bits.length; i++) if (bits.charCodeAt(i) === 49) out[i >> 3] |= 0x80 >> (i & 7);
  return out;
}

// one openFPGALoader run; progress lines look like "Writing: [====   ] 52.93%"
function runLoader(args, label, step, steps) {
  return new Promise((resolve, reject) => {
    send('job', { state: 'step', label, step, steps, pct: 0, phase: 'Starting' });
    let p;
    try {
      // OSS CAD Suite keeps the DLLs openFPGALoader needs in lib/
      p = spawn('openFPGALoader' + EXE, args, { windowsHide: true, env: toolEnv() });
    } catch (e) { return reject(new Error('openFPGALoader not found')); }
    let line = '';
    const feed = chunk => {
      for (const c of chunk.toString('latin1')) {
        if (c === '\r' || c === '\n') {
          const s = line.trim();
          line = '';
          if (!s) continue;
          const m = s.match(/^([A-Za-z ]+):.*?([\d.]+)%$/);
          if (m) send('job', { state: 'step', label, step, steps, pct: parseFloat(m[2]), phase: m[1] === 'Reading' ? 'Verifying' : m[1] });
          else log(s + '\n');
        } else line += c;
      }
    };
    p.stdout.on('data', feed);
    p.stderr.on('data', feed);
    p.on('error', () => reject(new Error('openFPGALoader not found: install OSS CAD Suite or set TOOLS')));
    p.on('close', code => code === 0 ? resolve() : reject(new Error(`${label} failed; if the log says "bulk write", replug the USB cable`)));
  });
}

// Install over the USB-UART (firmware 1.5+, docs/remote.md "Update over USB"): no JTAG driver needed.
let updRx = null;                          // while set, onData hands the raw bytes here
let cfgActive = false;
async function uartUpdate(data, fpga, label, step, steps) {
  if (!(await connect())) throw new Error('no board on USB');
  await screenLink?.stop();
  const job = (pct, phase) => send('job', { state: 'step', label, step, steps, pct, phase });
  job(0, 'Starting (USB serial)');
  let text = '', replies = [];
  try {
    updRx = d => { text += d.toString('latin1'); };
    const t0 = Date.now();
    while (!text.includes('#UPD ')) {
      if (Date.now() - t0 > 12000) throw new Error('the board did not answer: installing over USB serial needs firmware 1.5 or newer');
      port.write('Y'); await sleep(300);
    }
    await sleep(50);
    const baud = Math.round(parseInt(text.split('#UPD ')[1], 10) / 50000) * 50000;   // "#UPD 503676" -> 500000
    await new Promise((res, rej) => port.update({ baudRate: baud }, e => e ? rej(e) : res()));
    updRx = d => { for (const b of d) if (b === 75 || b === 82 || b === 69) replies.push(b); };
    const reply = async ms => { const t = Date.now(); while (!replies.length) { if (Date.now() - t > ms) return null; await sleep(4); } return replies.shift(); };
    const hdr = Buffer.alloc(9); hdr.write('OPUP'); hdr[4] = fpga ? 1 : 0; hdr.writeUInt32LE(data.length, 5);
    let r = null;
    for (let t = 0; t < 6 && r !== 75; t++) { port.write(hdr); r = await reply(1500); if (r === 69) throw new Error('the board refused the file'); }
    if (r !== 75) throw new Error('no answer to the header');
    for (let o = 0; o < data.length; o += 4096) {
      const blk = data.subarray(o, o + 4096);
      let sum = 0; for (const b of blk) sum += b;
      const ck = Buffer.from([sum & 255, (sum >> 8) & 255]);
      let ok = false;
      for (let t = 0; t < 8 && !ok; t++) {
        port.write(Buffer.concat([blk, ck]));
        r = await reply(3000);
        if (r === 75) ok = true; else if (r !== 82) throw new Error(`transfer failed at ${o.toString(16)}`);
      }
      if (!ok) throw new Error(`transfer failed at ${o.toString(16)}`);
      job((o + blk.length) / data.length * 60, 'Sending');
    }
    text = '';
    updRx = d => { text += d.toString('latin1'); };
    await new Promise((res, rej) => port.update({ baudRate: 115200 }, e => e ? rej(e) : res()));
    job(60, 'Writing');
    const t1 = Date.now();
    while (!/#UPD (ok|fail)/.test(text)) {
      if (Date.now() - t1 > 120000) throw new Error('no result from the board');
      await sleep(100);
      job(Math.min(99, 60 + (Date.now() - t1) / 400), 'Writing');
    }
    if (text.includes('#UPD fail')) throw new Error('writing the flash failed: ' + text.split('#UPD fail')[1].split('\n')[0]);
    log(fpga ? 'bitstream installed over USB serial: switch the power off and on\n' : 'firmware installed over USB serial; it restarts\n');
  } finally {
    updRx = null;
    if (port && port.isOpen) { port.write(']0'); }             // file bytes can enter command mode or press keys
  }
}

// ---------------------------------------------------------------- board settings ('Z', firmware 1.6+)
// lines in lower case only: upper case letters are remote key presses
async function cfgSession(lines, until) {
  if (busy || updRx || cfgActive) throw new Error('Another transfer or settings request is running.');
  cfgActive = true;
  let text = '';
  try {
    if (!(await connect())) throw new Error('no board on USB');
    await screenLink?.stop();
    updRx = d => { text += d.toString('latin1'); };
    const t0 = Date.now();
    while (!text.includes('#CFG')) {
      if (Date.now() - t0 > 5000) throw new Error('the board did not answer: settings over USB need firmware 1.6 or newer');
      port.write('[Z'); await sleep(300);
    }
    text = text.slice(text.indexOf('#CFG') + 4);
    const out = [];
    for (const l of lines) {
      const start = text.length;
      port.write(l + '\n');
      const t1 = Date.now();
      while (!until.test(text.slice(start))) { if (Date.now() - t1 > 5000) throw new Error('no answer from the board'); await sleep(20); }
      out.push(text.slice(start));
    }
    port.write('bye\n');
    await sleep(100);
    return out;
  } finally {
    if (updRx && port?.isOpen) port.write(']0');
    updRx = null;
    cfgActive = false;
  }
}
const CFG_PAGES = ['Display', 'Audio', 'Controls', 'System', 'Power'];
ipcMain.handle('cfg-list', async () => {
  try {
    const [t] = await cfgSession(['list'], /^end\r?$/m);
    const opts = [];
    for (const l of t.split(/\r?\n/)) {
      const m = l.match(/^opt (\d+) (\d+) (\d+)\|([^|]*)\|(.*)$/);
      if (m) opts.push({ page: +m[1], pageName: CFG_PAGES[+m[1]] || '?', item: +m[2], value: +m[3], label: m[4], options: m[5].split(';') });
    }
    return { opts };
  } catch (e) { return { error: e.message }; }
});
ipcMain.handle('cfg-set', async (_, p, i, v) => {
  try {
    const [t] = await cfgSession([`set ${p} ${i} ${v}`], /^(ok|err)\r?$/m);
    return /^ok/m.test(t) ? {} : { error: 'the board refused the value' };
  } catch (e) { return { error: e.message }; }
});

// items: [{kind: 'bitstream'|'firmware'|'games'|'sram', file}]
let busy = false;
async function install(items, slowJtag) {
  if (busy) return send('job', { state: 'error', msg: 'Another install is running.' });
  busy = true;
  try {
    for (let i = 0; i < items.length; i++) {
      const { kind, file } = items[i];
      if (!file || !fs.existsSync(file)) throw new Error(`missing file for ${kind}`);
      const bin = ['-b', 'tangnano20k', '-f', '--verify'];
      let args, label;
      if (kind === 'sram') { args = ['-b', 'tangnano20k', file]; label = 'Bitstream (SRAM)'; }
      else if (kind === 'bitstream') {
        label = 'Bitstream';
        args = file.endsWith('.fs') ? [...bin, file] : [...bin, '-o', '0', '--file-type', 'bin', file];
      } else if (kind === 'firmware') { label = 'Firmware'; args = [...bin, '-o', '0x100000', '--file-type', 'bin', file]; }
      else { label = 'Games'; args = [...bin, '-o', '0x200000', '--file-type', 'bin', file]; }
      try {
        if (slowJtag === true) args.unshift('--freq', '1000000');
        await runLoader(args, label, i, items.length);
      } catch (e) {
        // no JTAG (driver, tools): firmware and bitstream also go over the USB serial port
        if (kind !== 'firmware' && kind !== 'bitstream') throw e;
        log(`${e.message}; trying USB serial\n`);
        const data = file.endsWith('.fs') ? fsToBin(file) : fs.readFileSync(file);
        await uartUpdate(data, kind === 'bitstream', label + ' (USB serial)', i, items.length);
      }
    }
    send('job', { state: 'done', msg: items.length > 1 ? 'Everything installed' : 'Installed' });
  } catch (e) {
    send('job', { state: 'error', msg: e.message });
  } finally {
    busy = false;
  }
}

// ---------------------------------------------------------------- GitHub Releases
function getJSON(url) {
  return new Promise((resolve, reject) => {
    https.get(url, { headers: { 'User-Agent': 'open-pocket-studio', Accept: 'application/vnd.github+json' } }, res => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) return getJSON(res.headers.location).then(resolve, reject);
      let b = '';
      res.on('data', d => b += d);
      res.on('end', () => res.statusCode === 200 ? resolve(JSON.parse(b)) : reject(new Error(`GitHub: HTTP ${res.statusCode}`)));
    }).on('error', reject);
  });
}
function download(url, dest, onPct) {
  return new Promise((resolve, reject) => {
    https.get(url, { headers: { 'User-Agent': 'open-pocket-studio', Accept: 'application/octet-stream' } }, res => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) return download(res.headers.location, dest, onPct).then(resolve, reject);
      if (res.statusCode !== 200) return reject(new Error(`download: HTTP ${res.statusCode}`));
      const total = +res.headers['content-length'] || 0;
      let got = 0;
      const f = fs.createWriteStream(dest);
      res.on('data', d => { got += d.length; if (total) onPct(got / total * 100); });
      res.pipe(f);
      f.on('finish', () => f.close(() => resolve(dest)));
    }).on('error', reject);
  });
}
async function latestRelease() {
  const r = await getJSON(`https://api.github.com/repos/${REPO}/releases/latest`);
  const pick = n => r.assets.find(a => a.name === n);
  return { tag: r.tag_name, name: r.name, published: r.published_at,
           fw: pick('opgbc_fw.bin'), fpga: pick('opgbc_fpga.bin'), fpgaMin: pick('opgbc_fpga_min.bin') };
}
// variant 'min': the MINIMAL bitstream (LCD, speaker, buttons; no HDMI, link port or LEDs)
async function fetchRelease(variant) {
  const r = await latestRelease();
  if (variant === 'min') {
    if (!r.fpgaMin) throw new Error('this release has no Minimal bitstream');
    r.fpga = r.fpgaMin;
  }
  fs.mkdirSync(CACHE, { recursive: true });
  const out = {};
  for (const [k, a] of [['firmware', r.fw], ['bitstream', r.fpga]]) {
    if (!a) continue;
    const dest = path.join(CACHE, a.name);
    send('job', { state: 'step', label: 'Download ' + a.name, step: 0, steps: 1, pct: 0, phase: 'Downloading' });
    await download(a.browser_download_url, dest, pct => send('job', { state: 'step', label: 'Download ' + a.name, step: 0, steps: 1, pct, phase: 'Downloading' }));
    out[k] = dest;
  }
  return { tag: r.tag, files: out };
}

// ---------------------------------------------------------------- SD update files
function removableDrives() {
  return new Promise(resolve => {
    if (process.platform !== 'win32') {
      const bases = ['/media', '/run/media', '/Volumes'].filter(fs.existsSync);
      const out = [];
      for (const b of bases) for (const d of fs.readdirSync(b)) out.push(path.join(b, d));
      return resolve(out);
    }
    execFile('powershell.exe', ['-NoProfile', '-Command',
      'Get-CimInstance Win32_LogicalDisk -Filter DriveType=2 | ForEach-Object { $_.DeviceID + "|" + $_.VolumeName + "|" + $_.Size }'],
      { windowsHide: true }, (err, out) => {
        if (err) return resolve([]);
        resolve(out.split(/\r?\n/).filter(Boolean).map(l => l.trim()));
      });
  });
}
async function writeSd(drive, src) {
  const root = drive.split('|')[0] + (process.platform === 'win32' ? '\\' : '/');
  const copied = [];
  if (src.firmware && fs.existsSync(src.firmware)) { fs.copyFileSync(src.firmware, path.join(root, 'opgbc_fw.bin')); copied.push('opgbc_fw.bin'); }
  if (src.bitstream && fs.existsSync(src.bitstream)) {
    const data = src.bitstream.endsWith('.fs') ? fsToBin(src.bitstream) : fs.readFileSync(src.bitstream);
    if (data.length > 0x100000) throw new Error('bitstream larger than 1 MB');
    fs.writeFileSync(path.join(root, 'opgbc_fpga.bin'), data);
    copied.push('opgbc_fpga.bin');
  }
  return copied;
}

// ---------------------------------------------------------------- serial port
let port = null, connecting = null, screenLink = null, rx = '', dumpWait = null;
async function findPort() {
  const list = await SerialPort.list();
  const matches = list.filter(p => (p.vendorId || '').toLowerCase() === '0403' && (p.productId || '').toLowerCase() === '6010');
  const callout = matches.filter(p => p.path.startsWith('/dev/cu.'));
  const candidates = callout.length ? callout : matches;
  candidates.sort((a, b) => a.path.localeCompare(b.path, undefined, { numeric: true }));
  const device = candidates.at(-1)?.path;
  if (process.platform === 'darwin' && device?.startsWith('/dev/tty.')) {
    const calloutDevice = device.replace('/dev/tty.', '/dev/cu.');
    if (fs.existsSync(calloutDevice)) return calloutDevice;
  }
  return device || null;
}
function connect() {
  if (port?.isOpen) return Promise.resolve(true);
  if (!connecting) connecting = openPort().finally(() => { connecting = null; });
  return connecting;
}

async function openPort() {
  const device = await findPort();
  if (!device) return false;
  return new Promise(resolve => {
    const serial = new SerialPort({ path: device, baudRate: 115200 }, err => {
      if (err) { log(`serial: ${err.message}\n`); return resolve(false); }
      rx = '';
      port = serial;
      screenLink = new ScreenSession(serial, {
        resetParser, readPackets: onBinary,
        status: (phase, detail) => send('screen-state', { phase, ...detail })
      });
      send('status', null);
      resolve(true);
    });
    serial.on('data', data => { if (port === serial) onData(data); });
    serial.on('close', () => {
      if (port !== serial) return;
      screenLink?.disconnect();
      screenLink = port = null;
      send('status', null);
    });
    serial.on('error', e => log(`serial: ${e.message}\n`));
  });
}

// Rows come as 'R' (word PackBits without a length) or 'M' from the FPGA encoder.
let scrPk = [];
const pk = { st: 0, type: 0, len: 0, pos: 0, buf: null };
function resetParser() {
  pk.st = 0;
  scrPk = [];
}
// a row of 80 words as a 'G' packet: two literal runs (128 + 32 pixels)
function wordsToG(y, w) {
  const g = new Uint8Array(1 + 2 + 320); g[0] = y; g[1] = 127; g[258] = 31;
  for (let i = 0; i < 80; i++) { const o = (i < 64 ? 2 : 3) + i * 4; g[o] = w[i] & 255; g[o + 1] = (w[i] >> 8) & 255; g[o + 2] = (w[i] >> 16) & 255; g[o + 3] = w[i] >>> 24; }
  return g;
}
function onBinary(d) {
  let text = '';
  for (const v of d) {
    switch (pk.st) {
      case 0: if (v === 0) pk.st = 1; else text += String.fromCharCode(v); break;
      case 1: pk.type = v; pk.st = v === 82 ? 10 : v === 77 ? 20 : 2; break;
      case 2: pk.len = v; pk.st = 3; break;
      case 3: pk.len |= v << 8; pk.pos = 0; pk.buf = new Uint8Array(pk.len); pk.st = pk.len ? 4 : 0; if (!pk.len) scrPk.push([pk.type, pk.buf]); break;
      case 4: pk.buf[pk.pos++] = v; if (pk.pos === pk.len) { scrPk.push([pk.type, pk.buf]); pk.st = 0; if (pk.type === 70 || pk.type === 65) { send('scr', scrPk); scrPk = []; } if (pk.type === 70 && pk.len === 2) screenLink?.frame(); } break;
      // 'R': y, then PackBits over the row's 80 words (c < 128: c + 1 literal words, else c - 126
      // copies of one word), handed on as a 'G' row of two literal runs (128 + 32 pixels)
      case 10: pk.y = v; pk.w = new Uint32Array(80); pk.n = 0; pk.st = 11; break;
      case 11: pk.c = v; pk.k = 0; pk.x = 0; pk.st = 12; break;
      case 12:
        pk.x |= v << (8 * pk.k++);
        if (pk.k < 4) break;
        pk.k = 0;
        if (pk.c < 128) { if (pk.n < 80) pk.w[pk.n++] = pk.x >>> 0; pk.x = 0; if (pk.c-- === 0) pk.st = 11; }
        else { for (let r = pk.c - 126; r > 0 && pk.n < 80; r--) pk.w[pk.n++] = pk.x >>> 0; pk.st = 11; }
        if (pk.st === 11 && pk.n >= 80) { scrPk.push([71, wordsToG(pk.y, pk.w)]); pk.st = 0; }
        break;
      // 'M' (hardware engine): y, then 10 groups of 8 words: a mask byte (bit n: word n repeats the
      // word before it), then the other words, 4 bytes each
      case 20: pk.y = v; pk.w = new Uint32Array(80); pk.n = 0; pk.st = 21; break;
      case 21:
        pk.m = v; pk.k = 0; pk.x = 0; pk.st = 22;
        while (pk.st === 22 && (pk.m & 1)) { pk.w[pk.n] = pk.n ? pk.w[pk.n - 1] : 0; pk.n++; pk.m >>= 1; if (pk.n % 8 === 0) pk.st = pk.n >= 80 ? 0 : 21; }
        if (pk.st === 0) scrPk.push([71, wordsToG(pk.y, pk.w)]);
        break;
      case 22:
        pk.x |= v << (8 * pk.k++);
        if (pk.k < 4) break;
        pk.w[pk.n++] = pk.x >>> 0; pk.x = 0; pk.k = 0; pk.m >>= 1;
        if (pk.n % 8 === 0) pk.st = 21;
        while (pk.st === 22 && (pk.m & 1)) { pk.w[pk.n] = pk.w[pk.n - 1]; pk.n++; pk.m >>= 1; if (pk.n % 8 === 0) pk.st = 21; }
        if (pk.st === 21 && pk.n >= 80) { scrPk.push([71, wordsToG(pk.y, pk.w)]); pk.st = 0; }
        break;
    }
  }
  if (scrPk.length > 40) { send('scr', scrPk); scrPk = []; }
  return text;
}
function onData(d) {
  if (updRx) { updRx(d); return; }
  const textChunk = screenLink ? screenLink.feed(d) : d.toString('latin1');
  if (!textChunk) return;
  rx = (rx + textChunk).slice(-65536);
  if (dumpWait) {
    if (rx.includes('OSD-END')) { const r = rx; rx = ''; dumpWait(r); dumpWait = null; }
    return;
  }
  const i = rx.lastIndexOf('\n');
  if (i < 0) return;
  const text = rx.slice(0, i + 1);
  rx = rx.slice(i + 1);
  const lines = text.split('\n').filter(l => l && !/^[0-9a-f]{64}$|^[0-9a-f]{84}$|^(LCD|OSD)-/.test(l.trim()));
  if (lines.length) log(lines.join('\n') + '\n');
}
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function key(k, down) {
  if (busy || updRx || cfgActive || (screenLink?.active && !screenLink.ready)) return false;
  if (!(await connect())) return false;
  if (down === undefined) { port.write(k.toUpperCase()); await sleep(100); port.write(k.toLowerCase()); }
  else port.write(down ? k.toUpperCase() : k.toLowerCase());
  return true;
}
// Select in the menu prints the LCD (16 x 12) and HDMI (42 x 24) text buffers
async function menuShot() {
  if (!(await connect())) return null;
  rx = '';
  const p = new Promise(res => { dumpWait = res; setTimeout(() => { if (dumpWait) { dumpWait = null; res(null); } }, 2500); });
  await key('S');
  const t = await p;
  if (!t || !t.includes('LCD-BEGIN')) return null;
  const grab = (a, b, w) => t.split(a)[1].split(b)[0].split(/\r?\n/).map(l => l.trim()).filter(l => l.length === w * 4);
  return { lcd: grab('LCD-BEGIN', 'LCD-END', 16), osd: grab('OSD-BEGIN', 'OSD-END', 42) };
}

// ---------------------------------------------------------------- IPC
function fileInfo() {
  const out = {};
  for (const [k, p] of Object.entries(buildFiles())) if (fs.existsSync(p)) { const s = fs.statSync(p); out[k] = { path: p, size: s.size, mtime: s.mtimeMs }; }
  return out;
}
ipcMain.handle('status', async () => ({ port: await findPort(), connected: !!(port && port.isOpen),
  checkout: isCheckout(ROOT) ? ROOT : '', build: fileInfo(), drives: await removableDrives() }));
ipcMain.handle('choose-checkout', async () => {
  if (buildProc || rtlProc || busy) return { error: 'Finish the current job before changing the checkout.' };
  const pick = await dialog.showOpenDialog(win, { properties: ['openDirectory'], title: 'Choose the Open Pocket GBC checkout' });
  if (pick.canceled) return {};
  const root = pick.filePaths[0];
  if (!isCheckout(root)) return { error: 'Choose the folder containing build.sh, fw and rtl.' };
  fs.mkdirSync(USER_DATA, { recursive: true });
  fs.writeFileSync(ROOT_FILE, root + '\n');
  ROOT = root;
  return { root };
});
ipcMain.handle('install', (_, items, slowJtag) => { install(items, slowJtag); return true; });
ipcMain.handle('screen', async (_, on, fast) => {
  if (!on) { await screenLink?.stop(); return true; }
  if (busy || updRx || cfgActive || !(await connect()) || busy || cfgActive) return false;
  screenLink.start(process.platform === 'darwin' && fast === false);
  return true;
});
ipcMain.handle('install-build', (_, which, slowJtag, profile) => {
  const BUILD = buildFiles();
  const bitstream = profile === 'minimal-states' ? BUILD.bitstreamMinimal : BUILD.bitstream;
  const items = which === 'all' ? [{ kind: 'bitstream', file: bitstream }, { kind: 'firmware', file: BUILD.firmware }]
    : which === 'sram' || which === 'bitstream' ? [{ kind: which, file: bitstream }] : [{ kind: which, file: BUILD[which] }];
  install(items, slowJtag);
  return true;
});
ipcMain.handle('install-release', async (_, variant, slowJtag) => {
  try {
    const r = await fetchRelease(variant);
    const items = [];
    if (r.files.bitstream) items.push({ kind: 'bitstream', file: r.files.bitstream });
    if (r.files.firmware) items.push({ kind: 'firmware', file: r.files.firmware });
    if (!items.length) throw new Error('the release has no update files');
    log(`release ${r.tag}\n`);
    install(items, slowJtag);
  } catch (e) { send('job', { state: 'error', msg: e.message }); }
  return true;
});
ipcMain.handle('release-info', async () => { try { return await latestRelease(); } catch (e) { return { error: e.message }; } });
ipcMain.handle('pick', async (_, kind) => {
  const filters = kind === 'bitstream' ? [{ name: 'Bitstream', extensions: ['fs', 'bin'] }] : [{ name: 'Binary', extensions: ['bin'] }];
  const r = await dialog.showOpenDialog(win, { properties: ['openFile'], filters });
  return r.canceled ? null : r.filePaths[0];
});
ipcMain.handle('sd', async (_, drive, source) => {
  try {
    let src = buildFiles();
    if (source === 'release') src = (await fetchRelease()).files;
    const copied = await writeSd(drive, src);
    send('job', { state: 'idle' });
    return { ok: true, copied };
  } catch (e) { return { ok: false, msg: e.message }; }
});
ipcMain.handle('key', (_, k, down) => key(k, down));
ipcMain.handle('connect', () => connect());
ipcMain.handle('shot', () => menuShot());
// a recording of the live picture (WebM from the renderer's MediaRecorder)
ipcMain.handle('save-video', async (_, bytes) => {
  const stamp = new Date().toISOString().slice(0, 19).replace(/[-:]/g, '').replace('T', '_');
  const r = await dialog.showSaveDialog(win, { defaultPath: path.join(app.getPath('videos'), `openpocket_${stamp}.webm`), filters: [{ name: 'WebM video', extensions: ['webm'] }] });
  if (r.canceled || !r.filePath) return null;
  fs.writeFileSync(r.filePath, Buffer.from(bytes));
  return r.filePath;
});
// screenshots of the live picture: [[suffix, base64 png], ...]; the first file picks the name
ipcMain.handle('save-pngs', async (_, files) => {
  const stamp = new Date().toISOString().slice(0, 19).replace(/[-:]/g, '').replace('T', '_');
  const r = await dialog.showSaveDialog(win, { defaultPath: path.join(app.getPath('pictures'), `openpocket_${stamp}.png`), filters: [{ name: 'PNG', extensions: ['png'] }] });
  if (r.canceled || !r.filePath) return null;
  const base = r.filePath.replace(/\.png$/i, '');
  for (const [suffix, b64] of files) fs.writeFileSync(`${base}${suffix}.png`, Buffer.from(b64, 'base64'));
  return base + '.png';
});
ipcMain.handle('font', () => {
  for (const p of [path.join(ROOT, 'rtl', 'video', 'font8x8.hex'), path.join(__dirname, 'assets', 'font8x8.hex')])
    if (fs.existsSync(p)) return fs.readFileSync(p, 'ascii');
  return '';
});
ipcMain.handle('open', (_, url) => shell.openExternal(url));

// ---------------------------------------------------------------- IDE and simulator
const SIMDIR = path.join(app.getPath('userData'), 'sim');
const sourceDirs = () => [path.join(ROOT, 'fw', 'src'), path.join(ROOT, 'fw', 'home')];
let buildProc = null;

function listSources() {
  const out = [];
  for (const d of sourceDirs()) if (fs.existsSync(d))
    for (const f of fs.readdirSync(d).sort())
      if (/\.(c|h|S|asm|py|ld|sh)$/.test(f)) out.push({ path: path.join(d, f), name: path.relative(path.join(ROOT, 'fw'), path.join(d, f)).split(path.sep).join('/') });
  return out;
}
function insideSources(p) { return sourceDirs().some(d => path.resolve(p).startsWith(d + path.sep)); }

// the flash image of the simulated board: firmware at 0x100000, games at 0x200000, the rest kept
function simFlash(freshFw) {
  const BUILD = buildFiles();
  fs.mkdirSync(SIMDIR, { recursive: true });
  const file = path.join(SIMDIR, 'flash.bin');
  let img;
  if (fs.existsSync(file)) img = new Uint8Array(fs.readFileSync(file));
  else {
    img = new Uint8Array(8 << 20).fill(0xff);
    if (fs.existsSync(BUILD.games)) img.set(fs.readFileSync(BUILD.games), 0x200000);
    freshFw = true;
  }
  if (freshFw && fs.existsSync(BUILD.firmware)) { img.fill(0xff, 0x100000, 0x200000); img.set(fs.readFileSync(BUILD.firmware), 0x100000); }
  return img;
}
function simSd(rebuild) {
  const BUILD = buildFiles();
  const gamesDir = path.join(ROOT, 'games');
  const file = path.join(SIMDIR, 'sd.img');
  if (!rebuild && fs.existsSync(file)) return new Uint8Array(fs.readFileSync(file));
  const { buildImage } = require('./sim/fat');
  const tmp = path.join(SIMDIR, 'sd_src');
  fs.rmSync(tmp, { recursive: true, force: true });
  fs.mkdirSync(tmp, { recursive: true });
  if (fs.existsSync(gamesDir)) for (const f of fs.readdirSync(gamesDir)) fs.copyFileSync(path.join(gamesDir, f), path.join(tmp, f));
  if (fs.existsSync(BUILD.firmware)) fs.copyFileSync(BUILD.firmware, path.join(tmp, 'opgbc_fw.bin'));     // lets you try System Update
  const img = buildImage(tmp, 32);
  fs.writeFileSync(file, img);
  return img;
}

ipcMain.handle('ide-files', () => listSources());
ipcMain.handle('ide-read', (_, p) => insideSources(p) ? fs.readFileSync(p, 'utf8') : null);
ipcMain.handle('ide-write', (_, p, text) => { if (!insideSources(p)) return false; fs.writeFileSync(p, text.replace(/\r\n/g, '\n')); return true; });
function buildCheckout(script, args = [], overrides = {}) {
  return new Promise(resolve => {
    if (buildProc) { send('build-log', 'A build is already running.\n'); return resolve(-1); }
    if (!isCheckout(ROOT)) { send('build-log', 'Select a checkout in Install → This checkout.\n'); return resolve(-1); }
    const p = spawn(BASH, [path.join(ROOT, script), ...args], { cwd: ROOT, windowsHide: true, env: { ...toolEnv(), ...overrides } });
    buildProc = p;
    const fwd = d => send('build-log', d.toString());
    p.stdout.on('data', fwd);
    p.stderr.on('data', fwd);
    p.once('error', e => { send('build-log', e.message + '\n'); resolve(-1); });
    p.once('close', code => { if (buildProc === p) buildProc = null; resolve(code ?? -1); });
  });
}
ipcMain.handle('ide-build', () => buildCheckout('fw/build.sh'));
ipcMain.handle('fpga-build', (_, profile) => {
  const minimal = profile === 'minimal-states';
  const env = {
    DEFS: minimal ? '-D MINIMAL -D INPUT_MOVIES -D SAVESTATES' : '-D INPUT_MOVIES',
    OUT_DIR: minimal ? 'build/minimal-states' : 'build/gbc_top',
    REUSE_SYNTH: '0',
  };
  if (minimal && process.platform === 'darwin' && !process.env.GHDL) {
    const standalone = ghdlPath();
    if (standalone) env.GHDL = standalone;
  }
  return buildCheckout('build.sh', ['gbc_top'], env);
});
ipcMain.handle('sim-load', (_, opts) => ({ flash: simFlash(opts && opts.freshFw), sd: simSd(opts && opts.rebuildSd) }));
ipcMain.handle('sim-save', (_, flash, sd) => {
  fs.mkdirSync(SIMDIR, { recursive: true });
  if (flash) fs.writeFileSync(path.join(SIMDIR, 'flash.bin'), flash);
  if (sd) fs.writeFileSync(path.join(SIMDIR, 'sd.img'), sd);
  return true;
});

// ---- the Tang Nano 20K RTL simulator (sim/tang, Verilator): frames and the log over stdout
const rtlExecutable = () => path.join(ROOT, 'build', 'tang_sim', 'tang_sim' + EXE);
let rtlProc = null;
ipcMain.handle('rtl-available', () => fs.existsSync(rtlExecutable()));
ipcMain.handle('rtl-build', () => buildCheckout('sim/tang/build.sh'));
ipcMain.handle('rtl-start', (_, opts) => {
  if (rtlProc) { rtlProc.kill(); rtlProc = null; }
  if (!fs.existsSync(rtlExecutable())) return { ok: false, msg: 'build the simulator first (Build RTL)' };
  const flash = simFlash(opts && opts.freshFw);
  fs.writeFileSync(path.join(SIMDIR, 'flash.bin'), flash);
  simSd(false);
  const args = ['--flash', path.join(SIMDIR, 'flash.bin'), '--sd', path.join(SIMDIR, 'sd.img')];
  if (opts && opts.noHdmi) args.push('--no-hdmi');
  const p = spawn(rtlExecutable(), args, { cwd: ROOT, windowsHide: true });
  rtlProc = p;
  let buf = Buffer.alloc(0);
  p.stdout.on('data', d => {
    buf = buf.length ? Buffer.concat([buf, d]) : d;
    while (buf.length >= 5) {
      const n = buf.readUInt32LE(1);
      if (buf.length < 5 + n) break;
      const type = String.fromCharCode(buf[0]), data = buf.subarray(5, 5 + n);
      if (type === 'L') send('rtl-log', data.toString('latin1'));
      else if (type === 'B') send('rtl-band', new Uint8Array(data));   // u16 y0, u16 rows, rows x 720 RGB
      else if (type === 'C') send('rtl-lcd', new Uint8Array(data));
      else if (type === 'T') send('rtl-time', data.readUInt32LE(0));
      buf = buf.subarray(5 + n);
    }
  });
  p.stderr.on('data', d => send('rtl-log', d.toString()));
  p.on('close', code => { if (rtlProc === p) rtlProc = null; send('rtl-exit', code); });
  return { ok: true };
});
ipcMain.handle('rtl-key', (_, bits) => { if (rtlProc) rtlProc.stdin.write('K ' + bits.toString(16) + '\n'); return true; });
ipcMain.handle('rtl-remote', (_, ch) => { if (rtlProc) rtlProc.stdin.write('R ' + ch + '\n'); return true; });
ipcMain.handle('rtl-stop', () => {
  if (!rtlProc) return true;
  const p = rtlProc;
  p.stdin.write('Q\n');
  setTimeout(() => { try { p.kill(); } catch (e) {} }, 3000);
  rtlProc = null;
  return true;
});
ipcMain.handle('sim-reset-flash', () => { fs.rmSync(path.join(SIMDIR, 'flash.bin'), { force: true }); return true; });
ipcMain.handle('sim-sd-open', (_, sd) => {
  const { readImage } = require('./sim/fat');
  const out = path.join(SIMDIR, 'sd_files');
  fs.rmSync(out, { recursive: true, force: true });
  for (const [name, data] of Object.entries(readImage(sd))) {
    const p = path.join(out, name);
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, data);
  }
  shell.openPath(out);
  return out;
});


app.whenReady().then(() => {
  win = new BrowserWindow({
    width: 1180, height: 860, minWidth: 720, minHeight: 600, backgroundColor: '#0d0f17',
    title: 'Open Pocket Studio', autoHideMenuBar: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, nodeIntegration: false },
  });
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
});
app.on('window-all-closed', () => { if (port && port.isOpen) port.close(); if (rtlProc) rtlProc.kill(); app.quit(); });
if (process.env.STUDIO_SHOT) require(process.env.STUDIO_SHOT);      // screenshots for the docs

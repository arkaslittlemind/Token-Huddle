// Runs the Electron app's own settings handlers (src/main/main.js) under plain
// Node, with `electron` and the providers replaced by the stand-ins below, on
// the steps in test/fixtures/settings-parity/cases.json. The Tauri port runs
// the same steps and must give the same results
// (src-tauri/app/tests/settings_window.rs).
//
//   node scripts/settings-parity.js            writes expected.json again
//   node scripts/settings-parity.js --print    prints it

const { EventEmitter } = require('node:events');
const fs = require('node:fs');
const Module = require('node:module');
const os = require('node:os');
const path = require('node:path');

const FOLDER = path.join(__dirname, '..', 'test', 'fixtures', 'settings-parity');
const EXPECTED = path.join(FOLDER, 'expected.json');
const MAIN = require.resolve('../src/main/main');
const INSTANCES = require.resolve('../src/main/instances');
const { version } = require('../package.json');

const { setTimeout } = globalThis;
const pause = () => new Promise((resolve) => setTimeout(resolve, 20));
// main.js saves 300 ms after a change, and its 60 s poll would keep Node running.
globalThis.setTimeout = (callback) => setTimeout(callback, 0);
globalThis.setInterval = () => {};

// ------------------------------------------------------------- the stand-ins

/** The same two tools as in settings_window.rs. An account is found by its file `data`. */
function provider(id, name, found, extra) {
  return {
    id,
    name,
    accent: '#123456',
    about: `About ${name}.`,
    detect: async ({ home }) => (home ? typeof home === 'string' && fs.existsSync(path.join(home, 'data')) : found),
    read: async () => ({ state: 'ok', source: 'local' }),
    ...extra,
  };
}

/** What Alpha's connection did, what the dialog showed and what was copied, during one step. */
let calls = [];

/** Alpha's own actions fail for the account in the folder `home`. */
const act =
  (name, answer) =>
  async ({ options, key, dataDir }) => {
    calls.push([name, key, options.home ?? null, path.basename(dataDir)]);
    if (options.home?.endsWith('home')) throw new Error(`Could not ${name}`);
    return answer;
  };

const providers = [
  provider('alpha', 'Alpha', true, {
    connection: {
      status: async ({ key }) =>
        key === 'alpha' ? { state: 'disconnected', detail: '' } : { state: 'conflict', detail: `Card ${key}` },
      plan: ({ options }) => ({ file: options.home ?? 'file', adds: { b: 1, a: 'é' }, backup: 'backup' }),
      connect: act('connect'),
      disconnect: act('disconnect'),
      link: act('link', { prefix: 'run "C:\\é"\t| ', file: 'file' }),
    },
  }),
  provider('beta', 'Beta', false),
];
const registry = { providers, get: (id) => providers.find((p) => p.id === id) };

function fakeElectron(userData, picked, agree) {
  const handlers = new Map();
  const windows = [];
  const area = { x: 0, y: 0, width: 1920, height: 1040 };
  const bounds = { x: 0, y: 0, width: 316, height: 320 };

  class BrowserWindow extends EventEmitter {
    constructor(options) {
      super();
      this.options = options;
      this.sent = [];
      this.destroyed = false;
      this.webContents = {
        send: (channel, payload) => {
          if (this.destroyed) throw new TypeError('Object has been destroyed');
          this.sent.push([channel, JSON.parse(JSON.stringify(payload))]);
        },
      };
      windows.push(this);
    }
    isDestroyed = () => this.destroyed;
    getBounds = () => bounds;
    getPosition = () => [bounds.x, bounds.y];
    close() {
      this.destroyed = true;
      this.emit('closed');
    }
  }
  for (const name of ['setAlwaysOnTop', 'loadFile', 'setBounds', 'setBackgroundColor', 'removeMenu', 'focus', 'show']) {
    BrowserWindow.prototype[name] = () => {};
  }
  class Tray extends EventEmitter {
    setToolTip() {}
  }
  const on = () => {};

  return {
    handlers,
    settingsWindow: () => windows.findLast((w) => w.options.title && !w.destroyed),
    api: {
      app: {
        isPackaged: false,
        setName: on,
        on,
        getPath: () => userData,
        requestSingleInstanceLock: () => true,
        whenReady: async () => {},
      },
      BrowserWindow,
      Tray,
      ipcMain: {
        handle: (channel, handler) => handlers.set(channel, handler),
        on: (channel, handler) => handlers.set(channel, handler),
      },
      nativeImage: { createEmpty: () => ({ addRepresentation: on }) },
      nativeTheme: { shouldUseDarkColors: false, on },
      screen: {
        getAllDisplays: () => [{ workArea: area }],
        getPrimaryDisplay: () => ({ workArea: area }),
        getDisplayMatching: () => ({ workArea: area }),
        on,
      },
      dialog: {
        showOpenDialog: async () => ({ canceled: picked === null, filePaths: picked === null ? [] : [picked] }),
        showMessageBox: async (_window, { title, message, detail }) => {
          calls.push(['ask', title, message, detail]);
          return { response: agree ? 0 : 1 };
        },
      },
      clipboard: { writeText: (text) => calls.push(['copy', text]) },
      Notification: { isSupported: () => false },
      globalShortcut: { register: () => true },
    },
  };
}

// ----------------------------------------------------------------- one case

/** Loads a new copy of main.js, as an app start does, and waits for its first refresh. */
async function start(electron) {
  const load = Module._load;
  Module._load = function (request, parent, ...rest) {
    if (request === 'electron') return electron.api;
    if (request === './providers' && [MAIN, INSTANCES].includes(parent?.filename)) return registry;
    return load.call(this, request, parent, ...rest);
  };
  try {
    for (const file of [MAIN, INSTANCES]) delete require.cache[file];
    require(MAIN);
    await pause();
  } finally {
    Module._load = load;
  }
}

/** Fills in the case's folder, or the key of the account that was added last. */
function fill(value, root, added) {
  if (typeof value === 'string') return value.replace('{root}', root).replace('{added}', added);
  if (Array.isArray(value)) return value.map((item) => fill(item, root, added));
  if (!value || typeof value !== 'object') return value;
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, fill(item, root, added)]));
}

/** What differs between runs as fixed text: the folder, the random part of a new key, the version. */
function mask(value, root) {
  if (value === version) return '{version}';
  if (typeof value === 'string') {
    return value.replaceAll(root, '{root}').replace(/\b(alpha|beta)-[0-9a-f]{6}\b/g, '$1-######');
  }
  if (Array.isArray(value)) return value.map((item) => mask(item, root));
  if (!value || typeof value !== 'object') return value;
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, mask(item, root)]));
}

async function run({ settings, picked = null, agree = true, steps }) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-parity-'));
  try {
    for (const folder of ['work', 'home', 'empty']) fs.mkdirSync(path.join(root, folder));
    for (const folder of ['work', 'home']) fs.writeFileSync(path.join(root, folder, 'data'), '');
    if (settings) fs.writeFileSync(path.join(root, 'settings.json'), JSON.stringify(fill(settings, root)));

    let electron = fakeElectron(root, fill(picked, root), agree);
    await start(electron);
    const invoke = async (channel, ...args) => electron.handlers.get(channel)({}, ...args);
    await invoke('huddle:open-settings');

    const done = [];
    let added = '';
    for (const [channel, ...args] of steps) {
      const window = electron.settingsWindow();
      const before = window?.sent.length;
      let result = null;
      calls = [];
      if (channel === 'close') window.close();
      else result = (await invoke(channel, ...fill(args, root, added))) ?? null;
      // Nothing a step does waits for the disk, so its push is out after one turn of the event loop.
      await new Promise(setImmediate);
      // The last state this step pushed to the settings window, if any.
      const update = window?.sent.slice(before).at(-1)?.[1] ?? null;
      added = update?.cards.findLast((card) => card.removable)?.key ?? added;
      done.push(calls.length ? [result, update, calls] : [result, update]);
    }

    await pause();
    electron = fakeElectron(root, null);
    await start(electron);
    const restarted = await invoke('settings:get');
    return mask({ steps: done, restarted }, root);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function runAll() {
  const cases = JSON.parse(fs.readFileSync(path.join(FOLDER, 'cases.json'), 'utf8'));
  const lines = [];
  for (const item of cases) {
    const { steps, restarted } = await run(item);
    // One line for each step keeps the file readable in a diff.
    const list = steps.map((step) => `      ${JSON.stringify(step)}`).join(',\n');
    lines.push(
      `  ${JSON.stringify(item.name)}: {\n    "steps": [\n${list}\n    ],\n    "restarted": ${JSON.stringify(restarted)}\n  }`
    );
  }
  return `{\n${lines.join(',\n')}\n}\n`;
}

runAll().then((text) => {
  if (process.argv.includes('--print')) process.stdout.write(text);
  else fs.writeFileSync(EXPECTED, text);
});

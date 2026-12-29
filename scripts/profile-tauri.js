// Runs the packaged Tauri build for the memory gate. The release build has no profiling entry point
// and gets none: the environment sends it to temporary folders, its window is found, read and closed
// from outside, and its process tree is ended by process ID.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFile, spawn } = require('node:child_process');
const { readProcesses, stopTree, treeMembers, treeMemory } = require('./process-memory');
const { discard, SAMPLE_AFTER_MS } = require('./profile-run');

const TITLE = 'Token Huddle';
// Electron's profiler hides its widget when the cards have been drawn. `checkCards` proves that this
// build has drawn them well before this.
const HIDE_AFTER_MS = 20000;
const WEBVIEW = 'msedgewebview2.exe';

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** As the cards show the totals of the synthetic data, which are between 1,000 and 10 million. */
function compactNumber(n) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  return `${(n / 1e3).toFixed(n >= 1e5 ? 0 : 1)}k`;
}

/** Fills `root` with an empty home for every tool, WebView2's own folder and the profile. */
function profileFolder(root, { dataset, scenario, inherited = process.env }) {
  const env = Object.fromEntries(
    Object.entries(inherited).filter(([name]) => !/^(TOKEN_HUDDLE_|WEBVIEW2_)/i.test(name))
  );
  for (const [name, folder] of Object.entries({
    APPDATA: 'appdata',
    CLAUDE_CONFIG_DIR: 'claude',
    CODEX_HOME: 'codex',
    XDG_DATA_HOME: 'data',
    // Tauri puts this folder in the real %LOCALAPPDATA%, whatever APPDATA says, and two apps that
    // share it share a browser process, which is a child of only one of them.
    WEBVIEW2_USER_DATA_FOLDER: 'webview',
  })) {
    env[name] = path.join(root, folder);
    fs.mkdirSync(env[name]);
  }
  env.TOKEN_HUDDLE_LOCAL_ONLY = '1';
  const settingsFile = path.join(env.APPDATA, 'Token Huddle', 'settings.json');
  fs.mkdirSync(path.dirname(settingsFile));
  fs.writeFileSync(
    settingsFile,
    JSON.stringify({
      onboarded: true,
      checkUpdates: false,
      localOnly: true,
      compact: scenario === 'compact',
      instances: dataset.instances,
    })
  );
  return { env, settingsFile };
}

/** What is wrong with the cards the widget shows; empty when all are ok and exact. */
function cardProblems(snapshot, dataset) {
  const problems = [];
  const keys = snapshot.providers.map((card) => card.key).join();
  const expected = dataset.instances.map((item) => item.key).join();
  if (keys !== expected) problems.push(`The cards are ${keys}, not ${expected}`);
  for (const { key, expectedTokens } of dataset.manifest) {
    const card = snapshot.providers.find((item) => item.key === key);
    if (!card) continue;
    if (card.state !== 'ok') problems.push(`${key} is ${card.state}: ${card.message}`);
    // The Codex sample uses 25 % in the first account and 26 % in the second.
    const [shown, wanted] =
      expectedTokens === null
        ? [card.windows[0]?.usedPercent, 25 + Number(key.split('-')[1])]
        : [card.stats.find((item) => item.label === '30 days')?.value, compactNumber(expectedTokens)];
    if (shown !== wanted) problems.push(`${key} shows ${shown}, not ${wanted}`);
  }
  return problems;
}

/** Processes of an earlier look at the tree that still run (`now`) but are not in the `measured` tree. */
const escapedFrom = (earlier, now, measured) =>
  earlier.filter(
    (item) =>
      now.some((p) => p.pid === item.pid && p.started === item.started) && !measured.some((p) => p.pid === item.pid)
  );

/**
 * Why a sample does not count; empty when it does. `visible`: the widget before and after it, `null`
 * without a window. Hiding the widget closes its window, and WebView2 ends with the last window.
 */
function sampleProblems({ scenario, processes, escaped = [], visible, instances, dataset }) {
  const problems = [];
  const hasWindow = visible.some((state) => state !== null);
  if (hasWindow && !processes.some((item) => item.name.toLowerCase() === WEBVIEW))
    problems.push(`There is no ${WEBVIEW} in the process tree`);
  for (const { name, pid } of escaped)
    problems.push(`${name} (process ${pid}) left the process tree but is still running`);
  const expected = scenario !== 'hidden';
  if (visible.some((state) => (state === true) !== expected))
    problems.push(`The widget was ${expected ? 'hidden' : 'visible'} during the ${scenario} scenario`);
  if (JSON.stringify(instances.map((item) => item.key)) !== JSON.stringify(dataset.instances.map((item) => item.key)))
    problems.push('The build changed its list of cards, so it found more than the synthetic ones');
  return problems;
}

// ------------------------------------------------------------------ window

const WINDOWS = `
$ProgressPreference = 'SilentlyContinue'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Windows {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  public static List<IntPtr> Find(uint wanted, string title) {
    var found = new List<IntPtr>();
    EnumWindows((window, data) => {
      uint pid;
      GetWindowThreadProcessId(window, out pid);
      var text = new StringBuilder(256);
      GetWindowText(window, text, text.Capacity);
      if (pid == wanted && text.ToString() == title) found.Add(window);
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@
$found = [Windows]::Find(PID, 'TITLE')`;

function powershell(script) {
  const encoded = Buffer.from(script, 'utf16le').toString('base64');
  return new Promise((resolve, reject) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded],
      { windowsHide: true, timeout: 30000 },
      (error, stdout) => (error ? reject(error) : resolve(stdout.trim()))
    );
  });
}

const forWidget = (pid) => WINDOWS.replace('PID', String(pid)).replace('TITLE', TITLE);

/** `true` or `false`, or `null` while the app has no widget window. */
async function widgetVisible(pid) {
  const answer = await powershell(
    `${forWidget(pid)}\nif ($found.Count -eq 1) { [Windows]::IsWindowVisible($found[0]) } else { $found.Count }`
  );
  if (answer === '0') return null;
  if (!['True', 'False'].includes(answer)) throw new Error(`Expected one widget window, found ${answer}`);
  return answer === 'True';
}

/** Closing the widget (Alt+F4) hides it; the app stays in the tray, without a window. */
async function hideWidget(pid) {
  const WM_CLOSE = '0x10';
  await powershell(
    `${forWidget(pid)}\n$found | ForEach-Object { [void][Windows]::PostMessage($_, ${WM_CLOSE}, [IntPtr]::Zero, [IntPtr]::Zero) }`
  );
  for (let look = 0; look < 5; look++) if ((await widgetVisible(pid)) !== true) return;
  throw new Error('The widget did not hide');
}

// --------------------------------------------------------------------- run

/** Starts the build in a fresh profile, hands it to `use`, and ends it. */
async function withApp({ executable, dataset, scenario, browserArguments }, use) {
  const running = (await readProcesses()).find((item) => /^token-huddle.*\.exe$/i.test(item.name));
  // The app is a single instance: a second one ends at once and shows the first.
  if (running) throw new Error(`${running.name} (process ${running.pid}) is already running; close it first`);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'huddle-profile-run-'));
  let app;
  try {
    const { env, settingsFile } = profileFolder(root, { dataset, scenario });
    if (browserArguments) env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = browserArguments;
    const launched = Date.now();
    app = spawn(executable, [], { env, stdio: 'ignore' });
    const ended = new Promise((_resolve, reject) => {
      app.once('error', reject);
      app.once('exit', (status) => reject(new Error(`The Tauri build ended by itself with status ${status}`)));
    });
    return await Promise.race([use({ pid: app.pid, launched, env, settingsFile }), ended]);
  } finally {
    if (app?.pid && app.exitCode === null) {
      app.removeAllListeners('exit');
      await stopTree(app.pid);
    }
    discard(root);
  }
}

/** Asks until there is an answer. A probe can fail while the app is still starting. */
async function until(deadline, message, probe) {
  let failure;
  while (Date.now() < deadline) {
    try {
      const answer = await probe();
      if (answer) return answer;
    } catch (error) {
      failure = error;
    }
    await wait(200);
  }
  throw new Error(failure ? `${message}: ${failure.message}` : message);
}

/** One run: the outside memory sample, 60 s after launch. */
function tauriRun({ executable, dataset, scenario }) {
  return withApp({ executable, dataset, scenario }, async ({ pid, launched, settingsFile }) => {
    await until(launched + HIDE_AFTER_MS, 'The widget did not show', () => widgetVisible(pid));
    let earlier = [];
    if (scenario === 'hidden') {
      await wait(launched + HIDE_AFTER_MS - Date.now());
      earlier = treeMembers(await readProcesses(), pid);
      await hideWidget(pid);
    }
    // The look at the window takes a second or two and must be over before the sample.
    await wait(launched + SAMPLE_AFTER_MS - 8000 - Date.now());
    const before = await widgetVisible(pid);
    await wait(launched + SAMPLE_AFTER_MS - Date.now());
    const processes = await readProcesses();
    const external = { afterLaunchMs: Date.now() - launched, ...treeMemory(processes, pid) };
    const visible = [before, await widgetVisible(pid)];
    const { instances } = JSON.parse(fs.readFileSync(settingsFile, 'utf8'));
    const problems = sampleProblems({
      scenario,
      processes: external.processes,
      escaped: escapedFrom(earlier, processes, external.processes),
      visible,
      instances,
      dataset,
    });
    if (problems.length) throw new Error(problems.join('; '));
    return external;
  });
}

// ------------------------------------------------------------------- cards

/** Runs `expression` in the page through the DevTools protocol. */
function evaluate(url, expression) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    socket.onerror = () => reject(new Error('The DevTools connection failed'));
    socket.onopen = () =>
      socket.send(
        JSON.stringify({
          id: 1,
          method: 'Runtime.evaluate',
          params: { expression, awaitPromise: true, returnByValue: true },
        })
      );
    socket.onmessage = ({ data }) => {
      const { id, result, error } = JSON.parse(data);
      if (id !== 1) return;
      socket.close();
      if (error || result.exceptionDetails) reject(new Error('The page could not be read'));
      else resolve(result.result.value);
    };
  });
}

/**
 * Proves that the packaged build reads and draws all the synthetic cards with their exact totals.
 * It opens WebView2's DevTools port from the environment, so it is never part of a measured run.
 */
function checkCards({ executable, dataset }) {
  const browserArguments = '--remote-debugging-port=0 --remote-allow-origins=*';
  return withApp({ executable, dataset, scenario: 'full', browserArguments }, async ({ launched, env }) => {
    const portFile = path.join(env.WEBVIEW2_USER_DATA_FOLDER, 'EBWebView', 'DevToolsActivePort');
    const deadline = launched + 30000;
    const ask = async (what) => (await fetch(`http://127.0.0.1:${port}/json/${what}`)).json();
    const port = await until(deadline, 'WebView2 opened no DevTools port', () => {
      if (!fs.existsSync(portFile)) return null;
      return fs.readFileSync(portFile, 'utf8').split('\n')[0];
    });
    const page = await until(deadline, 'The widget page did not load', async () =>
      (await ask('list')).find((item) => item.type === 'page' && item.url.startsWith('http://tauri.localhost'))
    );
    const { snapshot, drawn } = await until(deadline, 'The cards were not drawn', async () => {
      const state = await evaluate(
        page.webSocketDebuggerUrl,
        `window.huddle?.get().then((snapshot) => ({ snapshot, drawn: document.querySelectorAll('#providers > *').length }))`
      );
      return state?.snapshot.ready && state.drawn && state;
    });
    const readyMs = Date.now() - launched;
    const problems = cardProblems(snapshot, dataset);
    if (drawn !== dataset.instances.length) problems.push(`The widget draws ${drawn} cards`);
    if (readyMs > HIDE_AFTER_MS) problems.push(`The cards needed ${readyMs} ms`);
    if (problems.length) throw new Error(problems.join('; '));
    return { cards: drawn, readyMs, webview2: (await ask('version')).Browser };
  });
}

module.exports = { profileFolder, cardProblems, escapedFrom, sampleProblems, tauriRun, checkCards };

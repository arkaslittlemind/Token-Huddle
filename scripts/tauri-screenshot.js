// Captures the Tauri widget to a PNG, then quits. The flags are those of scripts/screenshot.js:
//   npm run tauri:screenshot -- out.png                 (demo data)
//   npm run tauri:screenshot -- out.png --real          (your real data)
//   npm run tauri:screenshot -- out.png --settings      (also saves out-settings.png)
//   npm run tauri:screenshot -- out.png --theme=light --style=translucent --size=130
//                                                       (appearance; defaults: dark, solid, 100)
//   npm run tauri:screenshot -- out.png --view=compact  (compact widget; default: full)
//   npm run tauri:screenshot -- out.png --onboarding    (first-run welcome in out-settings.png)
// The capture itself is src-tauri/app/src/screenshot.rs, which only debug builds have.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

function plan(argv, { cwd, temp, env }) {
  const has = (name) => argv.includes(`--${name}`);
  const flag = (name, fallback) => argv.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3) ?? fallback;
  const out = path.resolve(cwd, argv.filter((arg) => !arg.startsWith('--')).at(-1) || 'screenshot.png');
  // Never your settings, and not the WebView2 folder of a running Token Huddle.
  const profile = path.join(temp, 'token-huddle-tauri-screenshot');
  const args = [`--screenshot=${out}`, `--screenshot-profile=${profile}`];
  if (has('settings') || has('onboarding'))
    args.push(`--screenshot-settings=${out.replace(/\.png$/i, '')}-settings.png`);
  return {
    args,
    profile,
    env: {
      ...env,
      WEBVIEW2_USER_DATA_FOLDER: path.join(profile, 'webview'),
      ...(!has('real') && { TOKEN_HUDDLE_DEMO: '1' }),
    },
    // Every run sets all of these, so one run's choice never leaks into the next. The app replaces
    // a value it does not know with the default.
    settings: {
      theme: flag('theme', 'dark'),
      style: flag('style', 'solid'),
      size: Number(flag('size', '100')),
      compact: flag('view') === 'compact',
      onboarded: !has('onboarding'),
    },
  };
}

function writeSettings(profile, settings) {
  const file = path.join(profile, 'settings.json');
  let saved = {};
  try {
    saved = JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch {
    /* first run */
  }
  fs.mkdirSync(profile, { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ ...saved, ...settings }, null, 2));
}

function main() {
  const { args, env, profile, settings } = plan(process.argv.slice(2), {
    cwd: process.cwd(),
    temp: os.tmpdir(),
    env: process.env,
  });
  writeSettings(profile, settings);
  const manifest = path.join(__dirname, '..', 'src-tauri', 'Cargo.toml');
  const { status, error } = spawnSync(
    'cargo',
    ['run', '--quiet', '--manifest-path', manifest, '-p', 'token-huddle', '--', ...args],
    { env, stdio: 'inherit' }
  );
  if (error) throw error;
  process.exitCode = status ?? 1;
}

if (require.main === module) main();

module.exports = { plan, writeSettings };

// The `window.huddle` API on Tauri, with the same names as src/main/preload.js.
// Under Electron the preload has already defined it, so this file does nothing.
// Commands are the IPC channel names with `:` and `-` as `_`
// (`huddle:get` is `huddle_get`); pushes arrive as events of the same name.
(() => {
  const tauri = window.__TAURI__;
  if (window.huddle || !tauri) return;
  const { invoke } = tauri.core;
  const on = (name, callback) => tauri.event.listen(name, (event) => callback(event.payload));
  const command = (channel) => channel.replace(/[:-]/g, '_');
  const call =
    (channel, ...names) =>
    (...args) =>
      invoke(command(channel), Object.fromEntries(names.map((name, i) => [name, args[i]])));

  window.huddle = {
    // widget
    get: call('huddle:get'),
    refresh: call('huddle:refresh'),
    resize: call('huddle:resize', 'height'),
    hide: call('huddle:hide'),
    toggleCompact: call('huddle:toggle-compact'),
    menu: call('huddle:menu'),
    openSettings: call('huddle:open-settings'),
    onUpdate: (callback) => on('huddle:update', callback),

    // settings window; each call resolves to { ok, error? }
    settings: {
      get: call('settings:get'),
      setEnabled: call('settings:set-enabled', 'key', 'enabled'),
      setAlerts: call('settings:set-alerts', 'key', 'on'),
      setThresholds: call('settings:set-thresholds', 'values'),
      move: call('settings:move', 'key', 'direction'),
      remove: call('settings:remove', 'key'),
      pickFolder: call('settings:pick-folder'),
      add: call('settings:add', 'account'),
      connect: call('settings:connect', 'key'),
      disconnect: call('settings:disconnect', 'key'),
      link: call('settings:link', 'key'),
      finishOnboarding: call('settings:finish-onboarding'),
      setCheckUpdates: call('settings:set-check-updates', 'on'),
      checkForUpdates: call('settings:check-updates'),
      updateAction: call('settings:update-action'),
      onUpdate: (callback) => on('settings:update', callback),
    },
  };

  // The header drags the frameless window, as Electron's drag region does; its buttons do not.
  window.addEventListener('mousedown', (event) => {
    if (event.button !== 0 || !event.target.closest('#bar') || event.target.closest('button')) return;
    tauri.window.getCurrentWindow().startDragging();
  });
})();

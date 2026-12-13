const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const FIELDS = ["interval", "jitter", "button", "kind", "stop", "stop-clicks", "stop-duration"];
const PERMISSION_LABELS = {
  Accessibility: "Accessibility",
  InputMonitoring: "Input Monitoring",
};

let settings = null;
let capabilities = null;
let active = false;
let capturingHotkey = false;
let pollTimer = null;
let permissionTimer = null;

function show(screen) {
  for (const id of ["loading", "error-screen", "permission-screen", "main"]) {
    $(id).hidden = id !== screen;
  }
}

function setMessage(id, text) {
  $(id).textContent = text || "";
  $(id).hidden = !text;
}

async function boot() {
  let init;
  try {
    init = await invoke("get_init");
  } catch (e) {
    $("error-message").textContent = String(e);
    show("error-screen");
    return;
  }
  clearInterval(pollTimer);
  clearInterval(permissionTimer);

  if (init.permissions !== "Granted") {
    showPermissions(init.permissions.Missing);
    permissionTimer = setInterval(recheckPermissions, 1000);
    return;
  }

  settings = init.settings;
  capabilities = init.capabilities;
  fillForm(init);
  show("main");
  pollTimer = setInterval(pollState, 100);
}

async function recheckPermissions() {
  try {
    const status = await invoke("recheck_permissions");
    if (status === "Granted") {
      clearInterval(permissionTimer);
      boot();
    } else {
      showPermissions(status.Missing);
    }
  } catch (e) {
    console.error(e);
  }
}

function showPermissions(missing) {
  const list = $("permission-list");
  list.replaceChildren(...missing.map(permissionCard));
  show("permission-screen");
}

function permissionCard(permission) {
  const card = document.createElement("div");
  card.className = "perm";
  const title = document.createElement("h2");
  card.append(title);

  if (permission === "InputGroup") {
    title.textContent = "Input group membership";
    card.insertAdjacentHTML(
      "beforeend",
      `<p>Auto Click sends clicks through a virtual input device and reads your keyboard for the Toggle Hotkey. Both need membership of the <code>input</code> group.</p>
       <p>1. Add yourself to the group:</p>
       <pre>sudo usermod -aG input $USER</pre>
       <p>2. Allow access to <code>/dev/uinput</code> by putting this line in <code>/etc/udev/rules.d/99-uinput.rules</code>:</p>
       <pre>KERNEL=="uinput", GROUP="input", MODE="0660"</pre>
       <p>3. Log out and back in.</p>
       <p><strong>Note:</strong> this lets Auto Click read every key you press, not just the Toggle Hotkey.</p>`,
    );
    return card;
  }

  const label = PERMISSION_LABELS[permission] || permission;
  title.textContent = label;
  const text = document.createElement("p");
  text.textContent = `Grant Auto Click the ${label} permission in System Settings, then come back here.`;
  const button = document.createElement("button");
  button.textContent = "Open System Settings";
  button.addEventListener("click", () => {
    invoke("open_permission_settings", { permission }).catch((e) => {
      text.textContent = String(e);
    });
  });
  card.append(text, button);
  return card;
}

function fillForm(init) {
  const s = init.settings;
  $("interval").value = s.interval_ms;
  $("jitter").value = s.jitter_ms;
  $("button").value = s.button;
  $("kind").value = s.kind;
  $("stop").value = s.stop;
  $("stop-clicks").value = s.stop_clicks;
  $("stop-duration").value = s.stop_duration_secs;
  document.querySelector(`input[name="target"][value="${s.target}"]`).checked = true;

  const hasFixedPoint = init.capabilities.fixed_point;
  $("target-fixed").disabled = !hasFixedPoint;
  $("pick-point").disabled = !hasFixedPoint;
  $("fixed-point-note").hidden = hasFixedPoint;
  $("wayland-note").hidden = init.capabilities.pointer_position;
  showFixedPoint(s.fixed_point);

  $("hotkey-label").textContent = init.hotkey_label;
  setMessage("hotkey-error", init.hotkey_error && `Toggle Hotkey unavailable: ${init.hotkey_error}`);
  refreshConditionalRows();
}

function showFixedPoint(point) {
  $("fixed-point-text").textContent = point
    ? `x ${Math.round(point.x)}, y ${Math.round(point.y)}`
    : "not picked";
}

async function pickPoint() {
  const button = $("pick-point");
  button.disabled = true;
  setMessage("form-error", "");
  try {
    const point = await invoke("pick_fixed_point");
    if (point) {
      settings = { ...settings, fixed_point: point };
      showFixedPoint(point);
      clearTimeout(pushTimer);
      await pushConfig();
    }
  } catch (e) {
    setMessage("form-error", String(e));
  } finally {
    button.disabled = !capabilities.fixed_point;
  }
}

function refreshConditionalRows() {
  $("stop-clicks-row").hidden = $("stop").value !== "AfterClicks";
  $("stop-duration-row").hidden = $("stop").value !== "AfterDuration";
  const interval = Number($("interval").value);
  $("interval-warning").hidden = !(interval >= 1 && interval < 10);
}

function readForm() {
  const wholeNumber = (id) => Math.round(Number($(id).value));
  return {
    ...settings,
    interval_ms: wholeNumber("interval"),
    jitter_ms: wholeNumber("jitter"),
    button: $("button").value,
    kind: $("kind").value,
    target: document.querySelector('input[name="target"]:checked').value,
    stop: $("stop").value,
    stop_clicks: wholeNumber("stop-clicks"),
    stop_duration_secs: wholeNumber("stop-duration"),
  };
}

let pushTimer = null;
function onFormChange() {
  refreshConditionalRows();
  clearTimeout(pushTimer);
  pushTimer = setTimeout(pushConfig, 150);
}

async function pushConfig() {
  const next = readForm();
  if (!(next.interval_ms >= 1)) return setMessage("form-error", "Interval must be at least 1 ms.");
  if (!(next.jitter_ms >= 0)) return setMessage("form-error", "Jitter can't be negative.");
  try {
    await invoke("set_config", { settings: next });
    settings = next;
    setMessage("form-error", "");
  } catch (e) {
    setMessage("form-error", String(e));
  }
}

async function toggleRun() {
  setMessage("run-error", "");
  try {
    if (active) {
      await invoke("stop");
    } else {
      clearTimeout(pushTimer);
      await pushConfig();
      await invoke("start");
    }
  } catch (e) {
    setMessage("run-error", String(e));
  }
}

let polling = false;
async function pollState() {
  if (polling) return;
  polling = true;
  try {
    renderStatus(await invoke("get_state"));
  } catch (e) {
    console.error(e);
  } finally {
    polling = false;
  }
}

function renderStatus(s) {
  active = s.phase === "counting_down" || s.phase === "running";
  const clicks = `${s.clicks} click${s.clicks === 1 ? "" : "s"}`;
  const [text, detail] = {
    idle: ["Idle", ""],
    counting_down: [`Starting in ${s.remaining_secs.toFixed(1)}s`, "Move the pointer where you want to click."],
    running: ["Running", clicks],
    stopped: ["Stopped", `${s.reason} · ${clicks}`],
  }[s.phase];
  $("status").dataset.phase = s.phase;
  $("status-text").textContent = text;
  $("status-detail").textContent = detail;
  $("toggle").textContent = s.phase === "counting_down" ? "Cancel" : active ? "Stop" : "Start";
  $("form").disabled = active;
}

function captureHotkey(event) {
  if (!capturingHotkey) return;
  event.preventDefault();
  event.stopPropagation();
  if (/^(Control|Alt|Shift|Meta|OS)(Left|Right)$/.test(event.code)) return;
  if (event.code === "Escape") return endHotkeyCapture();
  invoke("set_hotkey", {
    code: event.code,
    ctrl: event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
    meta: event.metaKey,
  })
    .then((label) => {
      $("hotkey-label").textContent = label;
      setMessage("hotkey-error", "");
      endHotkeyCapture();
    })
    .catch((e) => {
      setMessage("hotkey-error", String(e));
      endHotkeyCapture();
    });
}

function beginHotkeyCapture() {
  capturingHotkey = true;
  setMessage("hotkey-error", "");
  $("hotkey-change").textContent = "Press a key…";
  $("hotkey-hint").textContent = "F1–F24, or a letter/digit with Ctrl, Alt, Shift or Meta. Esc cancels.";
  $("hotkey-hint").hidden = false;
}

function endHotkeyCapture() {
  capturingHotkey = false;
  $("hotkey-change").textContent = "Change";
  $("hotkey-hint").hidden = true;
}

for (const id of FIELDS) $(id).addEventListener("input", onFormChange);
for (const radio of document.querySelectorAll('input[name="target"]')) {
  radio.addEventListener("change", onFormChange);
}
$("toggle").addEventListener("click", toggleRun);
$("pick-point").addEventListener("click", pickPoint);
$("hotkey-change").addEventListener("click", beginHotkeyCapture);
window.addEventListener("keydown", captureHotkey, true);

boot();

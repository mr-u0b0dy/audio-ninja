// Audio Ninja GUI - Frontend Application
// Talks to the daemon's HTTP API. Runs in the Tauri webview, or in a plain
// browser for preview (start the daemon with --allow-origin for that).
const { invoke } = window.__TAURI__?.core ?? { invoke: async (cmd) => { throw new Error(cmd + ' needs the desktop app'); } };

const DAEMON_API = 'http://127.0.0.1:8080/api/v1';

// ===== API token =====
// The daemon asks for its token from other devices, and from this computer
// only when started with --require-token-for-loopback. Kept on this machine.
const TOKEN_KEY = 'audioNinjaToken';
let daemonNeedsToken = false;

function apiToken() {
    try { return localStorage.getItem(TOKEN_KEY) || ''; } catch { return ''; }
}

function authHeaders(headers = {}) {
    const token = apiToken();
    return token ? { ...headers, Authorization: `Bearer ${token}` } : headers;
}

function noteAuth(res) {
    daemonNeedsToken = res.status === 401;
}

// ===== State =====
const appState = {
    daemon_connected: false,
    playback_state: 'idle',          // 'playing' | 'paused' | 'idle', synced from the daemon
    input_devices: [],
    current_input: null,
    sinks: [],                       // GET /sinks .sinks
    activeSinks: [],                 // GET /sinks .active
    defaultSink: null,
    engineLayout: null,              // GET /layout (null when none)
    routing: null,                   // GET /routing
    routingDirty: false,
    toneSpeaker: null,
    speakerLevels: [],
    processing: null,
    lastSync: {},
    lastError: undefined,           // undefined until the first status read
    playback_total_samples: 0,
    playback_total_duration: 0,
    eventsLive: false,               // the daemon's event stream is open: no polling
};
let restored = {};

// Preview positions for presets that are not applied yet (azimuth/elevation in degrees).
const LAYOUT_PRESETS = {
    'stereo': { name: '2.0 stereo', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0}] },
    '2.1':    { name: '2.1', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'LFE',az:0,el:0,lfe:true}] },
    '3.1':    { name: '3.1', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true}] },
    'quad':   { name: '4.0 quad', speakers: [{n:'FL',az:-45,el:0},{n:'FR',az:45,el:0},{n:'RL',az:-135,el:0},{n:'RR',az:135,el:0}] },
    '5.1':    { name: '5.1 surround', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true},{n:'SL',az:-110,el:0},{n:'SR',az:110,el:0}] },
    '5.1.2':  { name: '5.1.2', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true},{n:'SL',az:-110,el:0},{n:'SR',az:110,el:0},{n:'TFL',az:-45,el:45},{n:'TFR',az:45,el:45}] },
    '7.1':    { name: '7.1 surround', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true},{n:'SL',az:-90,el:0},{n:'SR',az:90,el:0},{n:'BL',az:-135,el:0},{n:'BR',az:135,el:0}] },
    '7.1.4':  { name: '7.1.4 immersive', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true},{n:'SL',az:-90,el:0},{n:'SR',az:90,el:0},{n:'BL',az:-135,el:0},{n:'BR',az:135,el:0},{n:'TFL',az:-45,el:45},{n:'TFR',az:45,el:45},{n:'TBL',az:-135,el:45},{n:'TBR',az:135,el:45}] },
    '9.1.6':  { name: '9.1.6 immersive', speakers: [{n:'FL',az:-30,el:0},{n:'FR',az:30,el:0},{n:'C',az:0,el:0},{n:'LFE',az:0,el:0,lfe:true},{n:'WL',az:-60,el:0},{n:'WR',az:60,el:0},{n:'SL',az:-90,el:0},{n:'SR',az:90,el:0},{n:'BL',az:-135,el:0},{n:'BR',az:135,el:0},{n:'TFL',az:-45,el:45},{n:'TFR',az:45,el:45},{n:'TSL',az:-90,el:45},{n:'TSR',az:90,el:45},{n:'TBL',az:-135,el:45},{n:'TBR',az:135,el:45}] },
};
const PRESET_ALIASES = { '2.0': 'stereo', '4.0': 'quad' };

const DRC_INFO = {
    '': 'Compression is off.',
    speech: 'For podcasts and audiobooks: 3:1 above −16 dB, 5 ms attack, 80 ms release.',
    music: 'For streaming and mixed content: 4:1 above −18 dB, 10 ms attack, 100 ms release.',
    cinema: 'For film: 2:1 above −14 dB, 20 ms attack, 150 ms release.',
};
const LOUDNESS_INFO = {
    '': 'Loudness normalisation is off.',
    television: 'Broadcast TV and streaming video.',
    streaming_music: 'Music streaming services.',
    film_theatrical: 'Cinema distribution.',
    film_home: 'Home video and streaming films.',
    custom: 'Your own integrated loudness target.',
};
const MODE_HELP = {
    file: 'Play audio from a loaded file.',
    stream: 'Play live audio: choose the device under Input and click Play this input.',
    mixed: 'Playing a file and a live input together is not supported yet; the file plays alone.',
};

// ===== Daemon helpers =====
async function readError(res, path) {
    try {
        const body = await res.json();
        if (body && body.error) return body.error;
    } catch { /* not JSON */ }
    return `${path} returned ${res.status}`;
}

async function daemonGet(path) {
    const res = await fetch(`${DAEMON_API}${path}`, { headers: authHeaders(), signal: AbortSignal.timeout(3000) });
    noteAuth(res);
    if (!res.ok) throw new Error(await readError(res, path));
    return res.json();
}

async function daemonPost(path, body) {
    const res = await fetch(`${DAEMON_API}${path}`, {
        method: 'POST',
        headers: authHeaders(body !== undefined ? { 'Content-Type': 'application/json' } : {}),
        body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    noteAuth(res);
    if (!res.ok) throw new Error(await readError(res, path));
    const text = await res.text();
    try { return text ? JSON.parse(text) : null; } catch { return null; }
}

// ===== Initialization =====
document.addEventListener('DOMContentLoaded', () => {
    loadState();
    setupViewNavigation();
    setupEventListeners();
    setupKeyboardShortcuts();
    setupDragDrop();
    setupMeterBridge();
    applyRestoredState();
    document.fonts.ready.then(() => { readTheme(); redrawCanvasesIn(currentView); });
    new ResizeObserver(() => requestAnimationFrame(() => redrawCanvasesIn(currentView)))
        .observe(document.querySelector('.workspace'));
    startStatusPolling();
    checkDaemonConnection();
    requestAnimationFrame(renderMeters);
});

// Everything that comes from the daemon, loaded once connected (and on reconnect).
async function loadFromDaemon() {
    await Promise.allSettled([
        loadDevices(),
        loadSinks(),
        loadProcessing(),
        loadLayoutAndRouting(),
        loadConfigView(),
        updatePlaybackStatus(),
        updateStats(),
    ]);
}

// ===== Views =====
const VIEWS = ['monitor', 'sources', 'processing', 'speakers', 'calibration'];
const LEGACY_TAB_TO_VIEW = { status: 'monitor', stats: 'monitor', config: 'processing', io: 'sources', transport: 'sources', layout: 'speakers', calibration: 'calibration' };
let currentView = 'monitor';

function showView(name, { focus = false } = {}) {
    if (!VIEWS.includes(name)) name = 'monitor';
    currentView = name;
    document.querySelectorAll('.rail-btn').forEach(b => {
        const on = b.dataset.view === name;
        b.classList.toggle('is-active', on);
        b.setAttribute('aria-selected', String(on));
        b.tabIndex = on ? 0 : -1;
        if (on && focus) b.focus();
    });
    document.querySelectorAll('.view').forEach(v => v.classList.toggle('is-active', v.id === 'view-' + name));
    redrawCanvasesIn(name);
    if (name === 'calibration') loadCalibrationStatus();
    saveState();
}

function setupViewNavigation() {
    const rail = document.querySelector('.rail');
    rail.querySelectorAll('.rail-btn').forEach(btn => btn.addEventListener('click', () => showView(btn.dataset.view)));
    rail.addEventListener('keydown', (e) => {
        const i = VIEWS.indexOf(currentView);
        let next = null;
        if (e.key === 'ArrowDown' || e.key === 'ArrowRight') next = VIEWS[(i + 1) % VIEWS.length];
        else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') next = VIEWS[(i - 1 + VIEWS.length) % VIEWS.length];
        else if (e.key === 'Home') next = VIEWS[0];
        else if (e.key === 'End') next = VIEWS[VIEWS.length - 1];
        if (next) { e.preventDefault(); e.stopPropagation(); showView(next, { focus: true }); }
    });
}

// ===== Keyboard Shortcuts =====
function setupKeyboardShortcuts() {
    document.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'o') {
            e.preventDefault();
            selectAudioFile();
            return;
        }
        if (e.target.closest('input, select, textarea, [contenteditable]')) return;
        if (e.key === ' ') {
            if (e.target.closest('button, a, canvas')) return;   // Space activates the focused control
            e.preventDefault();
            if (appState.playback_state === 'playing') transportPause(); else transportPlay();
        } else if (e.key === 'Escape') {
            transportStop();
        } else if (/^[1-5]$/.test(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey) {
            showView(VIEWS[+e.key - 1]);
        }
    });
}

// ===== Drag & Drop (Tauri 2 native file drop) =====
function setupDragDrop() {
    const wv = window.__TAURI__?.webview?.getCurrentWebview?.();
    if (!wv) return;   // browser preview
    const overlay = document.createElement('div');
    overlay.className = 'drop-overlay';
    overlay.textContent = 'Drop an audio file to load it';
    document.body.appendChild(overlay);
    wv.onDragDropEvent(({ payload }) => {
        overlay.classList.toggle('active', payload.type === 'enter' || payload.type === 'over');
        if (payload.type === 'drop' && payload.paths?.length) {
            document.getElementById('audioFile').value = payload.paths[0];
            loadAudioFile(payload.paths[0]);
        }
    });
}

// ===== localStorage (UI-only state; the daemon keeps the real setup) =====
function saveState() {
    const persist = {
        activeView: currentView,
        inputDevice: appState.current_input,
        layoutPreset: document.getElementById('layoutPreset')?.value,
    };
    try { localStorage.setItem('audioNinjaState', JSON.stringify(persist)); } catch { /* storage full or blocked */ }
}

function loadState() {
    try {
        restored = JSON.parse(localStorage.getItem('audioNinjaState')) || {};
        if (restored.inputDevice) appState.current_input = restored.inputDevice;
    } catch { restored = {}; }
}

function applyRestoredState() {
    if (restored.layoutPreset && LAYOUT_PRESETS[restored.layoutPreset]) {
        document.getElementById('layoutPreset').value = restored.layoutPreset;
    }
    showView(restored.activeView || LEGACY_TAB_TO_VIEW[restored.activeTab] || 'monitor');
    renderLayout();
}

// ===== Event Listeners =====
function setTokenStatus() {
    const el = document.getElementById('apiTokenStatus');
    if (!el) return;
    if (daemonNeedsToken) {
        el.textContent = apiToken() ? 'The daemon refused this token.' : 'The daemon asks for its token.';
    } else {
        el.textContent = apiToken() ? 'Token saved on this computer.' : 'No token saved (none needed so far).';
    }
}

function setupTokenField() {
    const input = document.getElementById('apiToken');
    if (!input) return;
    input.value = apiToken();
    document.getElementById('apiTokenSave').addEventListener('click', () => {
        const token = input.value.trim();
        try {
            if (token) localStorage.setItem(TOKEN_KEY, token);
            else localStorage.removeItem(TOKEN_KEY);
        } catch { /* storage blocked */ }
        daemonNeedsToken = false;
        setTokenStatus();
        connectionRetryDelay = 1000;
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
        checkDaemonConnection();
    });
    setTokenStatus();
}

function setupEventListeners() {
    setupTokenField();
    // Processing: applied as you change it
    document.getElementById('drcPreset').addEventListener('change', () => applyProcessing());
    document.getElementById('loudnessTarget').addEventListener('change', () => applyProcessing());
    document.getElementById('loudnessCustom').addEventListener('change', () => applyProcessing());
    document.getElementById('headroomDb').addEventListener('input', (e) => {
        document.getElementById('headroomDbValue').textContent = parseFloat(e.target.value).toFixed(1) + ' dB';
        applyProcessing({ debounce: true });
    });
    document.getElementById('binauralEnabled').addEventListener('change', () => applyProcessing());
    document.getElementById('volumeDb').addEventListener('input', (e) => {
        document.getElementById('volumeDbValue').textContent = fmtVolume(parseFloat(e.target.value));
        applyProcessing({ debounce: true });
    });
    document.getElementById('resetBtn').addEventListener('click', resetProcessing);

    // Sources
    document.getElementById('refreshDevicesBtn').addEventListener('click', async () => {
        await Promise.allSettled([loadDevices({ userInitiated: true }), loadSinks()]);
    });
    document.getElementById('inputDevice').addEventListener('change', selectInputDevice);
    document.getElementById('inputSource').addEventListener('change', selectInputDevice);
    document.getElementById('playInputBtn').addEventListener('click', playInput);
    document.getElementById('defaultSink').addEventListener('change', selectDefaultSink);
    document.getElementById('selectFileBtn').addEventListener('click', selectAudioFile);
    document.getElementById('transportMode').addEventListener('change', setTransportMode);

    // Transport
    document.getElementById('playBtn').addEventListener('click', transportPlay);
    document.getElementById('pauseBtn').addEventListener('click', transportPause);
    document.getElementById('stopBtn').addEventListener('click', transportStop);

    const seekSlider = document.getElementById('seekSlider');
    seekSlider.addEventListener('pointerdown', () => { isSeeking = true; });
    seekSlider.addEventListener('input', () => {
        if (appState.playback_total_duration) {
            const pos = (seekSlider.value / 1000) * appState.playback_total_duration;
            document.getElementById('playbackPosition').textContent = formatTime(pos);
        }
    });
    seekSlider.addEventListener('change', () => {
        isSeeking = false;
        if (appState.playback_total_samples) {
            seekToPosition(Math.round((seekSlider.value / 1000) * appState.playback_total_samples));
        }
    });

    // Speakers
    document.getElementById('layoutPreset').addEventListener('change', () => { renderLayout(); saveState(); });
    document.getElementById('applyLayoutBtn').addEventListener('click', applyLayout);
    document.getElementById('savePresetCopyBtn').addEventListener('click', savePresetCopy);
    document.getElementById('saveCurrentLayoutBtn').addEventListener('click', () => saveLayout({}));
    document.getElementById('importLayoutBtn').addEventListener('click', () => document.getElementById('importLayoutFile').click());
    document.getElementById('importLayoutFile').addEventListener('change', importLayoutFile);
    document.getElementById('routingSaveBtn').addEventListener('click', saveRouting);
    document.getElementById('routingAutoBtn').addEventListener('click', useAutoRouting);
    document.getElementById('toneOffBtn').addEventListener('click', () => setTestTone(null));

    // Calibration
    document.getElementById('sweepDuration').addEventListener('input', (e) => {
        document.getElementById('sweepDurationValue').textContent = parseFloat(e.target.value).toFixed(1) + ' s';
    });
    document.getElementById('sweepLevel').addEventListener('input', (e) => {
        document.getElementById('sweepLevelValue').textContent = `${e.target.value.replace('-', '−')} dBFS`;
    });
    document.getElementById('startCalBtn').addEventListener('click', startCalibration);
    document.getElementById('stopCalBtn').addEventListener('click', stopCalibration);
    document.getElementById('applyCalBtn').addEventListener('click', applyCalibration);
    document.getElementById('exportFilterBtn').addEventListener('click', exportCalibration);
    document.getElementById('copyExportBtn').addEventListener('click', copyExport);
    document.getElementById('calResponseSpeaker').addEventListener('change', drawResponseCanvas);
}

// ===== Daemon Connection with Retry =====
let connectionRetryDelay = 1000;
const MAX_RETRY_DELAY = 30000;
let reconnectTimer = null;

async function checkDaemonConnection() {
    const dot = document.getElementById('connDot');
    const text = document.getElementById('connText');
    const daemonEl = document.getElementById('statusDaemon');
    try {
        const data = await daemonGet('/status');
        const wasConnected = appState.daemon_connected;
        appState.daemon_connected = true;
        connectionRetryDelay = 1000;
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
        dot.className = 'conn-dot conn-online';
        text.textContent = 'Connected';
        setTokenStatus();
        text.title = 'Daemon v' + data.version;
        daemonEl.textContent = 'Connected (v' + data.version + ')';
        uptimeBase = { secs: data.uptime_secs, at: Date.now() };
        showUptime();
        document.getElementById('meterBridge').classList.remove('is-offline');
        // Read everything first, then let events take over, so an older
        // reply can't land on top of a newer event.
        if (!wasConnected) loadFromDaemon().finally(openEventStream);
        else openEventStream();
    } catch {
        appState.daemon_connected = false;
        daemonEl.textContent = 'Disconnected';
        silenceMeters();
        document.getElementById('meterBridge').classList.add('is-offline');
        setTokenStatus();
        if (daemonNeedsToken) {
            // Retrying won't help until the token is entered.
            dot.className = 'conn-dot conn-offline';
            text.textContent = 'Needs token';
            daemonEl.textContent = 'Needs the API token';
            return;
        }
        if (connectionRetryDelay >= MAX_RETRY_DELAY) {
            dot.className = 'conn-dot conn-offline';
            text.textContent = 'Offline';
        } else {
            dot.className = 'conn-dot conn-retry';
            text.textContent = `Reconnecting in ${Math.round(connectionRetryDelay / 1000)}s`;
        }
        if (!reconnectTimer) {
            reconnectTimer = setTimeout(() => { reconnectTimer = null; checkDaemonConnection(); }, connectionRetryDelay);
            connectionRetryDelay = Math.min(connectionRetryDelay * 2, MAX_RETRY_DELAY);
        }
    }
}

// Uptime from the last status read, counted on locally while events flow.
let uptimeBase = null;
function showUptime() {
    if (!uptimeBase) return;
    const secs = uptimeBase.secs + Math.floor((Date.now() - uptimeBase.at) / 1000);
    document.getElementById('statusUptime').textContent = formatUptime(secs);
}

function formatUptime(secs) {
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = secs % 60;
    if (h > 0) return `${h}h ${m}m`;
    if (m > 0) return `${m}m ${s}s`;
    return `${s}s`;
}

// ===== Feedback =====
function setStatusIndicator(id, active, onText, offText) {
    const el = document.getElementById(id);
    if (!el) return;
    el.textContent = active ? onText : offText;
    el.classList.toggle('status-on', active);
    el.classList.toggle('status-off', !active);
}

function showToast(message, type = 'success') {
    let container = document.getElementById('toastContainer');
    if (!container) {
        container = document.createElement('div');
        container.id = 'toastContainer';
        container.className = 'toast-container';
        container.setAttribute('role', 'status');
        document.body.appendChild(container);
    }
    const toast = document.createElement('div');
    toast.className = 'toast toast-' + type;
    toast.textContent = message;
    toast.addEventListener('click', () => toast.remove());
    container.appendChild(toast);
    setTimeout(() => toast.remove(), type === 'error' ? 6000 : 3000);
}

function showResult(message, type = 'success', { silent = false } = {}) {
    if (silent && type !== 'error') return;
    showToast(message, type);
}

function clearChildren(el) { while (el.firstChild) el.removeChild(el.firstChild); }

function cell(text, className) {
    const td = document.createElement('td');
    td.textContent = text;
    if (className) td.className = className;
    return td;
}

function emptyRow(tbody, cols, text) {
    clearChildren(tbody);
    const tr = document.createElement('tr');
    const td = cell(text, 'empty');
    td.colSpan = cols;
    tr.appendChild(td);
    tbody.appendChild(tr);
}

function fmtMs(v, digits = 1) {
    return Number.isFinite(v) ? v.toFixed(digits) + ' ms' : '—';
}

// ===== Input devices =====
async function loadDevices({ userInitiated = false } = {}) {
    try {
        const data = await daemonGet('/input/devices');
        appState.input_devices = Array.isArray(data) ? data : (data.devices || []);
        updateInputDeviceList();
        populateCalMicDevices();
        showResult('Devices refreshed', 'success', { silent: !userInitiated });
    } catch (error) {
        showResult('Could not load input devices: ' + error.message, userInitiated ? 'error' : 'warning', { silent: !userInitiated });
    }
}

function updateInputDeviceList() {
    const select = document.getElementById('inputDevice');
    clearChildren(select);
    if (appState.input_devices.length === 0) {
        select.appendChild(new Option('No input devices found', ''));
        updateInputInfo(null);
        return;
    }
    appState.input_devices.forEach(device => {
        const option = new Option(device.name + (device.available === false ? ' (unavailable)' : ''), device.id);
        option.disabled = device.available === false;
        select.appendChild(option);
    });
    const current = appState.input_devices.find(d => d.id === appState.current_input) || appState.input_devices[0];
    select.value = current.id;
    updateInputInfo(current);
}

function updateInputInfo(device) {
    document.getElementById('inputChannels').textContent = device ? (device.max_channels || 2) : '—';
    document.getElementById('inputSampleRate').textContent = device ? (device.default_sample_rate || 48000) + ' Hz' : '—';
    document.getElementById('inputType').textContent = device ? (device.device_type || 'unknown') : '—';
    document.getElementById('inputAvailability').className =
        'io-availability' + (device ? (device.available !== false ? ' available' : ' unavailable') : '');
}

function populateCalMicDevices() {
    const select = document.getElementById('calMicDevice');
    clearChildren(select);
    select.appendChild(new Option('System default input', ''));
    appState.input_devices.forEach(d => select.appendChild(new Option(d.name, d.id)));
}

async function selectInputDevice() {
    const deviceId = document.getElementById('inputDevice').value;
    const sourceType = document.getElementById('inputSource').value;
    const device = appState.input_devices.find(d => d.id === deviceId);
    updateInputInfo(device);
    try {
        await daemonPost('/input/select', { source_id: deviceId, source: sourceType });
        appState.current_input = deviceId;
        setStatusIndicator('inputStatus', true, 'Using ' + (device ? device.name : deviceId), 'No input selected');
        saveState();
    } catch (error) {
        showResult('Could not select the input: ' + error.message, 'error');
    }
}

async function playInput() {
    const deviceId = document.getElementById('inputDevice').value;
    const btn = document.getElementById('playInputBtn');
    btn.disabled = true;
    try {
        const r = await daemonPost('/transport/load-input', { device: deviceId || null });
        await daemonPost('/transport/play');
        showResult('Playing ' + (r.device || 'the input'), 'success');
    } catch (error) {
        showResult('Could not play the input: ' + error.message, 'error');
    } finally {
        btn.disabled = false;
    }
}

// ===== Sinks (outputs) =====
async function loadSinks() {
    try {
        const data = await daemonGet('/sinks');
        const before = appState.sinks.map(s => s.id).join('|') + '/' + appState.activeSinks.map(s => s.id + s.channels).join('|');
        appState.sinks = data.sinks || [];
        appState.activeSinks = data.active || [];
        const after = appState.sinks.map(s => s.id).join('|') + '/' + appState.activeSinks.map(s => s.id + s.channels).join('|');
        // The wiring table lists outputs and their channels: redraw it when they change,
        // unless the user is mid-edit.
        const editing = document.getElementById('routingBody').contains(document.activeElement);
        if (before !== after && appState.routing && !appState.routingDirty && !editing) renderRouting();
        appState.defaultSink = data.default_sink || null;
        if (document.activeElement !== document.getElementById('defaultSink')) renderDefaultSink();
        renderActiveSinks();
    } catch (error) {
        console.warn('loadSinks', error);
    }
}

function sinkLabel(sink) {
    const label = sink.name === sink.id ? sink.id : `${sink.name} (${sink.id})`;
    return isStereoZone(sink) && !/stereo zone/i.test(label) ? `${label} · Stereo zone` : label;
}

// Stereo-zone sinks (HTTP streams, DLNA renderers) play a stereo downmix
// of the whole layout; they are not routed speaker by speaker.
function isStereoZone(sink) {
    return sink?.capabilities?.stereo_zone === true;
}

function renderDefaultSink() {
    const select = document.getElementById('defaultSink');
    clearChildren(select);
    if (appState.sinks.length === 0) {
        select.appendChild(new Option('No outputs found', ''));
    }
    appState.sinks.forEach(s => select.appendChild(new Option(sinkLabel(s), s.id)));
    if (appState.defaultSink) {
        if (!appState.sinks.some(s => s.id === appState.defaultSink)) {
            select.appendChild(new Option(appState.defaultSink + ' (not found)', appState.defaultSink));
        }
        select.value = appState.defaultSink;
    }
    const sink = appState.sinks.find(s => s.id === select.value);
    document.getElementById('sinkChannels').textContent = sink ? `${sink.channels} (up to ${sink.capabilities?.max_channels ?? sink.channels})` : '—';
    document.getElementById('sinkKind').textContent = sink ? sink.kind.replace(/_/g, ' ') + (isStereoZone(sink) ? ' · Stereo zone' : '') : '—';
    document.getElementById('sinkClock').textContent = sink ? sink.clock_domain : '—';
}

function renderActiveSinks() {
    const tbody = document.getElementById('activeSinksBody');
    if (appState.activeSinks.length === 0) {
        emptyRow(tbody, 5, 'None open. Outputs open when audio starts.');
        return;
    }
    clearChildren(tbody);
    appState.activeSinks.forEach(s => {
        const tr = document.createElement('tr');
        tr.appendChild(cell(s.id + (s.master ? ' (clock master)' : '')));
        tr.appendChild(cell(String(s.channels), 'num'));
        tr.appendChild(cell(fmtMs(s.total_latency_ms), 'num'));
        const timing = cell(fmtMs(s.timeline_error_ms, 2), 'num');
        if (s.slipped_frames) timing.title = `${s.slipped_frames} samples slipped to follow drift`;
        tr.appendChild(timing);
        tr.appendChild(cell(String(s.underruns), 'num'));
        tbody.appendChild(tr);
    });
}

async function selectDefaultSink() {
    const id = document.getElementById('defaultSink').value;
    if (!id) return;
    try {
        await daemonPost('/sinks/default', { sink_id: id });
        appState.defaultSink = id;
        showResult('Default output set to ' + id, 'success');
        await Promise.allSettled([loadSinks(), loadRouting()]);
    } catch (error) {
        showResult('Could not use that output: ' + error.message, 'error');
        renderDefaultSink();
    }
}

// ===== Saved setup =====
async function loadConfigView() {
    try {
        const data = await daemonGet('/config');
        document.getElementById('configPath').textContent = data.path || 'Not saved (daemon started with --no-config)';
        document.getElementById('configPersistent').textContent = data.persistent ? 'On' : 'Off';
        const warnings = data.warnings || [];
        const list = document.getElementById('configWarnings');
        clearChildren(list);
        warnings.forEach(w => {
            const li = document.createElement('li');
            li.textContent = w;
            list.appendChild(li);
        });
        document.getElementById('configNotice').hidden = warnings.length === 0;
    } catch (error) {
        console.warn('loadConfigView', error);
    }
}

// ===== Transport =====
async function selectAudioFile() {
    let filePath = null;
    if (window.__TAURI__) {
        try { filePath = await invoke('select_file'); } catch (error) {
            showResult('Could not open the file picker: ' + error, 'error');
            return;
        }
    } else {
        filePath = prompt('Path of an audio file on the daemon machine:');
    }
    if (filePath) {
        document.getElementById('audioFile').value = filePath;
        await loadAudioFile(filePath);
    }
}

async function loadAudioFile(filePath) {
    try {
        await daemonPost('/transport/load-file', { file_path: filePath });
        const name = filePath.split(/[\\/]/).pop();
        document.getElementById('currentFile').textContent = name;
        const bridgeFile = document.getElementById('bridgeFile');
        bridgeFile.textContent = name;
        bridgeFile.title = filePath;
        showResult('Loaded ' + name, 'success');
        await updatePlaybackStatus();
    } catch (error) {
        showResult('Could not load the file: ' + error.message, 'error');
    }
}

async function setTransportMode() {
    const mode = document.getElementById('transportMode').value;
    document.getElementById('transportModeHelp').textContent = MODE_HELP[mode] || '';
    try {
        await daemonPost('/transport/mode', { mode });
    } catch (error) {
        showResult('Could not change the mode: ' + error.message, 'error');
    }
}

async function transportPlay() {
    try {
        await daemonPost('/transport/play');
        appState.playback_state = 'playing';
        await updatePlaybackStatus();
    } catch (error) {
        showResult('Could not play: ' + error.message, 'error');
    }
}

async function transportPause() {
    try {
        await daemonPost('/transport/pause');
        appState.playback_state = 'paused';
        await updatePlaybackStatus();
        updateAudioLevels();
    } catch (error) {
        showResult('Could not pause: ' + error.message, 'error');
    }
}

async function transportStop() {
    try {
        await daemonPost('/transport/stop');
        appState.playback_state = 'idle';
        document.getElementById('seekSlider').value = 0;
        document.getElementById('playbackPosition').textContent = '0:00';
        await updatePlaybackStatus();
        updateAudioLevels();
    } catch (error) {
        showResult('Could not stop: ' + error.message, 'error');
    }
}

const MODE_LABELS = { FilePlayback: 'File', LiveStream: 'Live input', Mixed: 'File and live' };
const MODE_VALUES = { FilePlayback: 'file', LiveStream: 'stream', Mixed: 'mixed' };

let isSeeking = false;
async function updatePlaybackStatus() {
    try {
        renderPlaybackStatus(await daemonGet('/transport/playback-status'));
    } catch { /* daemon offline: the connection check reports it */ }
}

// Shows GET /transport/playback-status, or a `transport` event (same shape).
function renderPlaybackStatus(data) {
    const state = data.transport_state || 'Stopped';
    appState.playback_state = state === 'Playing' ? 'playing' : (state === 'Paused' ? 'paused' : 'idle');
    const playing = state === 'Playing';

    const stateEl = document.getElementById('playbackState');
    stateEl.textContent = state;
    stateEl.classList.toggle('is-playing', playing);
    document.getElementById('playBtn').classList.toggle('is-active', playing);
    setStatusIndicator('statusTransport', playing, state, state);
    document.getElementById('statusTransport').classList.toggle('is-playing', playing);

    const rate = data.sample_rate ? (data.sample_rate / 1000) + ' kHz' : '—';
    document.getElementById('playbackSampleRate').textContent = rate;
    document.getElementById('statusSampleRate').textContent = rate;
    document.getElementById('playbackMode').textContent = MODE_LABELS[data.mode] || data.mode || 'File';
    const modeSelect = document.getElementById('transportMode');
    if (MODE_VALUES[data.mode] && document.activeElement !== modeSelect) {
        modeSelect.value = MODE_VALUES[data.mode];
        document.getElementById('transportModeHelp').textContent = MODE_HELP[modeSelect.value];
    }

    if (data.live && !data.file) {
        const bridgeFile = document.getElementById('bridgeFile');
        const name = 'Live: ' + data.live.device;
        if (bridgeFile.textContent !== name) {
            bridgeFile.textContent = name;
            bridgeFile.title = name;
            document.getElementById('currentFile').textContent = name;
        }
    }

    if (data.file) {
        const bridgeFile = document.getElementById('bridgeFile');
        if (bridgeFile.title !== data.file) {
            const name = String(data.file).split(/[\\/]/).pop();
            bridgeFile.textContent = name;
            bridgeFile.title = data.file;
            document.getElementById('currentFile').textContent = name;
            document.getElementById('audioFile').value = data.file;
        }
    }

    if (data.total_samples > 0 && data.sample_rate) {
        const totalDuration = data.total_samples / data.sample_rate;
        const position = (data.position || 0) / data.sample_rate;
        if (!isSeeking) {
            document.getElementById('playbackPosition').textContent = formatTime(position);
            document.getElementById('seekSlider').value = Math.round((position / totalDuration) * 1000);
        }
        document.getElementById('playbackDuration').textContent = formatTime(totalDuration);
        appState.playback_total_duration = totalDuration;
        appState.playback_total_samples = data.total_samples;
    }
    if (Number.isFinite(data.underruns)) document.getElementById('statUnderruns').textContent = data.underruns;
    document.getElementById('statTimeline').textContent = fmtMs(data.timeline_error_ms, 2);
    // Report engine errors that happen while the GUI is open, not ones from before.
    if (appState.lastError !== undefined && data.last_error && data.last_error !== appState.lastError) {
        showResult(data.last_error, 'error');
    }
    appState.lastError = data.last_error;
}

function formatTime(secs) {
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return m + ':' + s.toString().padStart(2, '0');
}

async function seekToPosition(samplePosition) {
    try {
        await daemonPost('/transport/seek', { position: samplePosition });
        await updatePlaybackStatus();
    } catch (error) {
        showResult('Could not seek: ' + error.message, 'error');
    }
}

// ===== Processing =====
async function loadProcessing() {
    try {
        appState.processing = await daemonGet('/processing');
        renderProcessing();
    } catch (error) {
        console.warn('loadProcessing', error);
    }
}

function renderProcessing() {
    const p = appState.processing;
    if (!p) return;
    document.getElementById('drcPreset').value = p.drc || '';
    let loudness = '';
    if (typeof p.loudness === 'string') loudness = p.loudness;
    else if (p.loudness && p.loudness.custom) {
        loudness = 'custom';
        document.getElementById('loudnessCustom').value = p.loudness.custom.lufs;
    }
    document.getElementById('loudnessTarget').value = loudness;
    document.getElementById('headroomDb').value = p.headroom_db;
    document.getElementById('headroomDbValue').textContent = Number(p.headroom_db).toFixed(1) + ' dB';
    document.getElementById('binauralEnabled').checked = !!p.binaural;
    const volume = Number.isFinite(p.volume_db) ? p.volume_db : 0;
    document.getElementById('volumeDb').value = volume;
    document.getElementById('volumeDbValue').textContent = fmtVolume(volume);
    updateProcessingHelp();
}

function fmtVolume(db) {
    return db <= -80 ? 'Muted' : db.toFixed(1) + ' dB';
}

function updateProcessingHelp() {
    const drc = document.getElementById('drcPreset').value;
    const loudness = document.getElementById('loudnessTarget').value;
    document.getElementById('drcInfo').textContent = DRC_INFO[drc] || '';
    document.getElementById('loudnessInfo').textContent = LOUDNESS_INFO[loudness] || '';
    document.getElementById('loudnessCustomField').hidden = loudness !== 'custom';
}

function processingFromForm() {
    const loudnessValue = document.getElementById('loudnessTarget').value;
    let loudness = null;
    if (loudnessValue === 'custom') {
        loudness = { custom: { lufs: parseFloat(document.getElementById('loudnessCustom').value) } };
    } else if (loudnessValue) {
        loudness = loudnessValue;
    }
    return {
        drc: document.getElementById('drcPreset').value || null,
        loudness,
        headroom_db: parseFloat(document.getElementById('headroomDb').value),
        binaural: document.getElementById('binauralEnabled').checked,
        volume_db: parseFloat(document.getElementById('volumeDb').value),
        // Not on this page: keep what is set.
        spread: appState.processing?.spread,
    };
}

let processingTimer = null;
function applyProcessing({ debounce = false } = {}) {
    updateProcessingHelp();
    clearTimeout(processingTimer);
    processingTimer = setTimeout(sendProcessing, debounce ? 250 : 0);
}

async function sendProcessing() {
    const status = document.getElementById('processingStatus');
    try {
        appState.processing = await daemonPost('/processing', processingFromForm());
        status.textContent = 'Applied to the engine.';
    } catch (error) {
        status.textContent = 'Not applied: ' + error.message;
        showResult('Could not apply processing: ' + error.message, 'error');
        await loadProcessing();
    }
}

async function resetProcessing() {
    try {
        // Reset the processing, not the volume: a reset should not get louder.
        const volume_db = parseFloat(document.getElementById('volumeDb').value);
        appState.processing = await daemonPost('/processing', { volume_db });
        renderProcessing();
        document.getElementById('processingStatus').textContent = 'Reset to defaults.';
    } catch (error) {
        showResult('Could not reset processing: ' + error.message, 'error');
    }
}

// ===== Speaker layout =====
function engineLayoutKey() {
    if (!appState.engineLayout) return null;
    return PRESET_ALIASES[appState.engineLayout.name] || appState.engineLayout.name;
}

async function loadLayoutAndRouting() {
    try {
        appState.engineLayout = await daemonGet('/layout');
    } catch {
        appState.engineLayout = null;   // 404: no layout yet
    }
    const key = engineLayoutKey();
    document.getElementById('engineLayoutName').textContent = key ? (LAYOUT_PRESETS[key]?.name || key) : 'no layout';
    showEngineLayoutInPicker(key);
    renderLayout();
    await Promise.all([loadRouting(), loadSavedLayouts()]);
}

// A layout that is not a preset gets its own entry in the preset list, so it
// can be drawn like the others.
function showEngineLayoutInPicker(key) {
    const select = document.getElementById('layoutPreset');
    select.querySelector('option[data-engine]')?.remove();
    if (!key) return;
    if (!LAYOUT_PRESETS[key]) {
        const option = new Option(key + ' (in use)', key);
        option.dataset.engine = 'true';
        select.prepend(option);
    }
    select.value = key;
}

// ===== Saved layouts =====
async function loadSavedLayouts() {
    try {
        renderSavedLayouts(await daemonGet('/layouts'));
    } catch (error) {
        console.warn('loadSavedLayouts', error);
    }
}

function renderSavedLayouts({ layouts }) {
    const tbody = document.getElementById('savedLayoutsBody');
    if (layouts.length === 0) {
        emptyRow(tbody, 4, 'No saved layouts yet.');
        return;
    }
    clearChildren(tbody);
    layouts.forEach(l => {
        const tr = document.createElement('tr');
        tr.appendChild(cell(l.name, 'speaker-name'));
        tr.appendChild(cell(l.based_on || '—'));
        tr.appendChild(cell(l.speaker_count, 'num'));
        const td = document.createElement('td');
        const actions = document.createElement('div');
        actions.className = 'actions';
        const button = (text, label, onClick) => {
            const b = document.createElement('button');
            b.className = 'btn';
            b.textContent = text;
            b.setAttribute('aria-label', label);
            b.addEventListener('click', onClick);
            actions.appendChild(b);
            return b;
        };
        const use = button(l.active ? 'In use' : 'Use', `Use ${l.name}`, () => useSavedLayout(l));
        use.disabled = l.active;
        button('Export', `Export ${l.name}`, () => exportSavedLayout(l));
        button('Delete', `Delete ${l.name}`, () => deleteSavedLayout(l));
        td.appendChild(actions);
        tr.appendChild(td);
        tbody.appendChild(tr);
    });
}

async function useSavedLayout(l) {
    try {
        const now = await daemonPost(`/layouts/${l.id}/activate`);
        const missing = now?.needs_wiring || [];
        showResult(missing.length
            ? `Playing on ${l.name}. Not wired yet: ${missing.join(', ')}`
            : `Playing on ${l.name}`, 'success');
        await loadLayoutAndRouting();
    } catch (error) {
        showResult('Could not switch the layout: ' + error.message, 'error');
    }
}

// `body`: { preset } copies a preset, {} saves the layout in use.
async function saveLayout(body) {
    const field = document.getElementById('savedLayoutName');
    const name = field.value.trim();
    if (!name) {
        showResult('Give the layout a name first', 'error');
        field.focus();
        return;
    }
    try {
        await daemonPost('/layouts', { ...body, name });
        field.value = '';
        showResult('Saved ' + name, 'success');
        await loadLayoutAndRouting();
    } catch (error) {
        showResult('Could not save the layout: ' + error.message, 'error');
    }
}

function savePresetCopy() {
    const preset = document.getElementById('layoutPreset').value;
    if (!LAYOUT_PRESETS[preset]) {
        showResult('Pick a preset above first', 'error');
        return;
    }
    saveLayout({ preset });
}

async function exportSavedLayout(l) {
    try {
        const path = `/layouts/${l.id}/export`;
        const res = await fetch(`${DAEMON_API}${path}`, { headers: authHeaders() });
        noteAuth(res);
        if (!res.ok) throw new Error(await readError(res, path));
        const url = URL.createObjectURL(await res.blob());
        const a = document.createElement('a');
        a.href = url;
        a.download = `${l.id}.layout.json`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 10000);
    } catch (error) {
        showResult('Could not export the layout: ' + error.message, 'error');
    }
}

async function importLayoutFile(event) {
    const [file] = event.target.files;
    event.target.value = '';
    if (!file) return;
    try {
        let body;
        try {
            body = JSON.parse(await file.text());
        } catch {
            throw new Error(file.name + ' is not a layout file');
        }
        const l = await daemonPost('/layouts/import', body);
        showResult('Imported ' + l.name, 'success');
        await loadSavedLayouts();
    } catch (error) {
        showResult('Could not import the layout: ' + error.message, 'error');
    }
}

async function deleteSavedLayout(l) {
    if (!window.confirm(`Delete the saved layout "${l.name}"?`)) return;
    try {
        const path = `/layouts/${l.id}`;
        const res = await fetch(`${DAEMON_API}${path}`, { method: 'DELETE', headers: authHeaders() });
        noteAuth(res);
        if (!res.ok) throw new Error(await readError(res, path));
        await loadSavedLayouts();
    } catch (error) {
        showResult('Could not delete the layout: ' + error.message, 'error');
    }
}

// Engine speakers come as Cartesian positions (x right, y front, z up).
function engineSpeakers() {
    return (appState.engineLayout?.speakers || []).map(s => {
        const { x, y, z } = s.position;
        const lfe = s.role === 'Subwoofer' || /^(lfe|sub)/i.test(s.id);
        return {
            n: s.id,
            az: lfe ? 0 : Math.round(Math.atan2(x, y) * 180 / Math.PI),
            el: lfe ? 0 : Math.round(Math.atan2(z, Math.hypot(x, y)) * 180 / Math.PI),
            lfe,
        };
    });
}

function currentLayoutView() {
    const key = document.getElementById('layoutPreset').value;
    if (engineLayoutKey() === key) {
        return { speakers: engineSpeakers(), name: LAYOUT_PRESETS[key]?.name || key, applied: true };
    }
    const preset = LAYOUT_PRESETS[key];
    return { speakers: preset ? preset.speakers : [], name: (preset ? preset.name : key) + ' (preview)', applied: false };
}

function renderLayout() {
    const view = currentLayoutView();
    const speakers = view.speakers;
    document.getElementById('layoutSpeakerCount').textContent = speakers.length;
    document.getElementById('layoutName').textContent = view.name;
    setStatusIndicator('layoutLFE', speakers.some(s => s.lfe), 'Yes', 'No');
    setStatusIndicator('layoutHeight', speakers.some(s => s.el > 0), 'Yes', 'No');
    const applyBtn = document.getElementById('applyLayoutBtn');
    applyBtn.textContent = view.applied ? 'Applied' : 'Apply layout';
    applyBtn.disabled = view.applied;
    applyBtn.classList.toggle('btn-primary', !view.applied);

    const tbody = document.getElementById('speakerTableBody');
    clearChildren(tbody);
    speakers.forEach(sp => {
        const tr = document.createElement('tr');
        tr.appendChild(cell(sp.n, 'speaker-name'));
        tr.appendChild(cell(sp.lfe ? '—' : sp.az + '°', 'num'));
        tr.appendChild(cell(sp.lfe ? '—' : sp.el + '°', 'num'));
        const role = document.createElement('td');
        const chip = document.createElement('span');
        const kind = sp.lfe ? 'lfe' : (sp.el > 0 ? 'height' : 'ear');
        chip.className = 'role-chip role-' + kind;
        chip.textContent = sp.lfe ? 'LFE' : (sp.el > 0 ? 'Height' : 'Ear level');
        role.appendChild(chip);
        tr.appendChild(role);
        tbody.appendChild(tr);
    });
    drawLayout(speakers);
}

function drawLayout(speakers) {
    const f = fitCanvas('layoutCanvas');
    if (!f) return;
    const { ctx, w, h } = f;
    const cx = w / 2, cy = h / 2;
    const radius = Math.min(w, h) * 0.38;

    ctx.strokeStyle = THEME.seam;
    ctx.lineWidth = 1;
    ctx.beginPath(); ctx.arc(cx, cy, radius, 0, Math.PI * 2); ctx.stroke();
    ctx.beginPath(); ctx.arc(cx, cy, radius * 0.5, 0, Math.PI * 2); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(cx, cy - radius - 8); ctx.lineTo(cx, cy + radius + 8); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(cx - radius - 8, cy); ctx.lineTo(cx + radius + 8, cy); ctx.stroke();

    ctx.fillStyle = THEME.muted;
    ctx.beginPath(); ctx.arc(cx, cy, 5, 0, Math.PI * 2); ctx.fill();
    ctx.font = THEME.font(11);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText('Front', cx, cy - radius - 18);
    ctx.fillText('Rear', cx, cy + radius + 18);

    const levels = new Map(appState.speakerLevels.map(l => [l.speaker_id, l.peak_db]));
    speakers.forEach(sp => {
        const azRad = (sp.az - 90) * Math.PI / 180;
        const dist = sp.lfe ? radius * 0.3 : (sp.el > 0 ? radius * 0.62 : radius * 0.85);
        const sx = cx + dist * Math.cos(azRad);
        const sy = cy + dist * Math.sin(azRad);
        const live = (levels.get(sp.n) ?? -120) > METER_FLOOR_DB || appState.toneSpeaker === sp.n;
        ctx.beginPath();
        ctx.arc(sx, sy, 13, 0, Math.PI * 2);
        ctx.fillStyle = live ? THEME.signal : (sp.lfe ? THEME.lfe : (sp.el > 0 ? THEME.height : THEME.ink));
        ctx.fill();
        ctx.fillStyle = THEME.bed;
        ctx.font = THEME.font(speakers.length > 12 ? 9 : 10, 700);
        ctx.fillText(sp.n, sx, sy + 0.5);
    });
}

async function applyLayout() {
    const preset = document.getElementById('layoutPreset').value;
    const btn = document.getElementById('applyLayoutBtn');
    btn.classList.add('loading');
    try {
        await daemonPost('/layout', { preset });
        showResult('Layout applied: ' + (LAYOUT_PRESETS[preset]?.name || preset), 'success');
        await loadLayoutAndRouting();
    } catch (error) {
        showResult('Could not apply the layout: ' + error.message, 'error');
    } finally {
        btn.classList.remove('loading');
    }
}

// ===== Wiring (routing) =====
async function loadRouting() {
    try {
        appState.routing = await daemonGet('/routing');
        appState.routingDirty = false;
        renderRouting();
    } catch (error) {
        console.warn('loadRouting', error);
    }
}

// Channels a route may use: an open sink's channel count, else what the device allows.
function sinkChannelCount(sinkId) {
    const open = appState.activeSinks.find(s => s.id === sinkId);
    if (open) return open.channels;
    const sink = appState.sinks.find(s => s.id === sinkId);
    if (!sink) return 0;
    return Math.min(sink.capabilities?.max_channels ?? sink.channels, 32);
}

function fillChannelSelect(select, sinkId, value) {
    clearChildren(select);
    const n = sinkChannelCount(sinkId);
    if (!sinkId || n === 0) {
        select.appendChild(new Option('—', ''));
        select.disabled = true;
        return;
    }
    select.disabled = false;
    for (let c = 0; c < n; c++) select.appendChild(new Option('Ch ' + (c + 1), String(c)));
    select.value = String(Number.isInteger(value) && value < n ? value : 0);
}

function renderRouting() {
    const r = appState.routing;
    const tbody = document.getElementById('routingBody');
    const modeEl = document.getElementById('routingMode');
    const manual = !!r && r.mode !== 'auto';
    modeEl.textContent = manual ? 'Manual' : 'Auto';
    modeEl.classList.toggle('is-manual', manual);
    document.getElementById('routingHelp').textContent = manual
        ? 'Each speaker plays on the output and channel below. Speakers left not wired are silent.'
        : `Auto wiring plays every speaker on the default output (${r?.default_sink || 'none'}), in layout order. Pick an output for each speaker and save to wire them yourself.`;
    document.getElementById('routingSaveBtn').disabled = !appState.routingDirty;

    if (!r || !r.speakers || r.speakers.length === 0) {
        emptyRow(tbody, 7, 'Apply a layout to wire its speakers.');
        renderSpeakerMeters();
        return;
    }
    clearChildren(tbody);
    r.speakers.forEach(id => {
        const route = (r.routes || []).find(x => x.speaker_id === id);
        const tr = document.createElement('tr');
        tr.dataset.speaker = id;
        tr.appendChild(cell(id, 'speaker-name'));

        const sinkTd = document.createElement('td');
        const sinkSel = document.createElement('select');
        sinkSel.className = 'route-sink';
        sinkSel.setAttribute('aria-label', 'Output for ' + id);
        sinkSel.appendChild(new Option('Not wired', ''));
        appState.sinks.forEach(s => sinkSel.appendChild(new Option(sinkLabel(s), s.id)));
        if (route && !appState.sinks.some(s => s.id === route.sink_id)) {
            sinkSel.appendChild(new Option(route.sink_id + ' (not found)', route.sink_id));
        }
        sinkSel.value = route ? route.sink_id : '';
        sinkTd.appendChild(sinkSel);
        tr.appendChild(sinkTd);

        const chTd = document.createElement('td');
        const chSel = document.createElement('select');
        chSel.className = 'route-channel';
        chSel.setAttribute('aria-label', 'Channel for ' + id);
        fillChannelSelect(chSel, sinkSel.value, route ? route.channel : 0);
        chTd.appendChild(chSel);
        tr.appendChild(chTd);

        const numInput = (cls, val, min, max, step, label) => {
            const td = document.createElement('td');
            td.className = 'num';
            const input = document.createElement('input');
            input.type = 'number';
            input.className = cls;
            input.min = min; input.max = max; input.step = step;
            input.value = val;
            input.setAttribute('aria-label', label);
            td.appendChild(input);
            return td;
        };
        tr.appendChild(numInput('route-trim', route ? route.trim_db : 0, -60, 12, 0.5, 'Trim for ' + id + ' in dB'));
        tr.appendChild(numInput('route-delay', route ? route.delay_ms : 0, 0, 500, 0.1, 'Delay for ' + id + ' in ms'));

        const levelTd = document.createElement('td');
        levelTd.appendChild(makeSpeakerMeter(id, false));
        tr.appendChild(levelTd);

        const toneTd = document.createElement('td');
        const toneBtn = document.createElement('button');
        toneBtn.className = 'btn btn-tone';
        toneBtn.textContent = 'Tone';
        toneBtn.setAttribute('aria-label', 'Play a test tone on ' + id);
        toneBtn.setAttribute('aria-pressed', String(appState.toneSpeaker === id));
        toneBtn.classList.toggle('is-active', appState.toneSpeaker === id);
        toneBtn.addEventListener('click', () => setTestTone(appState.toneSpeaker === id ? null : id));
        toneTd.appendChild(toneBtn);
        tr.appendChild(toneTd);

        sinkSel.addEventListener('change', () => { fillChannelSelect(chSel, sinkSel.value, 0); markRoutingDirty(); });
        [chSel, tr.querySelector('.route-trim'), tr.querySelector('.route-delay')]
            .forEach(el => el.addEventListener('change', markRoutingDirty));
        tbody.appendChild(tr);
    });
    renderSpeakerMeters();
}

function markRoutingDirty() {
    appState.routingDirty = true;
    document.getElementById('routingSaveBtn').disabled = false;
}

function routesFromTable() {
    const routes = [];
    document.querySelectorAll('#routingBody tr[data-speaker]').forEach(tr => {
        const sink = tr.querySelector('.route-sink').value;
        if (!sink) return;
        routes.push({
            speaker_id: tr.dataset.speaker,
            sink_id: sink,
            channel: parseInt(tr.querySelector('.route-channel').value, 10) || 0,
            trim_db: parseFloat(tr.querySelector('.route-trim').value) || 0,
            delay_ms: parseFloat(tr.querySelector('.route-delay').value) || 0,
        });
    });
    return routes;
}

async function saveRouting() {
    const routes = routesFromTable();
    if (routes.length === 0) {
        showResult('Pick an output for at least one speaker, or use auto wiring.', 'warning');
        return;
    }
    try {
        appState.routing = await daemonPost('/routing', { routes });
        appState.routingDirty = false;
        renderRouting();
        showResult('Wiring saved', 'success');
    } catch (error) {
        showResult('Could not save the wiring: ' + error.message, 'error');
    }
}

async function useAutoRouting() {
    try {
        appState.routing = await daemonPost('/routing', { routes: [] });
        appState.routingDirty = false;
        renderRouting();
        showResult('Using auto wiring', 'success');
    } catch (error) {
        showResult('Could not switch to auto wiring: ' + error.message, 'error');
    }
}

async function setTestTone(speakerId) {
    try {
        await daemonPost('/routing/test-tone', { speaker_id: speakerId });
        appState.toneSpeaker = speakerId;
    } catch (error) {
        appState.lastError = error.message;   // the engine reports the same error; show it once
        showResult('Could not play the test tone: ' + error.message, 'error');
    }
    if (!appState.toneSpeaker && !appState.eventsLive) updateAudioLevels();
    syncMeterSubscription();
    document.getElementById('toneOffBtn').disabled = !appState.toneSpeaker;
    document.querySelectorAll('#routingBody tr[data-speaker]').forEach(tr => {
        const btn = tr.querySelector('.btn-tone');
        const on = tr.dataset.speaker === appState.toneSpeaker;
        btn.classList.toggle('is-active', on);
        btn.setAttribute('aria-pressed', String(on));
    });
}

// ===== Monitor =====
async function updateStats() {
    await Promise.allSettled([updateEngineStats(), loadSinks()]);
}

// Engine stats on Monitor; not part of the event stream.
async function updateEngineStats() {
    await Promise.allSettled([
        updateLatencyStats(),
        updateDaemonStats(),
        updateNetworkStats(),
        updateSyncViz(),
    ]);
}

async function updateLatencyStats() {
    try {
        const data = await daemonGet('/stats/latency');
        document.getElementById('statLatency').textContent = fmtMs(data.output_latency_ms, 0);
        document.getElementById('statTimeline').textContent = fmtMs(data.timeline_error_ms, 2);
        renderLatency(data.sinks || []);
    } catch { /* offline */ }
}

function renderLatency(sinks) {
    const body = document.getElementById('latencyBody');
    clearChildren(body);
    if (sinks.length === 0) {
        const p = document.createElement('p');
        p.className = 'empty';
        p.textContent = 'Latency appears once an output is open. Press play or send a test tone.';
        body.appendChild(p);
        return;
    }
    const max = Math.max(...sinks.map(s => s.total_ms || 0), 1);
    sinks.forEach(s => {
        const row = document.createElement('div');
        row.className = 'latency-row';
        const name = document.createElement('span');
        name.className = 'latency-name';
        name.textContent = s.id + (s.master ? ' (master)' : '');
        name.title = name.textContent;
        const bar = document.createElement('div');
        bar.className = 'latency-bar';
        (s.stages || []).forEach(st => {
            const seg = document.createElement('div');
            seg.className = 'latency-seg seg-' + st.name;
            seg.style.width = (st.ms / max * 100) + '%';
            seg.title = `${st.name}: ${st.ms.toFixed(1)} ms`;
            bar.appendChild(seg);
        });
        const total = document.createElement('span');
        total.className = 'latency-total';
        total.textContent = fmtMs(s.total_ms);
        row.append(name, bar, total);
        body.appendChild(row);
    });
    const key = document.createElement('p');
    key.className = 'latency-key';
    ['block', 'queue', 'device'].forEach(k => {
        const span = document.createElement('span');
        span.className = 'k-' + k;
        span.textContent = k[0].toUpperCase() + k.slice(1);
        key.appendChild(span);
    });
    body.appendChild(key);
}

async function updateDaemonStats() {
    try {
        const data = await daemonGet('/stats/daemon');
        document.getElementById('statCpu').textContent = data.cpu_percent.toFixed(1) + '%';
        document.getElementById('statMemory').textContent = data.memory_mb.toFixed(0) + ' MB';
    } catch { /* offline */ }
}

async function updateNetworkStats() {
    try {
        const data = await daemonGet('/stats/network');
        document.getElementById('netSent').textContent = Number.isFinite(data.sent_kbps) ? data.sent_kbps.toFixed(1) + ' kbps' : '—';
        document.getElementById('netReceived').textContent = Number.isFinite(data.received_kbps) ? data.received_kbps.toFixed(1) + ' kbps' : '—';
    } catch { /* offline */ }
}

async function updateSyncViz() {
    try {
        const data = await daemonGet('/stats/sync');
        appState.lastSync = data;
        drawSyncCanvas(data);
        const speakers = data.speakers || [];
        document.getElementById('syncOverall').textContent = speakers.length ? (data.overall_status || '—') : 'No speakers';
        document.getElementById('syncMaxDrift').textContent = speakers.length
            ? Math.max(...speakers.map(s => Math.abs(s.sync_error_ms || 0))).toFixed(1) + ' ms'
            : '—';
        const tbody = document.getElementById('speakerStatsBody');
        if (speakers.length === 0) {
            emptyRow(tbody, 5, 'No speakers on the network yet. They appear here once they announce themselves to the daemon.');
        } else {
            clearChildren(tbody);
            speakers.forEach(s => {
                const tr = document.createElement('tr');
                tr.appendChild(cell(s.name || s.id || 'Speaker'));
                tr.appendChild(cell(s.status || '—'));
                tr.appendChild(cell(fmtMs(s.latency_ms), 'num'));
                tr.appendChild(cell(fmtMs(s.jitter_ms), 'num'));
                tr.appendChild(cell(Number.isFinite(s.packet_loss) ? (s.packet_loss * 100).toFixed(1) + '%' : '—', 'num'));
                tbody.appendChild(tr);
            });
        }
    } catch (error) {
        console.warn('updateSyncViz', error);
    }
}

function drawSyncCanvas(data) {
    const f = fitCanvas('syncCanvas');
    if (!f) return;
    const { ctx, w, h } = f;
    const cx = w / 2, cy = h / 2;
    const radius = Math.min(w, h) * 0.4;
    [[1.0, THEME.clip], [0.66, THEME.hot], [0.33, THEME.safe]].forEach(([scale, color]) => {
        ctx.beginPath(); ctx.arc(cx, cy, radius * scale, 0, Math.PI * 2);
        ctx.globalAlpha = 0.12; ctx.fillStyle = color; ctx.fill();
        ctx.globalAlpha = 0.35; ctx.strokeStyle = color; ctx.lineWidth = 1; ctx.stroke();
    });
    ctx.globalAlpha = 1;
    ctx.fillStyle = THEME.muted;
    ctx.font = THEME.font(10);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText('5 ms', cx, cy - radius * 0.33 + 9);
    ctx.fillText('20 ms', cx, cy - radius * 0.66 + 9);
    ctx.fillStyle = THEME.ink;
    ctx.beginPath(); ctx.arc(cx, cy, 3, 0, Math.PI * 2); ctx.fill();

    const speakers = data.speakers || [];
    if (speakers.length === 0) {
        ctx.fillStyle = THEME.muted;
        ctx.font = THEME.font(12);
        ctx.fillText('No speakers connected', cx, cy + radius * 0.5);
        return;
    }
    const step = (2 * Math.PI) / speakers.length;
    speakers.forEach((sp, i) => {
        const angle = -Math.PI / 2 + i * step;
        const err = Math.abs(sp.sync_error_ms || 0);
        const dist = Math.min(err / 30, 1) * radius;
        const sx = cx + dist * Math.cos(angle), sy = cy + dist * Math.sin(angle);
        ctx.beginPath(); ctx.arc(sx, sy, 6, 0, Math.PI * 2);
        ctx.fillStyle = err < 5 ? THEME.safe : (err < 20 ? THEME.hot : THEME.clip);
        ctx.fill();
        ctx.strokeStyle = THEME.bed; ctx.lineWidth = 1.5; ctx.stroke();
        ctx.fillStyle = THEME.ink;
        ctx.font = THEME.font(10, 700);
        ctx.fillText(sp.name || ('S' + (i + 1)), sx, sy + 15);
    });
}

// ===== Calibration =====
let calPollInterval = null;

async function startCalibration() {
    const body = {
        sweep_seconds: parseFloat(document.getElementById('sweepDuration').value),
        level_db: parseFloat(document.getElementById('sweepLevel').value),
    };
    const mic = document.getElementById('calMicDevice').value;
    if (mic) body.input_device = mic;
    try {
        renderCalibration(await daemonPost('/calibration/start', body));
        pollCalibration();
    } catch (error) {
        showResult('Could not start the measurement: ' + error.message, 'error');
    }
}

async function stopCalibration() {
    try {
        await daemonPost('/calibration/cancel');
    } catch (error) {
        showResult('Could not stop the measurement: ' + error.message, 'error');
    }
}

async function applyCalibration() {
    try {
        const routing = await daemonPost('/calibration/apply');
        const n = routing && routing.routes ? routing.routes.length : 0;
        showResult(`Corrections applied to ${n} routes`, 'success');
        loadCalibrationStatus();
        loadRouting();
    } catch (error) {
        showResult('Could not apply the corrections: ' + error.message, 'error');
    }
}

async function exportCalibration() {
    try {
        const res = await fetch(`${DAEMON_API}/calibration/export`, { headers: authHeaders(), signal: AbortSignal.timeout(5000) });
        if (!res.ok) throw new Error(await readError(res, '/calibration/export'));
        const pre = document.getElementById('exportText');
        pre.textContent = await res.text();
        pre.hidden = false;
        document.getElementById('copyExportBtn').hidden = false;
    } catch (error) {
        showResult('Could not export the corrections: ' + error.message, 'error');
    }
}

async function copyExport() {
    try {
        await navigator.clipboard.writeText(document.getElementById('exportText').textContent);
        showResult('CamillaDSP config copied', 'success');
    } catch {
        showResult('Copying is not allowed here; select the text and copy it instead.', 'warning');
    }
}

function pollCalibration() {
    clearInterval(calPollInterval);
    if (appState.eventsLive) return;   // calibration events carry the progress
    calPollInterval = setInterval(async () => {
        try {
            const status = await daemonGet('/calibration/status');
            renderCalibration(status);
            if (!status.running) clearInterval(calPollInterval);
        } catch {
            clearInterval(calPollInterval);
        }
    }, 300);
}

async function loadCalibrationStatus() {
    try {
        const status = await daemonGet('/calibration/status');
        renderCalibration(status);
        if (status.running) pollCalibration();
    } catch { /* offline: keep what is shown */ }
}

const CAL_STATE_TEXT = {
    idle: 'Ready', measuring: 'Measuring', analyzing: 'Analysing',
    done: 'Measured', failed: 'Failed', cancelled: 'Stopped',
};

function renderCalibration(status) {
    if (!status) return;
    appState.calibration = status;
    const running = !!status.running;
    const done = status.state === 'done';
    const pct = Math.round((status.progress || 0) * 100);
    const label = CAL_STATE_TEXT[status.state] || 'Ready';
    setStatusIndicator('calStatus', running || done, label, label);
    document.getElementById('calProgress').style.width = pct + '%';

    let text = 'Not started';
    if (status.state === 'measuring') {
        text = status.current_speaker
            ? `Playing the sweep on ${status.current_speaker} (${pct}%)`
            : `Starting (${pct}%)`;
    } else if (status.state === 'analyzing') {
        text = 'Working out the corrections…';
    } else if (done) {
        text = status.applied
            ? 'The corrections are applied to the routes.'
            : `Measured ${status.measurements} speakers. Check the corrections below, then apply them.`;
    } else if (status.state === 'failed') {
        text = 'The measurement failed: ' + (status.error || 'unknown error');
    } else if (status.state === 'cancelled') {
        text = 'Stopped before it finished.';
    }
    document.getElementById('calProgressText').textContent = text;
    document.getElementById('startCalBtn').disabled = running;
    document.getElementById('stopCalBtn').disabled = !running;
    document.getElementById('applyCalBtn').disabled = !done || status.applied;
    document.getElementById('exportFilterBtn').disabled = !done;

    const warnings = status.warnings || [];
    const list = document.getElementById('calWarnings');
    clearChildren(list);
    warnings.forEach(w => {
        const li = document.createElement('li');
        li.textContent = w;
        list.appendChild(li);
    });
    list.hidden = warnings.length === 0;
    renderCalibrationResults(status);
}

function renderCalibrationResults(status) {
    const results = status.results || [];
    const body = document.getElementById('calResultsBody');
    clearChildren(body);
    if (!results.length) {
        const td = body.insertRow().insertCell();
        td.colSpan = 5;
        td.className = 'empty';
        td.textContent = status.running ? 'Measuring…' : 'No measurement yet.';
    }
    results.forEach(r => {
        const tr = body.insertRow();
        tr.insertCell().textContent = r.speaker_id;
        [
            `${r.delay_ms.toFixed(2)} ms`,
            `${r.trim_db.toFixed(1)} dB`,
            r.snr_db == null ? '–' : `${Math.round(r.snr_db)} dB`,
        ].forEach(t => {
            const td = tr.insertCell();
            td.className = 'num';
            td.textContent = t;
        });
        tr.insertCell().textContent = r.peq.length
            ? r.peq.map(b => `${Math.round(b.freq_hz)} Hz ${b.gain_db.toFixed(1)} dB`).join(', ')
            : 'None needed';
    });
    document.getElementById('calDrift').textContent = status.drift_ppm == null
        ? ''
        : `The microphone's clock ran ${Math.abs(status.drift_ppm).toFixed(1)} ppm ${status.drift_ppm < 0 ? 'slow' : 'fast'}; timing is corrected for it.`;

    // Rebuild the speaker list only when it changes, so an open list stays open.
    const select = document.getElementById('calResponseSpeaker');
    const ids = results.map(r => r.speaker_id).join(',');
    if (select.dataset.ids !== ids) {
        const keep = select.value;
        clearChildren(select);
        if (!results.length) select.appendChild(new Option('—', ''));
        results.forEach(r => select.appendChild(new Option(r.speaker_id, r.speaker_id)));
        if (results.some(r => r.speaker_id === keep)) select.value = keep;
        select.disabled = !results.length;
        select.dataset.ids = ids;
    }
    drawResponseCanvas();
}

/** Gain of one RBJ peaking band at `freq`, in dB (same formula as the engine). */
function peqResponseDb(band, freq, rate) {
    const A = Math.pow(10, band.gain_db / 40);
    const w0 = 2 * Math.PI * band.freq_hz / rate;
    const alpha = Math.sin(w0) / (2 * band.q);
    const cos = Math.cos(w0);
    const w = 2 * Math.PI * freq / rate;
    const mag2 = (c0, c1, c2) => {
        const re = c0 + c1 * Math.cos(w) + c2 * Math.cos(2 * w);
        const im = c1 * Math.sin(w) + c2 * Math.sin(2 * w);
        return re * re + im * im;
    };
    return 10 * Math.log10(mag2(1 + alpha * A, -2 * cos, 1 - alpha * A) / mag2(1 + alpha / A, -2 * cos, 1 - alpha / A));
}

function drawResponseCanvas() {
    const f = fitCanvas('responseCanvas');
    if (!f) return;
    const { ctx, w, h } = f;
    const top = 18, bottom = -24;
    const x = freq => Math.log(freq / 20) / Math.log(1000) * w;
    const y = db => (top - Math.max(bottom, Math.min(top, db))) / (top - bottom) * h;

    ctx.lineWidth = 1;
    ctx.strokeStyle = THEME.seam;
    ctx.fillStyle = THEME.muted;
    ctx.font = THEME.font(10);
    ctx.textBaseline = 'alphabetic';
    for (let db = top - 6; db > bottom; db -= 6) {
        ctx.globalAlpha = db === 0 ? 1 : 0.6;
        ctx.beginPath(); ctx.moveTo(0, y(db)); ctx.lineTo(w, y(db)); ctx.stroke();
        ctx.textAlign = 'left';
        ctx.fillText(`${db > 0 ? '+' : ''}${db} dB`, 6, y(db) - 3);
    }
    ctx.globalAlpha = 1;
    [[50, ''], [100, '100 Hz'], [200, ''], [500, ''], [1000, '1 kHz'], [2000, ''], [5000, ''], [10000, '10 kHz']].forEach(([freq, label]) => {
        ctx.globalAlpha = label ? 0.8 : 0.35;
        ctx.beginPath(); ctx.moveTo(x(freq), 0); ctx.lineTo(x(freq), h); ctx.stroke();
        if (label) { ctx.textAlign = 'center'; ctx.fillText(label, x(freq), h - 6); }
    });
    ctx.globalAlpha = 1;

    const status = appState.calibration || {};
    const id = document.getElementById('calResponseSpeaker').value;
    const r = (status.results || []).find(res => res.speaker_id === id);
    if (!r) {
        drawEmpty(ctx, w, h, 'Run a measurement to see how each speaker sounds at your seat.');
        return;
    }
    const rate = status.sample_rate || 48000;
    const plot = (dbAt, color, width) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.beginPath();
        r.response.freqs.forEach((freq, i) => {
            const px = x(freq), py = y(dbAt(i, freq));
            if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
        });
        ctx.stroke();
    };
    const measured = i => r.response.db[i] - r.level_db;
    plot(measured, THEME.muted, 1.25);
    if (r.peq.length) {
        plot((i, freq) => measured(i) + r.peq.reduce((sum, b) => sum + peqResponseDb(b, freq, rate), 0), THEME.signal, 2);
    }
    ctx.textAlign = 'right';
    ctx.textBaseline = 'top';
    ctx.font = THEME.font(11, 600);
    ctx.fillStyle = THEME.muted;
    ctx.fillText('Measured', w - 8, 8);
    if (r.peq.length) {
        ctx.fillStyle = THEME.signal;
        ctx.fillText('With room EQ', w - 8, 24);
    }
}

function drawGrid(ctx, w, h, step) {
    ctx.strokeStyle = THEME.seam;
    ctx.lineWidth = 1;
    for (let y = step; y < h; y += step) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(w, y); ctx.stroke(); }
    ctx.globalAlpha = 0.5;
    ctx.strokeStyle = THEME.muted;
    ctx.beginPath(); ctx.moveTo(0, h / 2); ctx.lineTo(w, h / 2); ctx.stroke();
    ctx.globalAlpha = 1;
}

function drawEmpty(ctx, w, h, text) {
    ctx.fillStyle = THEME.muted;
    ctx.font = THEME.font(13);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(text, w / 2, h / 2 - 20);
}

// ===== Theme bridge and HiDPI canvases =====
let THEME = null;
function readTheme() {
    const s = getComputedStyle(document.documentElement);
    const v = (n) => s.getPropertyValue(n).trim();
    THEME = {
        bed: v('--bed'), plate: v('--plate'), seam: v('--seam'), ink: v('--ink'), muted: v('--ink-muted'),
        signal: v('--signal'), ember: v('--ember'), safe: v('--meter-safe'), hot: v('--meter-hot'), clip: v('--meter-clip'),
        height: v('--tone-height'), lfe: v('--tone-lfe'),
        font: (px, weight = 500) => `${weight} semi-condensed ${px}px Archivo, sans-serif`,
    };
}

function fitCanvas(id) {
    if (!THEME) return null;
    const c = document.getElementById(id);
    if (!c) return null;
    const r = c.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return null;   // hidden view
    const dpr = window.devicePixelRatio || 1;
    const W = Math.round(r.width * dpr), H = Math.round(r.height * dpr);
    if (c.width !== W || c.height !== H) { c.width = W; c.height = H; }
    const ctx = c.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, r.width, r.height);
    return { ctx, w: r.width, h: r.height };
}

function redrawCanvasesIn(view) {
    if (view === 'monitor') drawSyncCanvas(appState.lastSync || {});
    else if (view === 'speakers') renderLayout();
    else if (view === 'calibration') drawResponseCanvas();
}

// ===== Meter Bridge =====
const METER_FLOOR_DB = -60;
const METER_RELEASE_DB_PER_S = 20;
const PEAK_HOLD_MS = 1500;
const METER_IDS = { inputL: 'meterInputL', inputR: 'meterInputR', outputL: 'meterOutputL', outputR: 'meterOutputR' };
const meters = {};
const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
let lastMeterFrame = 0;

function dbToPct(db) {
    if (!Number.isFinite(db) || db <= METER_FLOOR_DB) return 0;
    return Math.min(100, (1 - db / METER_FLOOR_DB) * 100);
}

function setMeterTarget(key, db) {
    (meters[key] ??= { target: -Infinity, shown: -Infinity, peak: -Infinity, peakAt: 0, frame: 0 }).target = db;
}

function stepMeter(m, now, dt) {
    if (m.frame === now) return;   // a speaker has two meters on screen; step it once per frame
    m.frame = now;
    if (reduceMotion.matches || m.target >= m.shown || !Number.isFinite(m.shown)) m.shown = m.target;
    else m.shown = Math.max(m.target, m.shown - METER_RELEASE_DB_PER_S * dt);
    if (m.shown >= m.peak || now - m.peakAt > PEAK_HOLD_MS) { m.peak = m.shown; m.peakAt = now; }
}

function paintMeter(fill, readout, m) {
    fill.style.setProperty('--level', dbToPct(m.shown) + '%');
    const peakEl = fill.nextElementSibling;
    if (peakEl) {
        const pct = dbToPct(m.peak);
        peakEl.style.left = pct + '%';
        peakEl.hidden = pct === 0;   // no tick while silent: orange means live
    }
    if (readout) readout.textContent = Number.isFinite(m.shown) && m.shown > METER_FLOOR_DB ? m.shown.toFixed(1) : '—';
}

function renderMeters(now) {
    const dt = lastMeterFrame ? (now - lastMeterFrame) / 1000 : 0;
    lastMeterFrame = now;
    for (const [key, fillId] of Object.entries(METER_IDS)) {
        const m = meters[key];
        const fill = document.getElementById(fillId);
        if (!m || !fill) continue;
        stepMeter(m, now, dt);
        paintMeter(fill, document.getElementById(fillId + 'Db'), m);
    }
    document.querySelectorAll('[data-speaker-meter]').forEach(el => {
        const m = meters['spk:' + el.dataset.speakerMeter];
        if (!m) return;
        stepMeter(m, now, dt);
        paintMeter(el.querySelector('.meter-fill'), el.querySelector('.meter-db'), m);
    });
    requestAnimationFrame(renderMeters);
}

function silenceMeters() {
    Object.keys(METER_IDS).forEach(k => setMeterTarget(k, -Infinity));
    Object.keys(meters).filter(k => k.startsWith('spk:')).forEach(k => setMeterTarget(k, -Infinity));
}

function setupMeterBridge() {
    silenceMeters();
    document.getElementById('meterClip').addEventListener('click', (e) => e.currentTarget.setAttribute('aria-pressed', 'false'));
    document.getElementById('bridgeFile').addEventListener('click', selectAudioFile);
    document.querySelectorAll('.meter-scale [data-db]').forEach(t => { t.style.left = dbToPct(+t.dataset.db) + '%'; });
}

function makeSpeakerMeter(id, withLabel) {
    const wrap = document.createElement('div');
    wrap.className = withLabel ? 'spk-meter' : 'spk-meter no-label';
    wrap.dataset.speakerMeter = id;
    wrap.setAttribute('aria-label', 'Level of ' + id);
    if (withLabel) {
        const label = document.createElement('span');
        label.className = 'meter-label';
        label.textContent = id;
        wrap.appendChild(label);
    }
    const track = document.createElement('div');
    track.className = 'meter-track';
    const fill = document.createElement('div');
    fill.className = 'meter-fill';
    const peak = document.createElement('div');
    peak.className = 'meter-peak';
    track.append(fill, peak);
    const db = document.createElement('output');
    db.className = 'meter-db';
    db.textContent = '—';
    wrap.append(track, db);
    setMeterTarget('spk:' + id, meters['spk:' + id]?.target ?? -Infinity);
    return wrap;
}

function renderSpeakerMeters() {
    const box = document.getElementById('speakerMeters');
    const ids = appState.routing?.speakers || [];
    const current = [...box.querySelectorAll('[data-speaker-meter]')].map(e => e.dataset.speakerMeter);
    if (ids.length && current.join('|') === ids.join('|')) return;
    clearChildren(box);
    if (ids.length === 0) {
        const p = document.createElement('p');
        p.className = 'empty';
        p.textContent = 'Apply a speaker layout to see a level for each speaker.';
        box.appendChild(p);
        return;
    }
    ids.forEach(id => box.appendChild(makeSpeakerMeter(id, true)));
}

async function updateAudioLevels() {
    try {
        renderAudioLevels(await daemonGet('/stats/audio-levels'));
    } catch {
        silenceMeters();
    }
}

// Shows GET /stats/audio-levels, or a `meters` event (same shape).
function renderAudioLevels(data) {
    setMeterTarget('inputL', data.input_db_left);
    setMeterTarget('inputR', data.input_db_right);
    setMeterTarget('outputL', data.output_db_left);
    setMeterTarget('outputR', data.output_db_right);
    appState.speakerLevels = data.speakers || [];
    appState.speakerLevels.forEach(l => setMeterTarget('spk:' + l.speaker_id, l.peak_db));
    if (data.clipping) document.getElementById('meterClip').setAttribute('aria-pressed', 'true');
    if (currentView === 'speakers') drawLayout(currentLayoutView().speakers);
}

// ===== Polling =====
function startStatusPolling() {
    // Meters at 10 Hz while sound is (or may be) coming out.
    // Everything here except the engine stats is pushed by the event stream
    // while it is open; these only run when it is down.
    setInterval(() => {
        if (appState.eventsLive) return;
        if (appState.daemon_connected && (appState.playback_state === 'playing' || appState.toneSpeaker)) updateAudioLevels();
    }, 100);

    // Playback position: 4 Hz while playing, 1 Hz otherwise.
    setInterval(() => {
        if (appState.eventsLive) return;
        if (appState.daemon_connected && appState.playback_state === 'playing') updatePlaybackStatus();
    }, 250);
    setInterval(() => {
        if (appState.eventsLive) return;
        if (appState.daemon_connected && appState.playback_state !== 'playing') updatePlaybackStatus();
    }, 1000);

    // Connection and engine stats every 3 s. With the event stream open, the
    // connection is the socket itself, and the engine stats (CPU, network,
    // sync, latency; not in the stream) refresh only while Monitor is shown.
    setInterval(async () => {
        if (appState.eventsLive) {
            showUptime();
            if (currentView === 'monitor' && !document.hidden) await updateEngineStats();
            return;
        }
        await checkDaemonConnection();
        if (appState.daemon_connected) await updateStats();
    }, 3000);
}

// ===== Live events (GET /api/v1/events) =====
const EVENT_TOPICS = ['transport', 'position', 'sinks', 'speakers', 'calibration', 'config'];
let eventSocket = null;
let eventRetryDelay = 1000;
let eventRetryTimer = null;
let lastTransport = null;
let metersSubscribed = false;
let eventWatchdog = null;
// The daemon sends a heartbeat every 15 s: this long without any message
// means the connection is dead even though it hasn't closed.
const EVENT_SILENCE_MS = 45000;

function feedEventWatchdog(ws) {
    clearTimeout(eventWatchdog);
    eventWatchdog = setTimeout(() => ws.close(), EVENT_SILENCE_MS);
}

// Run `load` after an event; if one is already running, run it once more
// when it ends, so replies land in order and the last one is current.
const refetchState = new Map();
async function refetch(load) {
    const s = refetchState.get(load) || { running: false, again: false };
    refetchState.set(load, s);
    if (s.running) { s.again = true; return; }
    s.running = true;
    try {
        do {
            s.again = false;
            await load();
        } while (s.again);
    } finally {
        s.running = false;
    }
}

function openEventStream() {
    if (eventSocket || eventRetryTimer) return;
    const url = DAEMON_API.replace(/^http/, 'ws') + '/events?topics=' + EVENT_TOPICS.join(',');
    let ws;
    try {
        // Browsers can't set Authorization on a WebSocket; the daemon takes
        // the token as a `bearer.<token>` subprotocol instead.
        const token = apiToken();
        ws = token ? new WebSocket(url, [`bearer.${token}`]) : new WebSocket(url);
    } catch {
        scheduleEventStream();
        return;
    }
    eventSocket = ws;
    metersSubscribed = false;
    ws.onopen = () => {
        eventRetryDelay = 1000;
        appState.eventsLive = true;
        feedEventWatchdog(ws);
    };
    ws.onmessage = (msg) => {
        feedEventWatchdog(ws);
        let ev;
        try { ev = JSON.parse(msg.data); } catch { return; }
        handleEvent(ev);
    };
    ws.onclose = () => {
        clearTimeout(eventWatchdog);
        eventSocket = null;
        const wasLive = appState.eventsLive;
        appState.eventsLive = false;
        if (wasLive) {
            // Back to polling: find out at once whether the daemon is still there.
            checkDaemonConnection();
            loadCalibrationStatus();
        }
        scheduleEventStream();
    };
}

function scheduleEventStream() {
    if (eventRetryTimer) return;
    eventRetryTimer = setTimeout(() => {
        eventRetryTimer = null;
        if (appState.daemon_connected) openEventStream();
    }, eventRetryDelay);
    eventRetryDelay = Math.min(eventRetryDelay * 2, MAX_RETRY_DELAY);
}

// Meters only while sound is (or may be) coming out, as when polling.
function syncMeterSubscription() {
    const want = appState.playback_state === 'playing' || !!appState.toneSpeaker;
    if (!eventSocket || eventSocket.readyState !== WebSocket.OPEN || want === metersSubscribed) return;
    metersSubscribed = want;
    eventSocket.send(JSON.stringify({
        type: 'subscribe',
        topics: want ? [...EVENT_TOPICS, 'meters'] : EVENT_TOPICS,
        meter_hz: 10,
    }));
    if (!want) silenceMeters();
}

function handleEvent(ev) {
    const data = ev.data || {};
    switch (ev.type) {
        case 'transport':
            lastTransport = data;
            renderPlaybackStatus(data);
            syncMeterSubscription();
            break;
        case 'position':
            if (lastTransport) {
                Object.assign(lastTransport, data);
                renderPlaybackStatus(lastTransport);
            }
            break;
        case 'meters':
            renderAudioLevels(data);
            break;
        case 'sinks':
            refetch(loadSinks);
            break;
        case 'speakers': {
            const tone = data.test_tone || null;
            if (tone !== appState.toneSpeaker) {
                appState.toneSpeaker = tone;
                document.getElementById('toneOffBtn').disabled = !tone;
                syncMeterSubscription();
            }
            // Don't throw away wiring the user is editing.
            const editing = document.getElementById('routingBody').contains(document.activeElement);
            if (!appState.routingDirty && !editing) refetch(loadLayoutAndRouting);
            break;
        }
        case 'calibration':
            renderCalibration(data);
            break;
        case 'config': {
            refetch(loadConfigView);
            refetch(loadSavedLayouts);
            const editing = document.getElementById('view-processing').contains(document.activeElement);
            if (!processingTimer && !editing) refetch(loadProcessing);
            break;
        }
        case 'lagged':
            loadFromDaemon();
            break;
        default:
            break;   // hello, subscribed, heartbeat, error
    }
}

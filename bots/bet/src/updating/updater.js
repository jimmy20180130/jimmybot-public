// Version check and auto update: download the new exe → verify sha256 → swap files → restart
const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');
const Logger = require('../logging/logger');
const { cleanupOldExe, downloadUpdate, settleUpdate } = require('../platform');

const defaultLogger = new Logger('Updater');

function compareVersions(a, b) {
    const pa = String(a).split('.').map(Number);
    const pb = String(b).split('.').map(Number);
    for (let i = 0; i < 3; i++) {
        const d = (pa[i] || 0) - (pb[i] || 0);
        if (d) return d > 0 ? 1 : -1;
    }
    return 0;
}

function updateKind(manifest, version) {
    if (!manifest) return 'none';
    if (compareVersions(version, manifest.minimum) < 0) return 'forced';
    if (compareVersions(version, manifest.latest) < 0) return 'optional';
    return 'none';
}

const isDevMode = (exePath) => ['bun', 'bun.exe'].includes(path.basename(exePath).toLowerCase());
const LAUNCHER_TEXT = [
    '@echo off', 'cd /d "%~dp0"', 'set "MCF_BAT_LAUNCH=1"', ':restart',
    '"%~dp0mcf-bet-bot.exe" %*', 'if %errorlevel%==42 goto restart', 'pause', '',
].join('\r\n');

// 3.2.2 itself ships the new launcher; when an old bat starts the new exe it is also replaced by a restartable bat automatically.
function ensureLauncher(exePath = process.execPath, logger = defaultLogger) {
    if (isDevMode(exePath)) return false;
    const launcher = path.join(path.dirname(exePath), 'start.bat');
    const next = `${launcher}.new`;
    const old = `${launcher}.old`;
    if (fs.existsSync(launcher) && fs.readFileSync(launcher, 'utf8') === LAUNCHER_TEXT) return false;
    fs.writeFileSync(next, LAUNCHER_TEXT);
    try {
        try { fs.rmSync(old, { force: true }); } catch { /* the running old bat is cleaned up next time */ }
        if (fs.existsSync(launcher)) fs.renameSync(launcher, old);
        try { fs.renameSync(next, launcher); }
        catch (err) {
            if (fs.existsSync(old)) fs.renameSync(old, launcher);
            throw err;
        }
        try { fs.rmSync(old, { force: true }); } catch { /* the running old bat is cleaned up next time */ }
        logger.log('已自動更新 start.bat');
        return true;
    } catch (err) {
        fs.rmSync(next, { force: true });
        throw err;
    }
}

// Update completion and the admin page control share the same whole-process restart.
async function restartProcess({
    exePath = process.execPath, args = process.argv.slice(1), spawn = require('node:child_process').spawn,
    exit = process.exit, batLaunch = process.env.MCF_BAT_LAUNCH === '1', restartGraceMs = 1000,
} = {}) {
    // The bat re-runs the exe itself, so an old bat never reaches pause and steals the new process's console.
    if (batLaunch) return exit(42);
    const child = spawn(exePath, args, { detached: true, stdio: 'inherit', windowsHide: false });
    await new Promise((resolve, reject) => {
        const cleanup = () => {
            clearTimeout(timer);
            child.removeListener('exit', failed);
            child.removeListener('error', onError);
        };
        const failed = code => { cleanup(); reject(new Error(`新程序啟動後立即結束 (${code})`)); };
        const onError = err => { cleanup(); reject(err); };
        const timer = setTimeout(() => { cleanup(); resolve(); }, restartGraceMs);
        child.once('error', onError);
        child.once('exit', failed);
    });
    child.unref?.();
    return exit(0);
}

/**
 * download: { server, product, version, key } → download with the key (the license server logs it and the exe hides the key);
 * without one / without a key, update.url is used (not available for a product whose public download is closed in the backend)
 */
async function applyUpdate(update, {
    exePath = process.execPath, fetch = globalThis.fetch, spawn, exit = process.exit, logger = defaultLogger,
    progress = showProgress, batLaunch = process.env.MCF_BAT_LAUNCH === '1', restartGraceMs = 1000, download = null,
} = {}) {
    const byKey = !!download?.key;
    if (!update || (!byKey && (typeof update.url !== 'string' || !/^https:\/\/[^\s]+$/i.test(update.url)))
        || !/^[0-9a-f]{64}$/i.test(update.sha256 ?? '')) {
        throw new Error('伺服器 manifest 缺少有效的 update.url 或 update.sha256');
    }
    if (isDevMode(exePath)) {
        throw new Error('開發模式無法套用 exe 更新');
    }
    spawn ??= require('node:child_process').spawn;

    const newPath = `${exePath}.new`;
    const oldPath = `${exePath}.old`;
    try {
        const res = await downloadUpdate(update, { ...download, fetch });
        // A download with the key is a stream (no content-length): use the original size as the total (the extra 512 hidden key bytes would leave the progress bar stuck at 100%)
        const total = Number(res.headers?.get('content-length')) || update.size || 0;
        let downloaded = 0;
        const fd = fs.openSync(newPath, 'w');
        try {
            const write = (chunk) => {
                const bytes = chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
                for (let offset = 0; offset < bytes.length;) offset += fs.writeSync(fd, bytes, offset);
                downloaded += bytes.length;
                progress({ downloaded, total, done: false });
            };
            if (res.body?.getReader) {
                const reader = res.body.getReader();
                for (;;) {
                    const { done, value } = await reader.read();
                    if (done) break;
                    write(value);
                }
            } else write(await res.arrayBuffer());
        } finally { fs.closeSync(fd); }
        progress({ downloaded, total, done: true });
        // Restore the original before verifying sha256 (a key download hides the key); if an old exe hid the key of whoever downloaded it from Discord, put that key back (to trace leaks)
        const got = new Uint8Array(fs.readFileSync(newPath));
        const out = settleUpdate(got, { sha256: update.sha256 }, exePath);
        if (out !== got) fs.writeFileSync(newPath, out);
    } catch (err) {
        fs.rmSync(newPath, { force: true });
        throw err;
    }

    // A running exe can be renamed but not overwritten; a failed swap must be rolled back so the user is never left without an exe
    fs.rmSync(oldPath, { force: true });
    fs.renameSync(exePath, oldPath);
    try {
        fs.renameSync(newPath, exePath);
    } catch (err) {
        fs.renameSync(oldPath, exePath);
        fs.rmSync(newPath, { force: true });
        throw err;
    }

    logger.log('更新完成，正在重新啟動...');
    // When the exe is started directly, confirm the new process does not exit at once; on failure restore the old version.
    try {
        return await restartProcess({ exePath, spawn, exit, batLaunch, restartGraceMs });
    } catch (err) {
        try { fs.renameSync(exePath, newPath); fs.renameSync(oldPath, exePath); fs.rmSync(newPath, { force: true }); }
        catch (restoreErr) { throw new Error(`重新啟動失敗且還原舊版失敗: ${err.message}; ${restoreErr.message}`); }
        throw err;
    }
}

let lastProgress = -1;
let lastProgressAt = 0;
function showProgress({ downloaded, total, done }) {
    const percent = total ? Math.min(100, Math.floor(downloaded / total * 100)) : -1;
    const now = Date.now();
    if (!done && percent === lastProgress && now - lastProgressAt < 250) return;
    lastProgress = percent;
    lastProgressAt = now;
    const mib = (n) => (n / 1048576).toFixed(1);
    const bar = total ? `[${'█'.repeat(Math.floor(percent / 5))}${'░'.repeat(20 - Math.floor(percent / 5))}] ${percent}%` : '[下載中]';
    process.stdout.write(`\r${bar} ${mib(downloaded)}${total ? `/${mib(total)}` : ''} MiB${done ? '\n' : ''}`);
    if (done) { lastProgress = -1; lastProgressAt = 0; }
}

// Returns false on timeout; always close readline before returning, so it does not compete with the main console for stdin
function askYesNo(question, timeoutMs = 10000) {
    return new Promise(resolve => {
        const rl = readline.createInterface({ input: process.stdin, output: process.stdout });
        let settled = false;
        let timer;
        const done = (answer) => {
            if (settled) return;
            settled = true;
            clearTimeout(timer);
            rl.close();
            resolve(answer);
        };
        rl.once('close', () => done(false));
        timer = setTimeout(() => done(false), timeoutMs);
        rl.question(`${question} `, input => done(/^y(es)?$/i.test(input.trim())));
    });
}

module.exports = { compareVersions, updateKind, applyUpdate, restartProcess, cleanupOldExe, ensureLauncher, askYesNo };

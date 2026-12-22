// Public build: updates come from the GitHub releases (updating/githubRelease.js), and there is no license panel.
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const DOWNLOAD_MS = 10 * 60_000; // the whole exe, body included, on a slow line
const ATTEMPTS = 3;
const BACKOFF_MS = 500;

/** Retries network errors and 5xx, waiting twice as long each time plus jitter; any other status will not change by asking again */
async function fetchWithRetry(url, { fetch = globalThis.fetch, timeoutMs, sleep = Bun.sleep }) {
    for (let attempt = 1; ; attempt++) {
        let error;
        try {
            const res = await fetch(url, { signal: AbortSignal.timeout(timeoutMs) });
            if (res.ok) return res;
            error = new Error(`HTTP ${res.status}`);
            if (res.status < 500) attempt = ATTEMPTS;
        } catch (err) { error = err; }
        if (attempt >= ATTEMPTS) throw error;
        await sleep(BACKOFF_MS * 2 ** (attempt - 1) * (1 + Math.random()));
    }
}

function cleanupOldExe(exePath = process.execPath) {
    if (/^bun(\.exe)?$/i.test(path.basename(exePath))) return; // run from source: that is Bun itself
    try { fs.rmSync(`${exePath}.old`, { force: true }); } catch { /* the old process has not ended yet: next start */ }
}

/** Returns bytes when they are the file SHA256SUMS lists, and throws otherwise */
function settleUpdate(bytes, { sha256 }) {
    if (crypto.createHash('sha256').update(bytes).digest('hex') !== sha256) throw new Error('下載的檔案和 SHA256SUMS 不符，可能被改過，沒有更新');
    return bytes;
}

module.exports = {
    ALL_PLAYERS_ICON: 'https://minotar.net/helm/MHF_Question/64.png',
    cleanupOldExe,
    downloadUpdate: (update, { fetch } = {}) => fetchWithRetry(update.url, { fetch, timeoutMs: DOWNLOAD_MS }),
    fetchWithRetry,
    settleUpdate,
};

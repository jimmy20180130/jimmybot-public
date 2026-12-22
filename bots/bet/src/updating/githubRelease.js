// Finds this bot's newest release on GitHub. bet and afk share the repo, so "latest" may be the other bot: only the tag prefix tells them apart.
const Logger = require('../logging/logger');
const { version: APP_VERSION } = require('../../package.json');
const { fetchWithRetry } = require('../platform');
const { isDevMode } = require('./updater');

const REPO = 'jimmy20180130/jimmybot-public';
const RELEASES_URL = `https://api.github.com/repos/${REPO}/releases?per_page=100`; // 100 is GitHub's largest page
const DOWNLOAD_PREFIX = `https://github.com/${REPO}/releases/download/`;
const TAG = /^bet-v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/;
const EXE = 'mcf-bet-bot.exe';
const SUMS = 'SHA256SUMS';
const CHECK_TIMEOUT_MS = 4000; // the bot waits for this check before it starts

const defaultLogger = new Logger('Updater');

/** The newest bet release above version, or null. Pre-releases are only offered to someone who already runs one. */
function pickRelease(releases, version) {
    const newer = releases
        .map(release => ({ release, version: TAG.exec(release.tag_name)?.[1] }))
        .filter(found => found.version && !found.release.draft && (version.includes('-') || !found.version.includes('-')) && Bun.semver.order(found.version, version) > 0)
        .sort((a, b) => Bun.semver.order(b.version, a.version));
    return newer[0] ?? null;
}

function assetUrl(release, name) {
    const url = release.assets.find(asset => asset.name === name)?.browser_download_url;
    if (!url?.startsWith(DOWNLOAD_PREFIX)) throw new Error(`${release.tag_name} 沒有 ${name}`);
    return url;
}

/** { latest, update: { url, sha256, notes } } for updater.js; null when there is nothing newer or GitHub cannot be asked, which never stops the bot */
async function fetchManifest({ version = APP_VERSION, exePath = process.execPath, logger = defaultLogger, fetch, sleep } = {}) {
    const options = { fetch, sleep, timeoutMs: CHECK_TIMEOUT_MS };
    if (isDevMode(exePath)) return null; // run from source: git pull updates it
    try {
        const found = pickRelease(await (await fetchWithRetry(RELEASES_URL, options)).json(), version);
        if (!found) return null;
        const sums = await (await fetchWithRetry(assetUrl(found.release, SUMS), options)).text();
        const sha256 = sums.split(/\r?\n/).map(line => /^([0-9a-f]{64}) [ *](.+)$/.exec(line)).find(line => line?.[2] === EXE)?.[1];
        if (!sha256) throw new Error(`${SUMS} 沒有 ${EXE}`);
        return { latest: found.version, update: { url: assetUrl(found.release, EXE), sha256, notes: `https://github.com/${REPO}/releases/tag/${found.release.tag_name}` } };
    } catch (err) {
        logger.warn(`檢查更新失敗，先用目前的版本: ${err.message}`);
        return null;
    }
}

module.exports = { fetchManifest, pickRelease };

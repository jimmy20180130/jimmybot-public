// Public build: there is no license panel, so the update helpers do nothing and createClient is never reached (license.js is a stub too).
class LicenseError extends Error {}

const unavailable = async () => { throw new LicenseError('this build has no license panel'); };

module.exports = {
    ALL_PLAYERS_ICON: 'https://minotar.net/helm/MHF_Question/64.png',
    cleanupOldExe: () => {},
    createClient: unavailable,
    downloadUpdate: unavailable,
    LicenseError,
    settleUpdate: unavailable,
};

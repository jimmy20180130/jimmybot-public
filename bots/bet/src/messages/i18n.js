const fs = require('node:fs');
const path = require('node:path');

// zh_TW only. The locale file is re-read every time, so editing text needs no restart.
// t('mc.money.summary', { sender: 'Alice' }) → replaces {sender} with Alice; a missing key returns the key itself
function t(key, vars = {}) {
    let data = {};
    try {
        data = JSON.parse(fs.readFileSync(path.join(process.cwd(), 'locales', 'zh_TW.json'), 'utf-8'));
    } catch { }

    const template = String(key).split('.').reduce((node, part) => node?.[part], data);
    if (typeof template !== 'string') return String(key);
    return template.replace(/\{(\w+)\}/g, (match, name) => vars[name] ?? match);
}

module.exports = { t };

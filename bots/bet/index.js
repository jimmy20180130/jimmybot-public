// Startup flow: read config → start Discord → manifest → validate and start each Minecraft bot → wire both sides together
const Logger = require('./src/logging/logger');
const { version: APP_VERSION } = require('./package.json');
const { readConfig } = require('./src/configuration/configService');
const DiscordBot = require('./src/discord/discordBot');
const MinecraftBot = require('./src/minecraft/bot');
const { License, fetchManifest } = require('./src/licensing/license');
const { updateKind, applyUpdate, restartProcess, cleanupOldExe, ensureLauncher, askYesNo } = require('./src/updating/updater');
const { SERVER_URL } = require('./src/licensing/serverKey');
// Any bot's key works for the update download, and the public URL is used when none is set
const byKey = version => ({ download: { server: { url: SERVER_URL }, product: 'bet', version, key: readConfig().bots?.find(bot => bot.key)?.key } });
const { syncFiles } = require('./src/updating/syncFiles');
const consoleMirror = require('./src/logging/consoleMirror');
const { startConsole } = require('./src/runtime/console');
const { runSetup } = require('./src/runtime/setup');

consoleMirror.install();
const logger = new Logger('Core', true);
const discord = new DiscordBot();
const bots = [];
const licenses = new Map(); // bot key → License
consoleMirror.setSink(entry => {
    const online = [...licenses.values()];
    const own = online.find(license => entry.line.includes(`[${license.botConfig.username}]`)
        || entry.line.includes(`[License ${license.botConfig.username}]`));
    return (own?.sendConsole(entry) || online.some(license => license.sendConsole(entry)));
});

// Publishing a file in the admin page notifies every bot's license; run only one update at a time
let filesTask = null;
// biome-ignore lint/correctness/noUnusedVariables: read by the ??= below
let restartTask = null;
let updateTask = null; // Every bot's license gets the update notice; update only once
const refreshFiles = () => filesTask ??= fetchManifest().then(manifest => manifest && syncFiles(manifest))
    .catch(err => logger.warn(`更新檔案失敗: ${err.message}`))
    .finally(() => { filesTask = null; });

function connect(mc, license) {
    mc.on('console', text => discord.sendMsg(mc.config()?.consoleChannelID, text));
    mc.on('bet', result => discord.sendBetRecord(mc.config()?.betRecordChannelID, result));
    mc.on('paymentNotification', notice => discord.sendPaymentNotification(notice));
    mc.on('command', ({ sender, command, args }) => discord.sendCommandLog('minecraft', sender, command, args));
    mc.on('sync', (type, data) => license.send(type, data));
    license.on('games', games => mc.setGames(games));
    license.on('revoke', () => mc.setGames([]));
    license.on('files', refreshFiles);
    license.on('update', info => updateTask ??= (async () => {
        logger.warn(`後台要求更新到 ${info.latest}，正在更新...`);
        await applyUpdate(info.update, byKey(info.latest));
    })().catch(err => logger.error(`更新失敗: ${err.message}`)).finally(() => { updateTask = null; }));
    // The admin page's restart restarts the whole process (same as after an update), not just the Minecraft reconnect.
    license.on('control', ({ action, text }) => {
        logger.info(`[${mc.key}] 授權伺服器指令: ${action}`);
        if (action === 'say' && typeof text === 'string' && text) mc.say(text);
        else if (action === 'stop') mc.stop();
        else if (action === 'restart') restartTask ??= restartProcess()
            .catch(err => logger.error(`重啟程序失敗: ${err.message}`))
            .finally(() => { restartTask = null; });
    });
}

// botKey null = all bots; a bot without a key ignores it on its own
discord.on('sync', (botKey, type, data) => {
    for (const [key, license] of licenses) if (botKey === null || key === botKey) license.send(type, data);
});

// Discord met an unknown user: links are global, so any bot's license gives the same answer; the first response wins
discord.centralLink = async query => {
    for (const license of licenses.values()) {
        try {
            const res = await license.link(query);
            if (res) return res;
        } catch (err) {
            logger.warn(`查詢中央綁定失敗: ${err.message}`);
        }
    }
    return null;
};

discord.on('consoleInput', (botKey, content) => {
    const mc = bots.find(bot => bot.key === botKey);
    if (!mc) {
        logger.warn(`Discord 訊息轉發失敗: 找不到 bot key=${botKey}`);
        return;
    }
    mc.say(content);
});

async function main() {
    logger.log(`正在啟動 [廢土對賭機器人 v${APP_VERSION}]`);
    cleanupOldExe(process.execPath);
    try { ensureLauncher(process.execPath, logger); }
    catch (err) { logger.warn(`更新 start.bat 失敗，下次啟動會重試: ${err.message}`); }

    await runSetup(logger);
    const config = readConfig();
    const manifest = await fetchManifest();
    await syncFiles(manifest); // Files published from the admin page (locale files etc.)
    const kind = updateKind(manifest, APP_VERSION);
    if (kind === 'forced') {
        logger.warn(`發現必要更新 ${manifest.latest}，正在更新...`);
        try {
            await applyUpdate(manifest.update, byKey(manifest.latest));
        } catch (err) {
            logger.error(`更新失敗: ${err.message}`);
            process.exit(1); // A required update that fails must not let any bot connect or start
        }
    } else if (kind === 'optional') {
        const yes = await askYesNo(`發現新版本 ${manifest.latest} (${manifest.update?.notes ?? ''})，要更新嗎? (y/N，10 秒後自動略過)`);
        if (yes) {
            try {
                await applyUpdate(manifest.update, byKey(manifest.latest));
            } catch (err) {
                logger.error(`更新失敗: ${err.message}`);
            }
        }
    }

    await discord.start();
    if (!discord.client.isReady()) {
        logger.error('Discord Bot 啟動失敗，請檢查網路狀況並確保設定檔設置正確');
        process.exit(1);
    }

    // Open the console only after the update prompt ends, so two readline instances never read stdin at once
    startConsole(bots, logger);

    // Keep bots in config order (the terminal addresses bots by number); validate in parallel so one stuck bot does not block the others
    await Promise.all(config.bots.map(async botConfig => {
        const license = new License({ botConfig, manifest, version: APP_VERSION });
        const mc = new MinecraftBot(botConfig, {
            rankPerks: (discordId, botKey) => discord.rankPerks(discordId, botKey),
            centralLink: query => license.link(query),
        });
        bots.push(mc);
        licenses.set(mc.key, license);
        license.on('connected', consoleMirror.flush);
        connect(mc, license);
        // The key binds the bot's Minecraft account: log in to Microsoft first to get the uuid, then validate and download the games before connecting to Minecraft
        // If login fails, connect anyway and validate once the uuid is known
        const account = await mc.login().catch(err => mc.logger.warn(`Microsoft 登入失敗: ${err.message}`));
        if (account) mc.setGames(await license.start(account));
        else mc.once('online', account => {
            license.start(account)
                .then(games => mc.setGames(games))
                .catch(err => mc.logger.warn(`授權驗證失敗: ${err.message}`));
        });
        mc.start().catch(err => mc.logger.error(`啟動連線失敗: ${err.message}`));
    }));
}

main().catch(err => {
    logger.error(`啟動失敗: ${err?.message || err}`);
    process.exit(1);
});

const SignIn = require('../../models/signIn');
const { t } = require('../../messages/i18n');
const { withLock } = require('../../database/lock');

function getTransferErrorMessage(err) {
    return err?.error?.message || err?.message || t('common.unknownError');
}

function isTransferStateUncertain(err) {
    return err?.error?.code === 'timeout' || err?.code === 'timeout';
}

function isCompletedStatus(status) {
    return ['paid', 'skipped'].includes(status?.e)
        && ['paid', 'skipped'].includes(status?.c);
}

function hasUncertainStatus(status) {
    return status?.e === 'uncertain' || status?.c === 'uncertain';
}

// Sum of the sign-in rewards of all ranks (a player without a Discord link gets the "unlinked" rank's reward)
function resolveSignInReward(ctx, user, sender) {
    const reward = ctx.perks(user.discordid).daily;
    ctx.logger.info(`[signin] 身份組獎勵: ${sender} discord=${user.discordid || '-'} bot=${ctx.key} reward=e:${reward.e},c:${reward.c}`);
    return reward;
}

async function execute(ctx, { sender, playeruuid, user }) {
    const botName = ctx.key;

    return withLock(`money:${botName}:${playeruuid}`, async () => {
        let claimRecord = SignIn.getTodayRecord(playeruuid, botName);
        let claim = claimRecord ? SignIn.parseRewardAmount(claimRecord.rewardAmount) : null;
        const updateClaim = () => {
            SignIn.updateClaim(claimRecord.id, claim);
            ctx.emit('sync', 'signin', SignIn.getById(claimRecord.id));
        };

        if (claimRecord && !claim?.status) {
            ctx.say(t('mc.signin.alreadySigned', { sender, botName }));
            return;
        }

        if (!claimRecord) {
            const reward = resolveSignInReward(ctx, user, sender);

            if (reward.e <= 0 && reward.c <= 0) {
                ctx.say(t('mc.signin.noReward', { sender }));
                return;
            }

            claimRecord = SignIn.createClaim(playeruuid, botName, reward);
            claim = SignIn.parseRewardAmount(claimRecord.rewardAmount);
            ctx.logger.info(
                `[signin] 建立簽到 claim: ${sender} (${playeruuid}) bot=${botName} `
                + `reward=${JSON.stringify({ e: claim.e, c: claim.c })}`
            );
        }

        claim.status = claim.status || {
            e: Number(claim.e || 0) > 0 ? 'pending' : 'skipped',
            c: Number(claim.c || 0) > 0 ? 'pending' : 'skipped'
        };
        claim.errors = claim.errors || { e: null, c: null };

        let repairedProcessingState = false;
        for (const key of ['e', 'c']) {
            if (claim.status[key] === 'processing') {
                claim.status[key] = 'uncertain';
                claim.errors[key] = '付款結果不確定，請聯絡管理員確認';
                repairedProcessingState = true;
            }
        }
        if (repairedProcessingState) {
            updateClaim();
        }

        if (isCompletedStatus(claim.status)) {
            ctx.say(t('mc.signin.alreadySigned', { sender, botName }));
            return;
        }

        const payoutErrors = { e: null, c: null };

        const payCurrency = async (key, currency, amount) => {
            if (!['pending', 'failed'].includes(claim.status[key])) {
                return;
            }

            claim.status[key] = 'processing';
            claim.errors[key] = null;
            updateClaim();

            try {
                await ctx.pay(sender, amount, currency);
                claim.status[key] = 'paid';
                claim.errors[key] = null;
                updateClaim();
                ctx.logger.info(`[signin] 簽到付款成功: ${sender} ${amount} ${currency} bot=${botName}`);
            } catch (err) {
                const message = getTransferErrorMessage(err);
                const uncertain = isTransferStateUncertain(err);

                claim.status[key] = uncertain ? 'uncertain' : 'failed';
                claim.errors[key] = uncertain
                    ? `付款結果不確定: ${message}`
                    : message;
                payoutErrors[key] = err;
                updateClaim();

                ctx.logger.error(
                    `[${botName}] 發放簽到獎勵 ${amount} ${currency} 給 ${sender} `
                    + `失敗 (${claim.status[key]}): ${message}`
                );
            }
        };

        if (Number(claim.e || 0) > 0) {
            await payCurrency('e', 'emerald', Number(claim.e));
        }

        if (Number(claim.c || 0) > 0) {
            await payCurrency('c', 'coin', Number(claim.c));
        }

        const signInData = SignIn.getSignInData(playeruuid, botName);
        const streakMsg = t('mc.signin.streak', { streak: signInData.streak, total: signInData.total });

        if (isCompletedStatus(claim.status)) {
            ctx.say(t('mc.signin.success', { sender, streakMsg }));
            return;
        }

        const errorParts = [];
        if (!['paid', 'skipped'].includes(claim.status.e)) {
            const error = claim.errors.e || getTransferErrorMessage(payoutErrors.e);
            errorParts.push(t('mc.signin.emeraldFail', { error: String(error).slice(0, 30) }));
        }
        if (!['paid', 'skipped'].includes(claim.status.c)) {
            const error = claim.errors.c || getTransferErrorMessage(payoutErrors.c);
            errorParts.push(t('mc.signin.coinFail', { error: String(error).slice(0, 30) }));
        }

        if (hasUncertainStatus(claim.status)) {
            ctx.logger.warn(
                `[signin] ${sender} 有付款結果不確定的簽到 claim，為避免重複付款已停止自動重試:`
                + `claim=${claimRecord.id}`
            );
        }

        ctx.say(t('mc.signin.partialError', { sender, streakMsg, errors: errorParts.join('，') }));
    });
}

module.exports = {
    name: 'signIn',
    description: '簽到',
    aliases: ['daily', '簽到'],
    execute
};

import { createRequire } from 'node:module';
import { expect, test } from 'bun:test';
import fc from 'fast-check';

const require = createRequire(import.meta.url);
const { payoutOf } = require('../src/messages/format.js');
const normal = require('../src/minecraft/games/normal.js');
const DEFAULTS = require('../src/minecraft/betDefaults.js');

// Odds and bonuses are written with at most 2 decimals everywhere (config, roles, the /設定 command), so work in hundredths.
const hundredths = fc.integer({ min: 0, max: 100000 }); // 0.00 .. 1000.00
const amount = fc.oneof(fc.integer({ min: 1, max: 1_000_000 }), fc.integer({ min: 1, max: 2_000_000_000 }));
const exact = (a, h) => Number((BigInt(a) * BigInt(h)) / 100n); // floor(a * h / 100) in integers: the reference
const bet = (a, eh, bh, currency = 'emerald') => ({ amount: a, currency, bonusOdds: bh / 100, settings: { eodds: eh / 100, codds: eh / 100 } });

test('payoutOf is floor(amount * odds) exactly: an integer that never invents a unit and loses less than one', () => {
    fc.assert(fc.property(amount, hundredths, (a, h) => {
        const p = payoutOf(a, h / 100);
        expect(Number.isSafeInteger(p)).toBe(true);
        expect(p).toBe(exact(a, h));
        expect(p * 100).toBeLessThanOrEqual(a * h);
        expect(a * h).toBeLessThan((p + 1) * 100);
    }), { numRuns: 500 });
});

test('maxPayout (odds plus role bonus) equals the integer reference, for both currencies', () => {
    fc.assert(fc.property(amount, hundredths, hundredths, fc.constantFrom('emerald', 'coin'), (a, eh, bh, currency) => {
        expect(normal.maxPayout(bet(a, eh, bh, currency))).toBe(exact(a, eh + bh));
    }), { numRuns: 500 });
});

test('splitting a bet never makes money: payout(a) + payout(b) is payout(a + b) or one unit less', () => {
    fc.assert(fc.property(amount, amount, hundredths, (a, b, h) => {
        const whole = payoutOf(a + b, h / 100), parts = payoutOf(a, h / 100) + payoutOf(b, h / 100);
        expect(parts).toBeLessThanOrEqual(whole);
        expect(whole - parts).toBeLessThanOrEqual(1);
    }), { numRuns: 300 });
});

test('payout grows with the bet and the odds, and odds 1 gives the stake back', () => {
    fc.assert(fc.property(amount, fc.integer({ min: 0, max: 1000 }), hundredths, (a, d, h) => {
        expect(payoutOf(a + d, h / 100)).toBeGreaterThanOrEqual(payoutOf(a, h / 100));
        expect(payoutOf(a, (h + d) / 100)).toBeGreaterThanOrEqual(payoutOf(a, h / 100));
        expect(payoutOf(a, 1)).toBe(a);
        expect(payoutOf(a, 0)).toBe(0);
    }), { numRuns: 300 });
});

test('payout is never NaN or negative for missing / garbage odds', () => {
    fc.assert(fc.property(amount, fc.constantFrom(undefined, null, 0, '', NaN), (a, odds) => {
        const p = payoutOf(a, odds);
        expect(Number.isInteger(p) && p >= 0).toBe(true);
    }));
});

// Original cases: the float traps the Decimal arithmetic is there for
test('examples: 100 x 1.15 is 115 (not 114), the default 1.85 odds on whole stakes', () => {
    expect(payoutOf(100, 1.15)).toBe(115);
    expect(100 * 1.15).not.toBe(115); // the plain float multiplication this guards against
    expect(payoutOf(1, DEFAULTS.eodds)).toBe(1);
    expect(payoutOf(20, DEFAULTS.eodds)).toBe(37);
    expect(normal.maxPayout(bet(1000000, 185, 0))).toBe(1850000);
    expect(normal.maxPayout(bet(7, 185, 10))).toBe(13); // 7 * 1.95 = 13.65
});

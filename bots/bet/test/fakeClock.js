// Tests that wait run on fake time, so a 15 s timeout takes no real time.
import { jest } from 'bun:test';

const clock = { date: () => Date.now(), sleep: ms => new Promise(resolve => setTimeout(resolve, ms)) };

/** Runs work(clock), jumping to the next timer whenever nothing else can run. */
export async function withFakeClock(work) {
    jest.useFakeTimers();
    try {
        let running = true;
        const result = work(clock).finally(() => { running = false; });
        result.catch(() => {}); // Reported by the return below
        while (running) {
            await new Promise(resolve => setImmediate(resolve));
            if (running && jest.getTimerCount() > 0) jest.advanceTimersToNextTimer();
        }
        return await result;
    } finally {
        jest.useRealTimers();
    }
}

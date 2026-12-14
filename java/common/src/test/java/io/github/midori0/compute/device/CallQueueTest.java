package io.github.midori0.compute.device;

import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class CallQueueTest {
    private static final long BUDGET = 1_000_000;

    /** A fake clock and a runner whose calls each take {@code cost} nanoseconds of it. */
    private static final class Recorder implements CallQueue.Runner {
        long now;
        long cost = 100_000;
        final List<String> ran = new ArrayList<>();
        final List<String> refused = new ArrayList<>();

        @Override
        public void run(CallQueue.Call call) {
            now += cost;
            ran.add(call.computer() + ":" + call.id());
        }

        @Override
        public void refuse(CallQueue.Call call, String message) {
            refused.add(call.computer() + ":" + call.id());
        }
    }

    private static CallQueue.Call call(int computer, int id) {
        return new CallQueue.Call(computer, id, "inventory.size", List.of("chest_0"));
    }

    @Test
    void runsCallsUntilTheTicksBudgetIsSpentAndChargesOverrunsToTheNextTick() {
        Recorder r = new Recorder();
        CallQueue q = new CallQueue(BUDGET, () -> r.now);
        r.cost = 400_000;
        for (int i = 1; i <= 10; i++) q.add(call(i, 1), r);

        // 0, 400 and 800 µs used are under the 1 ms budget, so three calls run, using 1.2 ms.
        assertEquals(3, q.drain(r));
        assertFalse(q.hasBudget());
        // More draining in the same tick runs nothing.
        assertEquals(0, q.drain(r));
        // The next tick starts 200 µs in debt: two calls fit.
        q.newTick();
        assertEquals(2, q.drain(r));
        // A tick with nothing to do pays the debt off.
        q.newTick();
        q.newTick();
        assertTrue(q.hasBudget());
        assertEquals(List.of("1:1", "2:1", "3:1", "4:1", "5:1"), r.ran);
    }

    @Test
    void computersTakeTurns() {
        Recorder r = new Recorder();
        CallQueue q = new CallQueue(BUDGET, () -> r.now);
        q.add(call(1, 1), r);
        q.add(call(1, 2), r);
        q.add(call(1, 3), r);
        q.add(call(2, 1), r);
        q.add(call(3, 1), r);
        q.drain(r);
        assertEquals(List.of("1:1", "2:1", "3:1", "1:2", "1:3"), r.ran);
        assertTrue(q.isEmpty());
    }

    @Test
    void cancelledCallsNeverRun() {
        Recorder r = new Recorder();
        CallQueue q = new CallQueue(BUDGET, () -> r.now);
        q.add(call(1, 1), r);
        q.add(call(1, 2), r);
        q.add(call(2, 1), r);
        q.add(call(3, 1), r);
        assertTrue(q.cancel(1, 1));
        assertFalse(q.cancel(1, 1), "already cancelled");
        assertFalse(q.cancel(4, 1), "never queued");
        q.cancelAll(2);
        q.drain(r);
        assertEquals(List.of("1:2", "3:1"), r.ran);
        // Calls that have run can't be cancelled.
        assertFalse(q.cancel(1, 2));

        q.add(call(5, 1), r);
        q.clear();
        assertTrue(q.isEmpty());
        assertEquals(0, q.drain(r));
    }

    @Test
    void refusesCallsBeyondTheCapPerComputer() {
        Recorder r = new Recorder();
        CallQueue q = new CallQueue(BUDGET, () -> r.now);
        for (int i = 1; i <= CallQueue.MAX_PER_COMPUTER; i++) assertTrue(q.add(call(1, i), r));
        assertFalse(q.add(call(1, 99), r));
        assertTrue(q.add(call(2, 1), r), "other computers are unaffected");
        assertEquals(List.of("1:99"), r.refused);
    }
}

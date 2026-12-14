package io.github.midori0.compute.device;

import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.function.LongSupplier;

/**
 * Calls from programs that must run on the server thread, waiting their turn.
 *
 * <p>The bridge thread adds calls as they arrive; the server thread runs them with
 * {@link #drain}, as often as it likes, but all runs between two {@link #newTick} calls
 * share one time budget. A call that overruns the budget is charged to the next tick, so a
 * program whose calls are slow gets fewer of them rather than slowing the server down.
 *
 * <p>Computers take turns: each turn runs one call of the computer that has waited
 * longest, and a computer with more calls waiting goes to the back. A program waits for
 * each call's reply before making the next, so it can never have more than one call in
 * the queue; the cap per computer only guards against a VM that misbehaves.
 */
public final class CallQueue {
    /** The most calls one computer may have waiting. */
    public static final int MAX_PER_COMPUTER = 8;

    /** A call from computer {@code computer}'s program, with the VM's call ID. */
    public record Call(int computer, int id, String method, List<Object> args) {
    }

    /** Runs calls on the server thread and replies to them. */
    public interface Runner {
        /** Runs {@code call} and sends its reply. */
        void run(Call call);

        /** Refuses a call that couldn't be queued, replying with an error. */
        void refuse(Call call, String message);
    }

    private final long budgetNanos;
    private final LongSupplier clock;
    /** Each computer's calls, oldest first; insertion order is the order of turns. */
    private final Map<Integer, ArrayDeque<Call>> waiting = new HashMap<>();
    private final ArrayDeque<Integer> turns = new ArrayDeque<>();
    /** Time spent running calls in this tick (server thread only). */
    private long used;
    /** Calls run, and the time they took, since the queue was made (written by the server thread). */
    private volatile long ranTotal;
    private volatile long nanosTotal;

    public CallQueue(long budgetNanos, LongSupplier clock) {
        this.budgetNanos = budgetNanos;
        this.clock = clock;
    }

    /**
     * Queues a call (any thread). Returns {@code false}, refusing it, if its computer
     * already has {@link #MAX_PER_COMPUTER} calls waiting.
     */
    public boolean add(Call call, Runner runner) {
        synchronized (this) {
            ArrayDeque<Call> calls = waiting.get(call.computer());
            if (calls == null) {
                calls = new ArrayDeque<>();
                waiting.put(call.computer(), calls);
                turns.add(call.computer());
            }
            if (calls.size() < MAX_PER_COMPUTER) {
                calls.add(call);
                return true;
            }
        }
        runner.refuse(call, "too many calls waiting");
        return false;
    }

    /** Drops a call that hasn't started yet (any thread). Returns whether it was waiting. */
    public synchronized boolean cancel(int computer, int id) {
        ArrayDeque<Call> calls = waiting.get(computer);
        if (calls == null) return false;
        for (Iterator<Call> it = calls.iterator(); it.hasNext(); ) {
            if (it.next().id() == id) {
                it.remove();
                if (calls.isEmpty()) forget(computer);
                return true;
            }
        }
        return false;
    }

    /** Drops every call of a computer that stopped (any thread). */
    public synchronized void cancelAll(int computer) {
        if (waiting.containsKey(computer)) forget(computer);
    }

    /** Drops every call: the VM that made them is gone (any thread). */
    public synchronized void clear() {
        waiting.clear();
        turns.clear();
    }

    public synchronized boolean isEmpty() {
        return turns.isEmpty();
    }

    private void forget(int computer) {
        waiting.remove(computer);
        turns.remove(computer);
    }

    /** Starts a new tick's budget, less what the last tick overran it by (server thread). */
    public void newTick() {
        used = Math.max(0, used - budgetNanos);
    }

    /** Whether this tick's budget has time left (server thread). */
    public boolean hasBudget() {
        return used < budgetNanos;
    }

    /**
     * Runs waiting calls until none are left or this tick's budget is spent (server
     * thread). Returns how many ran.
     */
    public int drain(Runner runner) {
        int ran = 0;
        while (used < budgetNanos) {
            Call call = next();
            if (call == null) break;
            long start = clock.getAsLong();
            try {
                runner.run(call);
            } finally {
                long took = clock.getAsLong() - start;
                used += took;
                nanosTotal += took;
                ranTotal++;
            }
            ran++;
        }
        return ran;
    }

    /** How many calls have run, ever (any thread). */
    public long ranTotal() {
        return ranTotal;
    }

    /** The time all calls ever run took (any thread). */
    public long nanosTotal() {
        return nanosTotal;
    }

    /** Takes the next call in turn, or null. */
    private synchronized Call next() {
        Integer computer = turns.poll();
        if (computer == null) return null;
        ArrayDeque<Call> calls = waiting.get(computer);
        Call call = calls.poll();
        if (calls.isEmpty()) {
            waiting.remove(computer);
        } else {
            turns.add(computer);
        }
        return call;
    }
}

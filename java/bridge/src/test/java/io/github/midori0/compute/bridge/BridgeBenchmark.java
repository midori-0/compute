package io.github.midori0.compute.bridge;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicLong;

/**
 * Measures the bridge against the real VM: small round trips
 * per second with many in flight, and the latency of one at a time. Each round trip is a
 * {@link Messages#PING} that the VM answers with a {@link Messages#PONG}.
 *
 * <p>Run it with {@code ./gradlew -Pcompute.bridgeOnly :bridge:benchmark}.
 */
public final class BridgeBenchmark {
    private static final byte[] PAYLOAD = new byte[8];

    private BridgeBenchmark() {
    }

    public static void main(String[] args) throws Exception {
        Path binary = Path.of(System.getProperty("compute.vm.binary"));
        Path runDir = Files.createTempDirectory("compute-benchmark");
        AtomicLong answered = new AtomicLong();
        try (LocalVmHost host = new LocalVmHost(binary, runDir, Duration.ofSeconds(10))) {
            host.start();
            host.transport().setListener(new VmTransport.Listener() {
                @Override
                public void onMessage(int kind, int computer, int call, byte[] payload) {
                    if (kind == Messages.PONG) answered.incrementAndGet();
                }

                @Override
                public void onClosed() {
                }
            });
            host.startTransport();
            VmTransport transport = host.transport();

            for (int window : new int[] {16, 256, 1024}) {
                throughput(transport, answered, window, Duration.ofSeconds(1));
                double rate = throughput(transport, answered, window, Duration.ofSeconds(3));
                System.out.printf("round trips per second, %d in flight: %,.0f%n", window, rate);
            }
            latencies(transport, answered, 50_000);
            long[] nanos = latencies(transport, answered, 200_000);
            Arrays.sort(nanos);
            System.out.printf("latency one at a time: p50 %.1f us, p90 %.1f us, p99 %.1f us, p99.9 %.1f us, max %.1f us%n",
                percentile(nanos, 50), percentile(nanos, 90), percentile(nanos, 99), percentile(nanos, 99.9),
                nanos[nanos.length - 1] / 1000.0);
        }
    }

    /** Keeps {@code window} pings in flight for {@code time}; returns the answers per second. */
    private static double throughput(VmTransport transport, AtomicLong answered, int window, Duration time) {
        long first = answered.get();
        long sent = first;
        long start = System.nanoTime();
        long end = start + time.toNanos();
        while (System.nanoTime() < end) {
            if (sent - answered.get() < window) {
                if (!transport.send(Messages.PING, 0, (int) sent, PAYLOAD)) throw new IllegalStateException("VM gone");
                sent++;
            } else {
                Thread.onSpinWait();
            }
        }
        long done = answered.get() - first;
        double seconds = (System.nanoTime() - start) / 1e9;
        while (answered.get() < sent) Thread.onSpinWait();
        return done / seconds;
    }

    /** Sends {@code n} pings one at a time; returns each round trip's time. */
    private static long[] latencies(VmTransport transport, AtomicLong answered, int n) {
        long[] nanos = new long[n];
        for (int i = 0; i < n; i++) {
            long before = answered.get();
            long start = System.nanoTime();
            if (!transport.send(Messages.PING, 0, i, PAYLOAD)) throw new IllegalStateException("VM gone");
            while (answered.get() == before) Thread.onSpinWait();
            nanos[i] = System.nanoTime() - start;
        }
        return nanos;
    }

    private static double percentile(long[] sorted, double p) {
        int i = (int) Math.min(sorted.length - 1, Math.ceil(p / 100 * sorted.length) - 1);
        return sorted[Math.max(0, i)] / 1000.0;
    }
}

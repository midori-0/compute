package io.github.midori0.compute.cable;

import it.unimi.dsi.fastutil.longs.Long2IntOpenHashMap;
import it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap;
import it.unimi.dsi.fastutil.longs.LongArrayFIFOQueue;
import it.unimi.dsi.fastutil.longs.LongArraySet;
import it.unimi.dsi.fastutil.longs.LongOpenHashSet;
import it.unimi.dsi.fastutil.longs.LongSet;
import it.unimi.dsi.fastutil.longs.LongSets;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

/**
 * The cable networks of one level: which cable blocks and computers are connected, and
 * the devices on each network with their names.
 *
 * <p>The graph's nodes are cable blocks and computers. Cable blocks next to each other are
 * linked, and a cable block is linked to a computer by a connector on it that faces the
 * computer and is on, so networks that meet at a computer are one network. Devices aren't
 * nodes: they belong to the network of the cable their connector is on.
 *
 * <p>The graph changes incrementally. Adding a link merges two networks by moving the
 * smaller into the larger. Removing one searches from each of its ends at once, a step at a
 * time each, and stops as soon as the ends meet again or all but one have run out of
 * nodes; what ran out becomes a network of its own. Breaking a cable at the edge of a big
 * network therefore visits a few nodes, not the whole network.
 *
 * <p>Nothing here touches the world, so it can be tested on its own; {@link LevelCables}
 * feeds it what the world holds and reads back what changed. Server thread only.
 */
public final class CableNetworks {
    /** The most cable blocks a network may have. Placing one more is refused. */
    public static final int MAX_CABLES = 4096;

    /** A connected set of cables and computers, and the devices on it. */
    public static final class Network {
        final LongOpenHashSet cables = new LongOpenHashSet();
        final LongOpenHashSet computers = new LongOpenHashSet();
        /** Devices by name, so lists come out sorted. */
        final TreeMap<String, Connector> devices = new TreeMap<>();
        /** Lower bound on the lowest free automatic index per block-path prefix. */
        final Map<String, Integer> nextFree = new HashMap<>();
        /** Whether its plates were lit when the world last caught up with it. */
        boolean lit;
        /** Merged into another network, or emptied. */
        boolean dead;

        /** Records that {@code name} left {@link #devices}, lowering its prefix's free-index hint. */
        void released(String name) {
            if (name == null) return;
            int sep = name.lastIndexOf('_');
            if (sep <= 0 || sep + 1 >= name.length()) return;
            if (name.length() > sep + 2 && name.charAt(sep + 1) == '0') return;
            int idx = 0;
            for (int i = sep + 1; i < name.length(); i++) {
                char ch = name.charAt(i);
                if (ch < '0' || ch > '9') return;
                if (idx > (Integer.MAX_VALUE - (ch - '0')) / 10) return;
                idx = idx * 10 + (ch - '0');
            }
            String base = name.substring(0, sep);
            Integer cur = nextFree.get(base);
            if (cur != null && idx < cur) nextFree.put(base, idx);
        }

        public int cableCount() {
            return cables.size();
        }

        public boolean hasComputer() {
            return !computers.isEmpty();
        }

        /** The positions of the computers on it, as {@link BlockPos#asLong}. */
        public LongSet computers() {
            return LongSets.unmodifiable(computers);
        }

        /** Its devices, sorted by name. */
        public Collection<Connector> devices() {
            return Collections.unmodifiableCollection(devices.values());
        }

        public Connector device(String name) {
            return devices.get(name);
        }

        private int nodeCount() {
            return cables.size() + computers.size();
        }
    }

    private static final class Node {
        final long pos;
        final boolean computer;
        final LongArraySet links = new LongArraySet(6);
        /** A cable's connectors; empty for computers. */
        final List<Connector> connectors;
        Network network;

        Node(long pos, boolean computer, List<Connector> connectors) {
            this.pos = pos;
            this.computer = computer;
            this.connectors = connectors;
        }
    }

    private final Long2ObjectOpenHashMap<Node> nodes = new Long2ObjectOpenHashMap<>();
    private long joinCount;
    private final LongOpenHashSet changedComputers = new LongOpenHashSet();
    private final Set<Connector> changedConnectors = Collections.newSetFromMap(new IdentityHashMap<>());
    private final Set<Network> changedNetworks = Collections.newSetFromMap(new IdentityHashMap<>());
    /** Nodes the last split visited (for tests). */
    int lastVisited;

    /** The network of the cable or computer at {@code pos}, or null. */
    public Network networkAt(long pos) {
        Node n = nodes.get(pos);
        return n == null ? null : n.network;
    }

    public boolean hasCable(long pos) {
        Node n = nodes.get(pos);
        return n != null && !n.computer;
    }

    // ---- changes ----

    /** Adds the cable block at {@code pos} with its connectors. */
    public void addCable(long pos, List<Connector> connectors) {
        if (nodes.containsKey(pos)) removeCable(pos);
        Node node = new Node(pos, false, new ArrayList<>(connectors));
        Network network = new Network();
        network.cables.add(pos);
        node.network = network;
        nodes.put(pos, node);
        changedNetworks.add(network);
        for (Direction d : Direction.values()) {
            Node other = nodes.get(BlockPos.offset(pos, d));
            if (other != null && !other.computer) link(node, other);
        }
        for (Connector c : node.connectors) register(c);
    }

    /** Removes the cable block at {@code pos}, splitting its network if that cuts it apart. */
    public void removeCable(long pos) {
        Node node = nodes.get(pos);
        if (node == null || node.computer) return;
        for (Connector c : node.connectors) unregister(c);
        detach(node);
    }

    /** Replaces the connectors of the cable at {@code pos}. */
    public void setConnectors(long pos, List<Connector> connectors) {
        Node node = nodes.get(pos);
        if (node == null || node.computer) return;
        for (Connector c : List.copyOf(node.connectors)) {
            if (!connectors.contains(c)) {
                unregister(c);
                node.connectors.remove(c);
            }
        }
        for (Connector c : connectors) {
            if (!node.connectors.contains(c)) {
                node.connectors.add(c);
                register(c);
            }
        }
    }

    /** Takes in a change to a connector: turned on or off, or facing something new. */
    public void update(Connector c) {
        Node node = nodes.get(c.cable);
        if (node == null || !node.connectors.contains(c)) return;
        Network before = node.network;
        // Still linking the same computer: nothing to do. (Unlinking and linking again could
        // split and merge the whole network for nothing.)
        if (c.registered == Connector.Target.COMPUTER && c.enabled && c.target == Connector.Target.COMPUTER) return;
        if (c.registered == Connector.Target.DEVICE && c.enabled && c.target == Connector.Target.DEVICE
            && before.devices.get(c.name) == c) {
            // Still the same device: keep its name and age, just tell computers if its
            // types changed.
            if (isAutoName(c.name, c.blockPath) || c.customName) {
                markComputers(before);
                return;
            }
        }
        unregister(c);
        register(c);
    }

    /**
     * Renames the device of connector {@code c}. A blank name goes back to an automatic one.
     * Returns false, changing nothing, if another device on its network has the name.
     */
    public boolean rename(Connector c, String name) {
        boolean blank = name == null || name.isBlank();
        Network network = c.registered == Connector.Target.DEVICE ? nodes.get(c.cable).network : null;
        if (network == null) {
            c.name = blank ? null : name;
            c.customName = !blank;
            changedConnectors.add(c);
            return true;
        }
        if (!blank) {
            Connector other = network.devices.get(name);
            if (other != null && other != c) return false;
        }
        String oldName = c.name;
        network.devices.remove(oldName);
        network.released(oldName);
        if (blank) {
            c.customName = false;
            c.name = null;
            addDevice(network, c);
        } else {
            c.name = name;
            c.customName = true;
            network.devices.put(name, c);
            changedConnectors.add(c);
        }
        markComputers(network);
        return true;
    }

    // ---- what changed, for LevelCables ----

    /** Computers whose devices may have changed since the last call. */
    public LongSet takeChangedComputers() {
        if (changedComputers.isEmpty()) return LongSets.EMPTY_SET;
        LongSet out = new LongOpenHashSet(changedComputers);
        changedComputers.clear();
        return out;
    }

    /** Connectors whose name or light may have changed since the last call. */
    public Set<Connector> takeChangedConnectors() {
        if (changedConnectors.isEmpty()) return Set.of();
        Set<Connector> out = Collections.newSetFromMap(new IdentityHashMap<>());
        out.addAll(changedConnectors);
        changedConnectors.clear();
        return out;
    }

    /** Networks that changed since the last call, without those merged away since. */
    public List<Network> takeChangedNetworks() {
        if (changedNetworks.isEmpty()) return List.of();
        List<Network> out = new ArrayList<>(changedNetworks.size());
        for (Network n : changedNetworks) if (!n.dead) out.add(n);
        changedNetworks.clear();
        return out;
    }

    /** The connectors on the cables of {@code network}. */
    public List<Connector> connectors(Network network) {
        List<Connector> out = new ArrayList<>();
        for (long p : network.cables) out.addAll(nodes.get(p).connectors);
        return out;
    }

    // ---- limits ----

    /**
     * How many cable blocks the network would have with a new cable at {@code pos}, linked
     * to the cables next to it and to the computers in {@code computers}.
     */
    public int cablesIfAdded(long pos, long... computers) {
        Set<Network> joined = Collections.newSetFromMap(new IdentityHashMap<>());
        for (Direction d : Direction.values()) {
            Node n = nodes.get(BlockPos.offset(pos, d));
            if (n != null && !n.computer) joined.add(n.network);
        }
        for (long c : computers) {
            Node n = nodes.get(c);
            if (n != null) joined.add(n.network);
        }
        int total = nodes.containsKey(pos) ? 0 : 1;
        for (Network n : joined) total += n.cableCount();
        return total;
    }

    /** How many cable blocks there would be with the cable at {@code cable} linked to a computer. */
    public int cablesIfLinked(long cable, long computer) {
        Network a = networkAt(cable);
        Network b = networkAt(computer);
        int total = a == null ? 1 : a.cableCount();
        if (b != null && b != a) total += b.cableCount();
        return total;
    }

    // ---- registration of connectors ----

    private void register(Connector c) {
        Node node = nodes.get(c.cable);
        changedConnectors.add(c);
        if (node == null || !c.enabled || c.target == Connector.Target.NOTHING) {
            c.registered = Connector.Target.NOTHING;
            return;
        }
        if (c.target == Connector.Target.COMPUTER) {
            long pos = c.targetPos();
            Node computer = nodes.get(pos);
            if (computer == null) {
                computer = new Node(pos, true, List.of());
                Network network = new Network();
                network.computers.add(pos);
                computer.network = network;
                nodes.put(pos, computer);
            } else if (!computer.computer) {
                // A cable sits where the connector expects a computer: stale, ignore.
                c.registered = Connector.Target.NOTHING;
                return;
            }
            changedComputers.add(pos);
            link(node, computer);
            c.registered = Connector.Target.COMPUTER;
        } else {
            c.joined = ++joinCount;
            addDevice(node.network, c);
            c.registered = Connector.Target.DEVICE;
            markComputers(node.network);
        }
    }

    private void unregister(Connector c) {
        Node node = nodes.get(c.cable);
        changedConnectors.add(c);
        Connector.Target was = c.registered;
        c.registered = Connector.Target.NOTHING;
        if (node == null) return;
        if (was == Connector.Target.DEVICE) {
            Network network = node.network;
            if (network.devices.get(c.name) == c) {
                network.devices.remove(c.name);
                network.released(c.name);
            }
            markComputers(network);
        } else if (was == Connector.Target.COMPUTER) {
            Node computer = nodes.get(c.targetPos());
            if (computer != null && computer.computer) {
                changedComputers.add(computer.pos);
                unlink(node, computer);
            }
        }
    }

    /**
     * Puts {@code c} on {@code network} under its name, if it has one and that name is free
     * or held by a device that joined later (which is renumbered instead); otherwise under
     * the lowest free automatic name.
     */
    private void addDevice(Network network, Connector c) {
        String name = c.name;
        if (name != null && !c.customName && !isAutoName(name, c.blockPath)) name = null;
        if (name != null) {
            Connector other = network.devices.get(name);
            if (other != null && other != c) {
                if (other.joined < c.joined) {
                    name = null;
                } else {
                    network.devices.put(name, c);
                    other.customName = false;
                    other.name = freeName(network, other.blockPath);
                    network.devices.put(other.name, other);
                    changedConnectors.add(other);
                    return;
                }
            }
        }
        if (name == null) {
            c.customName = false;
            name = freeName(network, c.blockPath);
        }
        if (!name.equals(c.name)) changedConnectors.add(c);
        c.name = name;
        network.devices.put(name, c);
    }

    /** The lowest-numbered automatic name for {@code path} that {@code network} doesn't use. */
    private static String freeName(Network network, String path) {
        String base = path.isEmpty() ? "device" : path;
        int i = network.nextFree.getOrDefault(base, 0);
        while (true) {
            String name = base + "_" + i;
            if (!network.devices.containsKey(name)) {
                network.nextFree.put(base, i + 1);
                return name;
            }
            i++;
        }
    }

    /** Whether {@code name} is an automatic name for a block with ID path {@code path}. */
    static boolean isAutoName(String name, String path) {
        if (name == null) return false;
        String base = path.isEmpty() ? "device" : path;
        int n = base.length();
        if (name.length() < n + 2 || !name.startsWith(base) || name.charAt(n) != '_') return false;
        for (int i = n + 1; i < name.length(); i++) {
            if (!Character.isDigit(name.charAt(i))) return false;
        }
        return name.length() == n + 2 || name.charAt(n + 1) != '0';
    }

    private void markComputers(Network network) {
        changedComputers.addAll(network.computers);
    }

    // ---- links ----

    private void link(Node a, Node b) {
        a.links.add(b.pos);
        b.links.add(a.pos);
        if (a.network != b.network) merge(a.network, b.network);
    }

    private void unlink(Node a, Node b) {
        a.links.remove(b.pos);
        b.links.remove(a.pos);
        if (dropIfLoneComputer(b) | dropIfLoneComputer(a)) return;
        split(a.network, new long[] {a.pos, b.pos});
    }

    /** Removes a computer left with no links. Returns whether it did. */
    private boolean dropIfLoneComputer(Node n) {
        if (!n.computer || !n.links.isEmpty()) return false;
        nodes.remove(n.pos);
        n.network.computers.remove(n.pos);
        changedComputers.add(n.pos);
        changedNetworks.add(n.network);
        if (n.network.nodeCount() == 0) n.network.dead = true;
        return true;
    }

    private void merge(Network x, Network y) {
        Network big = x.nodeCount() >= y.nodeCount() ? x : y;
        Network small = big == x ? y : x;
        for (long p : small.cables) {
            nodes.get(p).network = big;
            big.cables.add(p);
            if (small.lit != big.lit) changedConnectors.addAll(nodes.get(p).connectors);
        }
        for (long p : small.computers) {
            nodes.get(p).network = big;
            big.computers.add(p);
        }
        List<Connector> moving = new ArrayList<>(small.devices.values());
        moving.sort(Comparator.comparingLong(c -> c.joined));
        for (Connector c : moving) addDevice(big, c);
        small.dead = true;
        changedNetworks.add(big);
        markComputers(big);
    }

    /** Removes a cable with no connectors registered, splitting what it held together. */
    private void detach(Node node) {
        Network network = node.network;
        nodes.remove(node.pos);
        network.cables.remove(node.pos);
        changedNetworks.add(network);
        markComputers(network);
        List<Long> starts = new ArrayList<>();
        for (long q : node.links) {
            Node other = nodes.get(q);
            other.links.remove(node.pos);
            if (!dropIfLoneComputer(other)) starts.add(q);
        }
        if (network.nodeCount() == 0) {
            network.dead = true;
            return;
        }
        split(network, starts.stream().mapToLong(Long::longValue).toArray());
    }

    /**
     * Finds out whether the nodes in {@code starts}, all on {@code network}, are still
     * connected, and moves each part that no longer is to a network of its own.
     */
    private void split(Network network, long[] starts) {
        lastVisited = 0;
        int k = starts.length;
        if (k < 2) return;
        // One search per start, taking a step each in turn. Searches that meet are merged
        // (union-find over search indexes); one that runs out of nodes has found a part.
        int[] parent = new int[k];
        LongArrayFIFOQueue[] queues = new LongArrayFIFOQueue[k];
        Long2IntOpenHashMap seen = new Long2IntOpenHashMap();
        seen.defaultReturnValue(-1);
        for (int i = 0; i < k; i++) {
            parent[i] = i;
            queues[i] = new LongArrayFIFOQueue();
            int owner = seen.get(starts[i]);
            if (owner >= 0) {
                parent[find(parent, i)] = find(parent, owner);
            } else {
                seen.put(starts[i], i);
                queues[i].enqueue(starts[i]);
            }
        }
        while (true) {
            int searching = 0;
            for (int i = 0; i < k; i++) {
                if (find(parent, i) != i || queues[i].isEmpty()) continue;
                searching++;
                long p = queues[i].dequeueLong();
                lastVisited++;
                for (long q : nodes.get(p).links) {
                    int owner = seen.get(q);
                    if (owner < 0) {
                        seen.put(q, i);
                        queues[i].enqueue(q);
                    } else {
                        int other = find(parent, owner);
                        if (other != i) {
                            // The searches met: one search from here on.
                            parent[other] = i;
                            while (!queues[other].isEmpty()) queues[i].enqueue(queues[other].dequeueLong());
                        }
                    }
                }
            }
            int roots = 0;
            int unfinishedRoots = 0;
            for (int i = 0; i < k; i++) {
                if (find(parent, i) != i) continue;
                roots++;
                if (!queues[i].isEmpty()) unfinishedRoots++;
            }
            if (roots == 1) return;
            if (unfinishedRoots <= 1 || searching == 0) break;
        }
        // Every finished root search found a separate part. If they all finished, the
        // largest part keeps the old network.
        List<Integer> parts = new ArrayList<>();
        int keep = -1;
        for (int i = 0; i < k; i++) {
            if (find(parent, i) != i) continue;
            if (!queues[i].isEmpty()) keep = i;
            parts.add(i);
        }
        if (keep < 0) {
            int[] sizes = new int[k];
            for (var e : seen.long2IntEntrySet()) sizes[find(parent, e.getIntValue())]++;
            keep = parts.getFirst();
            for (int i : parts) if (sizes[i] > sizes[keep]) keep = i;
        }
        List<List<Long>> moved = new ArrayList<>();
        for (int i = 0; i < k; i++) moved.add(null);
        for (int i : parts) if (i != keep) moved.set(i, new ArrayList<>());
        for (var e : seen.long2IntEntrySet()) {
            List<Long> list = moved.get(find(parent, e.getIntValue()));
            if (list != null) list.add(e.getLongKey());
        }
        for (List<Long> part : moved) {
            if (part == null) continue;
            Network split = new Network();
            split.lit = network.lit;
            for (long p : part) {
                Node n = nodes.get(p);
                n.network = split;
                if (n.computer) {
                    network.computers.remove(p);
                    split.computers.add(p);
                } else {
                    network.cables.remove(p);
                    split.cables.add(p);
                    for (Connector c : n.connectors) {
                        if (c.registered == Connector.Target.DEVICE && network.devices.get(c.name) == c) {
                            network.devices.remove(c.name);
                            network.released(c.name);
                            split.devices.put(c.name, c);
                        }
                    }
                }
            }
            changedNetworks.add(split);
            markComputers(split);
        }
        changedNetworks.add(network);
        markComputers(network);
    }

    private static int find(int[] parent, int i) {
        while (parent[i] != i) {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        return i;
    }
}

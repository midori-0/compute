package io.github.midori0.compute.cable;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class CableNetworksTest {
    private static long at(int x) {
        return at(x, 0);
    }

    private static long at(int x, int z) {
        return BlockPos.asLong(x, 64, z);
    }

    private static Connector device(long cable, Direction face, String block, String... types) {
        Connector c = new Connector(cable, face);
        c.target = Connector.Target.DEVICE;
        c.blockPath = block;
        c.types = List.of(types);
        return c;
    }

    private static Connector computer(long cable, Direction face) {
        Connector c = new Connector(cable, face);
        c.target = Connector.Target.COMPUTER;
        return c;
    }

    private static List<String> names(CableNetworks.Network n) {
        return n.devices().stream().map(Connector::name).toList();
    }

    @Test
    void cablesThatTouchFormOneNetworkAndBreakingOneSplitsIt() {
        CableNetworks nets = new CableNetworks();
        for (int x = 0; x < 5; x++) nets.addCable(at(x), List.of());
        assertSame(nets.networkAt(at(0)), nets.networkAt(at(4)));
        assertEquals(5, nets.networkAt(at(0)).cableCount());

        nets.removeCable(at(2));
        assertNotSame(nets.networkAt(at(0)), nets.networkAt(at(4)));
        assertEquals(2, nets.networkAt(at(0)).cableCount());
        assertEquals(2, nets.networkAt(at(4)).cableCount());
        assertNull(nets.networkAt(at(2)));

        nets.addCable(at(2), List.of());
        assertSame(nets.networkAt(at(0)), nets.networkAt(at(4)));
        assertEquals(5, nets.networkAt(at(0)).cableCount());
    }

    @Test
    void aLoopStaysOneNetworkWhenOneCableBreaks() {
        CableNetworks nets = new CableNetworks();
        // A 3x3 ring around (1, 1).
        for (int x = 0; x < 3; x++) {
            for (int z = 0; z < 3; z++) {
                if (x != 1 || z != 1) nets.addCable(at(x, z), List.of());
            }
        }
        nets.removeCable(at(1, 0));
        assertSame(nets.networkAt(at(0, 0)), nets.networkAt(at(2, 0)));
        assertEquals(7, nets.networkAt(at(0, 0)).cableCount());
    }

    @Test
    void breakingACableNearTheEdgeOfABigNetworkVisitsOnlyTheSmallPart() {
        CableNetworks nets = new CableNetworks();
        for (int x = 0; x < 4000; x++) nets.addCable(at(x), List.of());
        nets.removeCable(at(1));
        assertEquals(1, nets.networkAt(at(0)).cableCount());
        assertEquals(3998, nets.networkAt(at(2)).cableCount());
        // Both searches step in turn; the one from x = 0 runs out after one node.
        assertTrue(nets.lastVisited <= 4, "visited " + nets.lastVisited);
    }

    @Test
    void devicesGetTheLowestFreeAutomaticName() {
        CableNetworks nets = new CableNetworks();
        Connector a = device(at(0), Direction.NORTH, "chest", "inventory");
        Connector b = device(at(1), Direction.NORTH, "chest", "inventory");
        Connector f = device(at(2), Direction.NORTH, "furnace", "inventory", "furnace");
        nets.addCable(at(0), List.of(a));
        nets.addCable(at(1), List.of(b));
        nets.addCable(at(2), List.of(f));
        assertEquals(List.of("chest_0", "chest_1", "furnace_0"), names(nets.networkAt(at(0))));

        a.enabled = false;
        nets.update(a);
        assertFalse(a.isDevice());
        Connector c = device(at(3), Direction.NORTH, "chest", "inventory");
        nets.addCable(at(3), List.of(c));
        assertEquals("chest_0", c.name(), "chest_0 was free");

        // A device whose block changes gets a name for the new block.
        b.blockPath = "barrel";
        nets.update(b);
        assertEquals("barrel_0", b.name());
        assertEquals(List.of("barrel_0", "chest_0", "furnace_0"), names(nets.networkAt(at(0))));
    }

    @Test
    void whenNetworksJoinTheDeviceThatJoinedLaterIsRenumbered() {
        CableNetworks nets = new CableNetworks();
        // Two networks, each with a device called chest_0, as saved in their connectors.
        Connector older = device(at(0), Direction.NORTH, "chest", "inventory");
        older.name = "chest_0";
        Connector newer = device(at(2), Direction.NORTH, "chest", "inventory");
        newer.name = "chest_0";
        Connector custom1 = device(at(0), Direction.SOUTH, "barrel", "inventory");
        custom1.name = "storage";
        custom1.customName = true;
        Connector custom2 = device(at(2), Direction.SOUTH, "barrel", "inventory");
        custom2.name = "storage";
        custom2.customName = true;
        nets.addCable(at(0), List.of(older, custom1));
        nets.addCable(at(2), List.of(newer, custom2));
        assertEquals("chest_0", newer.name());

        nets.addCable(at(1), List.of());
        CableNetworks.Network joined = nets.networkAt(at(1));
        assertEquals(List.of("barrel_0", "chest_0", "chest_1", "storage"), names(joined));
        assertSame(older, joined.device("chest_0"));
        assertSame(newer, joined.device("chest_1"));
        assertSame(custom1, joined.device("storage"));
        assertFalse(custom2.customName, "renumbered to an automatic name");
    }

    @Test
    void networksThatMeetAtAComputerAreOne() {
        CableNetworks nets = new CableNetworks();
        long computer = at(1);
        Connector left = computer(at(0), Direction.EAST);
        Connector right = computer(at(2), Direction.WEST);
        Connector chest = device(at(0), Direction.NORTH, "chest", "inventory");
        Connector barrel = device(at(2), Direction.NORTH, "barrel", "inventory");
        nets.addCable(at(0), List.of(left, chest));
        nets.addCable(at(2), List.of(right, barrel));
        CableNetworks.Network n = nets.networkAt(computer);
        assertSame(n, nets.networkAt(at(0)));
        assertSame(n, nets.networkAt(at(2)));
        assertEquals(List.of("barrel_0", "chest_0"), names(n));
        assertTrue(nets.takeChangedComputers().contains(computer));

        // Turning one connector off splits them again; the computer keeps the other side.
        left.enabled = false;
        nets.update(left);
        assertNotSame(nets.networkAt(at(0)), nets.networkAt(at(2)));
        assertSame(nets.networkAt(computer), nets.networkAt(at(2)));
        assertEquals(List.of("barrel_0"), names(nets.networkAt(computer)));
        assertFalse(nets.networkAt(at(0)).hasComputer());
        assertTrue(nets.takeChangedComputers().contains(computer));

        // Without connectors, the computer leaves the graph.
        nets.removeCable(at(2));
        assertNull(nets.networkAt(computer));
        assertTrue(nets.takeChangedComputers().contains(computer));
    }

    @Test
    void computersHearOfEveryChangeToTheirDevices() {
        CableNetworks nets = new CableNetworks();
        long computer = at(-1);
        nets.addCable(at(0), List.of(computer(at(0), Direction.WEST)));
        nets.takeChangedComputers();
        nets.addCable(at(1), List.of(device(at(1), Direction.NORTH, "chest", "inventory")));
        assertEquals(List.of(computer), List.copyOf(nets.takeChangedComputers()));
        nets.removeCable(at(1));
        assertEquals(List.of(computer), List.copyOf(nets.takeChangedComputers()));
        assertTrue(nets.takeChangedComputers().isEmpty());
    }

    @Test
    void renamingKeepsNamesUniqueOnTheNetwork() {
        CableNetworks nets = new CableNetworks();
        Connector a = device(at(0), Direction.NORTH, "chest", "inventory");
        Connector b = device(at(1), Direction.NORTH, "chest", "inventory");
        nets.addCable(at(0), List.of(a));
        nets.addCable(at(1), List.of(b));
        CableNetworks.Network n = nets.networkAt(at(0));

        assertTrue(nets.rename(a, "storage"));
        assertSame(a, n.device("storage"));
        assertNull(n.device("chest_0"));
        assertFalse(nets.rename(b, "storage"), "taken");
        assertEquals("chest_1", b.name());
        // A blank name goes back to the lowest free automatic one.
        assertTrue(nets.rename(a, " "));
        assertEquals("chest_0", a.name());
        assertFalse(a.customName);
    }

    @Test
    void reportsHowBigANetworkWouldGet() {
        CableNetworks nets = new CableNetworks();
        for (int x = 0; x < 3; x++) nets.addCable(at(x), List.of());
        for (int x = 4; x < 6; x++) nets.addCable(at(x), List.of());
        assertEquals(6, nets.cablesIfAdded(at(3)));
        assertEquals(4, nets.cablesIfAdded(at(-1)));
        // A computer between two networks would join them.
        nets.addCable(at(0, 2), List.of(computer(at(0, 2), Direction.SOUTH)));
        long computerPos = at(0, 3);
        assertEquals(2 + 1, nets.cablesIfLinked(at(5), computerPos));
        assertEquals(1 + 1, nets.cablesIfAdded(at(10), computerPos));
    }

    @Test
    void recognisesAutomaticNames() {
        assertTrue(CableNetworks.isAutoName("chest_0", "chest"));
        assertTrue(CableNetworks.isAutoName("chest_12", "chest"));
        assertFalse(CableNetworks.isAutoName("chest_01", "chest"));
        assertFalse(CableNetworks.isAutoName("chest_", "chest"));
        assertFalse(CableNetworks.isAutoName("chest_minecart_0", "chest"));
        assertFalse(CableNetworks.isAutoName("barrel_0", "chest"));
        assertFalse(CableNetworks.isAutoName(null, "chest"));
    }

    @Test
    void freeNameReusesLowestIndexAndScalesToManyDevices() {
        CableNetworks nets = new CableNetworks();
        int count = 2000;
        Connector[] connectors = new Connector[count];
        for (int x = 0; x < count; x++) {
            connectors[x] = device(at(x), Direction.NORTH, "chest", "inventory");
            nets.addCable(at(x), List.of(connectors[x]));
        }
        CableNetworks.Network net = nets.networkAt(at(0));
        assertEquals(count, net.devices().size());
        assertEquals("chest_0", connectors[0].name());
        assertEquals("chest_" + (count - 1), connectors[count - 1].name());

        // Disabling chest_42 and chest_7 releases both; new devices pick 7 then 42 then 2000.
        connectors[42].enabled = false;
        nets.update(connectors[42]);
        connectors[7].enabled = false;
        nets.update(connectors[7]);

        Connector n1 = device(at(count), Direction.NORTH, "chest", "inventory");
        Connector n2 = device(at(count + 1), Direction.NORTH, "chest", "inventory");
        Connector n3 = device(at(count + 2), Direction.NORTH, "chest", "inventory");
        nets.addCable(at(count), List.of(n1));
        nets.addCable(at(count + 1), List.of(n2));
        nets.addCable(at(count + 2), List.of(n3));
        assertEquals("chest_7", n1.name());
        assertEquals("chest_42", n2.name());
        assertEquals("chest_" + count, n3.name());
    }
}

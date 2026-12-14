package io.github.midori0.compute.programmer;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ComputerIds;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscIds;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.disc.RomDiscItem;
import io.github.midori0.compute.disc.RomDiscs;
import io.github.midori0.compute.link.LinkCard;
import io.github.midori0.compute.link.LinkCardItem;
import io.github.midori0.compute.link.LinkCards;
import io.github.midori0.compute.link.LinkTable;
import io.github.midori0.compute.parts.ComputerSpecs;
import io.github.midori0.compute.network.ProgrammerOpenPayload;
import io.github.midori0.compute.network.ProgrammerReplyPayload;
import io.github.midori0.compute.network.ProgrammerRequestPayload;
import io.github.midori0.compute.network.ProgrammerStatusPayload;
import io.github.midori0.compute.vm.VmFiles;
import net.minecraft.core.GlobalPos;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.level.storage.LevelResource;

import java.nio.file.Path;
import java.security.SecureRandom;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * The Handheld Programmers' editor sessions on one server.
 *
 * <p>Opening the editor checks the disc's ID like any use of it, and starts a session for
 * that disc. Every file request is then checked on the server thread, from the player's
 * inventory: the hand must still hold a Programmer with that same disc in it. The file
 * I/O goes to the VM, so the server thread never waits on a disk, and the answer goes
 * back to the player from the bridge thread.
 */
public final class ProgrammerSessions {
    /**
     * One player's editor session.
     *
     * @param card     for a Link Card, its ID, else -1
     * @param computer for a Link Card, the computer whose files are open, else -1
     */
    private record Session(int id, InteractionHand hand, ProgrammerChecks.DiscRef disc, Path root, long capacity,
                           boolean readOnly, AtomicInteger inFlight, ProgrammerProtocol.Assembler requests,
                           int card, int computer, int drive) {
    }

    private final MinecraftServer server;
    private final VmFiles files;
    private final Path discsDir;
    private final Map<UUID, Session> sessions = new ConcurrentHashMap<>();
    /** The status each player's editor last got, so it is only sent when it changes. */
    private final Map<UUID, ProgrammerStatusPayload> lastStatus = new ConcurrentHashMap<>();
    private int ticks;
    private final SecureRandom random = new SecureRandom();

    public ProgrammerSessions(MinecraftServer server, VmFiles files) {
        this.server = server;
        this.files = files;
        this.discsDir = server.getWorldPath(LevelResource.ROOT).resolve("compute").resolve("discs")
            .toAbsolutePath().normalize();
    }

    /** The directory holding data disc {@code id}'s files. */
    public Path discDir(int id) {
        return discsDir.resolve(Integer.toString(id));
    }

    /** Opens the editor on the disc in the Programmer in {@code hand}. Server thread. */
    public void open(ServerPlayer player, InteractionHand hand) {
        ItemStack programmer = player.getItemInHand(hand);
        ItemStack disc = HandheldProgrammerItem.disc(programmer).copy();
        Session session;
        String title;
        String key;
        if (disc.is(ComputeContent.DATA_DISC.get())) {
            DataDiscItem.takeCustomName(disc);
            DiscRegistry.Claim claim = DiscIds.claim(server, DataDiscItem.data(disc), null);
            if (claim.fresh()) {
                Compute.LOGGER.warn("A Handheld Programmer of {} held a copy of disc {}; it is now disc {}, blank",
                    player.getGameProfile().getName(), DataDiscItem.data(disc), claim.data().id());
            }
            disc.set(ComputeContent.DISC.get(), claim.data());
            programmer.set(ComputeContent.PROGRAMMER_DISC.get(), disc.copy());
            DiscData data = claim.data();
            session = new Session(random.nextInt(), hand, ProgrammerChecks.DiscRef.data(data.id(), data.stamp()),
                discDir(data.id()), DataDiscItem.serverCapacity(disc), false, new AtomicInteger(),
                new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REQUEST), -1, -1, -1);
            title = DataDiscItem.label(disc) != null ? DataDiscItem.label(disc) : "Disc " + data.id();
            key = "disc:" + data.id();
        } else if (disc.is(ComputeContent.ROM_DISC.get())) {
            ResourceLocation id = RomDiscItem.romId(disc);
            RomDiscs.RomDisc rom = ComputeCommon.romDisc(id);
            if (rom == null) {
                player.displayClientMessage(Component.translatable("message.compute.rom_disc_missing"), true);
                return;
            }
            session = new Session(random.nextInt(), hand, ProgrammerChecks.DiscRef.rom(id.toString()), rom.dir(),
                rom.size(), true, new AtomicInteger(), new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REQUEST),
                -1, -1, -1);
            title = rom.info().label();
            key = "rom:" + id;
        } else if (disc.is(ComputeContent.LINK_CARD_ITEM.get())) {
            session = openCard(player, hand, programmer, disc);
            if (session == null) return;
            String label = LinkCardItem.card(disc).label().orElse(null);
            title = ProgrammerOpenPayload.fit("Computer " + session.computer() + (label != null ? " · " + label : ""));
            key = "computer:" + session.computer();
        } else {
            return;
        }
        sessions.put(player.getUUID(), session);
        lastStatus.remove(player.getUUID());
        ComputeCommon.computers().unwatchAll(player);
        player.connection.send(new ClientboundCustomPayloadPacket(
            new ProgrammerOpenPayload(session.id(), title, key, session.readOnly(), session.capacity(), session.computer())));
        if (session.computer() >= 0) sendStatus(player, session);
    }

    /**
     * Checks a Link Card that opens the editor, like any use of it, and refreshes what it
     * carries. Its storage is the files on the linked computer's hard drive, wherever the
     * computer is, even unloaded or carried as an item: they are on the server, by the
     * drive's ID.
     *
     * @return the session, or null (having told the player why) if the card can't open one
     */
    private Session openCard(ServerPlayer player, InteractionHand hand, ItemStack programmer, ItemStack stack) {
        LinkCard card = LinkCardItem.card(stack);
        if (card == null || !card.linked()) {
            player.displayClientMessage(Component.translatable("message.compute.link_card_unlinked"), true);
            return null;
        }
        LinkTable links = LinkCards.get(server);
        DiscRegistry.Claim claim = links.claim(card.identity());
        int computer = card.computer();
        LinkCard now;
        if (claim.fresh()) {
            // A copy of a card that another copy has been used since: a new, unlinked card.
            now = new LinkCard(claim.data().id(), claim.data().stamp(), LinkCard.UNLINKED, Optional.empty());
        } else if (links.computerOf(card.id()) != computer) {
            // The computer removed the link: the card no longer reaches it.
            now = new LinkCard(card.id(), claim.data().stamp(), LinkCard.UNLINKED, Optional.empty());
        } else {
            now = new LinkCard(card.id(), claim.data().stamp(), computer,
                Optional.ofNullable(loadedLabel(computer)).or(card::label).filter(l -> !l.isEmpty()));
        }
        LinkCards.changed(server);
        stack.set(ComputeContent.LINK_CARD.get(), now);
        programmer.set(ComputeContent.PROGRAMMER_DISC.get(), stack.copy());
        if (claim.fresh()) {
            player.displayClientMessage(Component.translatable("message.compute.link_card_unlinked"), true);
            return null;
        }
        if (!now.linked()) {
            player.displayClientMessage(Component.translatable("message.compute.link_removed", card.id(), computer), true);
            return null;
        }
        LinkTable.Drive drive = links.drives().get(computer);
        if (drive == null) {
            player.displayClientMessage(Component.translatable("message.compute.no_hard_drive", computer), true);
            return null;
        }
        long capacity = ComputeCommon.config().drive().capacity(drive.size(), ComputeCommon.config().disc());
        return new Session(random.nextInt(), hand, ProgrammerChecks.DiscRef.card(now.id(), now.stamp()),
            ComputeCommon.computers().driveDir(drive.id()), capacity, false, new AtomicInteger(),
            new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REQUEST), now.id(), computer, drive.id());
    }

    /** A computer's label, if the computer is placed in a loaded chunk; else null. */
    private String loadedLabel(int computer) {
        ComputerBlockEntity be = loadedComputer(computer);
        return be == null ? null : be.label();
    }

    /** The disc in a player's Programmer changed: its editor session ends. */
    public void discChanged(ServerPlayer player) {
        sessions.remove(player.getUUID());
        lastStatus.remove(player.getUUID());
        ServerComputers computers = ComputeCommon.computers();
        if (computers != null) computers.unwatchAll(player);
    }

    /**
     * Every half second, tells each editor open on a Link Card how its computer is doing,
     * when that changed (the player moves, the computer's chunk loads, a program ends).
     * Forgets the sessions of players who left. Server thread.
     */
    public void tick() {
        if (++ticks % 10 != 0) return;
        for (Map.Entry<UUID, Session> e : sessions.entrySet()) {
            ServerPlayer player = server.getPlayerList().getPlayer(e.getKey());
            if (player == null) {
                // The watcher sets drop players who left as soon as something is sent.
                sessions.remove(e.getKey());
                lastStatus.remove(e.getKey());
            } else if (e.getValue().computer() >= 0) {
                sendStatus(player, e.getValue());
            }
        }
    }

    private void sendStatus(ServerPlayer player, Session s) {
        ProgrammerStatusPayload now = status(player, s);
        // A removed link reaches nothing of the computer's, its screen included.
        if (now.linkRemoved()) ComputeCommon.computers().unwatchAll(player);
        if (!now.equals(lastStatus.put(player.getUUID(), now))) {
            player.connection.send(new ClientboundCustomPayloadPacket(now));
        }
    }

    /** How a Link Card session's computer is doing, as the player's editor shows it. */
    private ProgrammerStatusPayload status(ServerPlayer player, Session s) {
        String gone = ProgrammerChecks.checkLink(s.card(), LinkCards.get(server).computerOf(s.card()), s.computer());
        if (gone != null) return new ProgrammerStatusPayload(s.id(), gone, gone, true);
        ProgrammerChecks.Place place = place(player, s.computer());
        ServerComputers.Activity a = ComputeCommon.computers().activity(s.computer());
        String why = ProgrammerChecks.unreachable(s.computer(), place);
        String state = ProgrammerChecks.state(s.computer(), place, a.on(), a.atPrompt(), a.program());
        return new ProgrammerStatusPayload(s.id(), ProgrammerStatusPayload.fit(state), why == null ? "" : why, false);
    }

    /** Where a computer is, for Run and Stop: placed, loaded, and near the player. */
    private ProgrammerChecks.Place place(ServerPlayer player, int computer) {
        GlobalPos at = ComputerIds.placed(server, computer);
        if (at == null) return ProgrammerChecks.Place.NOT_PLACED;
        if (loadedComputer(computer) == null) return ProgrammerChecks.Place.NOT_LOADED;
        double range = ProgrammerChecks.RUN_RANGE;
        boolean near = player.level().dimension() == at.dimension()
            && player.distanceToSqr(Vec3.atCenterOf(at.pos())) <= range * range;
        return near ? ProgrammerChecks.Place.IN_RANGE : ProgrammerChecks.Place.OUT_OF_RANGE;
    }

    /** A computer's block entity, if it is placed in a loaded chunk; else null. */
    private ComputerBlockEntity loadedComputer(int computer) {
        GlobalPos at = ComputerIds.placed(server, computer);
        ServerLevel level = at == null ? null : server.getLevel(at.dimension());
        if (level != null && level.isLoaded(at.pos())
            && level.getBlockEntity(at.pos()) instanceof ComputerBlockEntity be && be.computerId() == computer) {
            return be;
        }
        return null;
    }

    /**
     * A Handheld Programmer's Run or Stop. Both need the computer placed,
     * loaded and within range. Run is refused while a program runs, and turns an off
     * computer on, as a player's click does. Server thread.
     */
    private byte[] runOrStop(ServerPlayer player, Session s, ProgrammerProtocol.Request request) {
        int computer = s.computer();
        if (computer < 0) return ProgrammerProtocol.error("ValueError", "There is no computer to run programs on.", -1, -1);
        String why = ProgrammerChecks.unreachable(computer, place(player, computer));
        if (why != null) return ProgrammerProtocol.error("PermissionError", why, -1, -1);
        ServerComputers computers = ComputeCommon.computers();
        if (request.op().equals("stop")) {
            computers.stopProgram(computer);
        } else {
            ServerComputers.Activity a = computers.activity(computer);
            String refused = ProgrammerChecks.refuseRun(computer, a.program());
            if (refused != null) return ProgrammerProtocol.error("PermissionError", refused, -1, -1);
            ComputerBlockEntity be = loadedComputer(computer);
            if (!a.on() && be != null) {
                ComputerSpecs.Check check = be.turnOn();
                if (!check.complete()) {
                    return ProgrammerProtocol.error("PermissionError",
                        ProgrammerChecks.needsParts(computer, check.missing()), -1, -1);
                }
            }
            computers.runProgram(computer, (String) request.args().get(0));
        }
        return ProgrammerProtocol.reply(true, null, -1, -1);
    }

    /** What the session's hand holds now, as the checks see it. */
    private static ProgrammerChecks.DiscRef held(ItemStack programmer) {
        ItemStack disc = HandheldProgrammerItem.disc(programmer);
        if (disc.is(ComputeContent.DATA_DISC.get()) && DataDiscItem.data(disc) != null) {
            DiscData data = DataDiscItem.data(disc);
            return ProgrammerChecks.DiscRef.data(data.id(), data.stamp());
        }
        if (disc.is(ComputeContent.ROM_DISC.get()) && RomDiscItem.romId(disc) != null) {
            return ProgrammerChecks.DiscRef.rom(RomDiscItem.romId(disc).toString());
        }
        if (disc.is(ComputeContent.LINK_CARD_ITEM.get()) && LinkCardItem.card(disc) != null) {
            LinkCard card = LinkCardItem.card(disc);
            return ProgrammerChecks.DiscRef.card(card.id(), card.stamp());
        }
        return null;
    }

    /** One part of a file request. Server thread. */
    public void onRequest(ProgrammerRequestPayload p, ServerPlayer player) {
        Session s = sessions.get(player.getUUID());
        if (s == null || s.id() != p.session()) {
            reply(player, p.session(), p.request(), ProgrammerProtocol.error("OSError", ProgrammerChecks.DISC_CHANGED, -1, -1));
            return;
        }
        byte[] body;
        ProgrammerProtocol.Request request;
        try {
            body = s.requests().add(p.request(), p.part(), p.last(), p.chunk());
            if (body == null) return;
            request = ProgrammerProtocol.parse(body);
        } catch (ProgrammerProtocol.Invalid e) {
            reply(player, s.id(), p.request(), ProgrammerProtocol.error("ValueError", e.getMessage(), -1, -1));
            return;
        }
        ItemStack programmer = player.getItemInHand(s.hand());
        String refused = ProgrammerChecks.check(programmer.is(ComputeContent.PROGRAMMER.get()) && player.isAlive(),
            held(programmer), s.disc(), request.writes());
        if (refused == null && s.inFlight().get() >= ProgrammerProtocol.MAX_IN_FLIGHT) {
            refused = "Too many requests at once. Wait for the ones before.";
        }
        if (refused != null) {
            reply(player, s.id(), p.request(), ProgrammerProtocol.error("PermissionError", refused, -1, -1));
            return;
        }
        if (s.card() >= 0) {
            LinkTable links = LinkCards.get(server);
            String gone = ProgrammerChecks.checkLink(s.card(), links.computerOf(s.card()), s.computer());
            if (gone != null) {
                reply(player, s.id(), p.request(), ProgrammerProtocol.error(ProgrammerChecks.LINK_REMOVED, gone, -1, -1));
                return;
            }
            LinkTable.Drive drive = links.drives().get(s.computer());
            String changed = ProgrammerChecks.checkDrive(s.computer(), drive == null ? -1 : drive.id(), s.drive());
            if (changed != null) {
                reply(player, s.id(), p.request(), ProgrammerProtocol.error("OSError", changed, -1, -1));
                return;
            }
        }
        if (request.op().equals("run") || request.op().equals("stop")) {
            reply(player, s.id(), p.request(), runOrStop(player, s, request));
            if (s.computer() >= 0) sendStatus(player, s);
            return;
        }
        if (request.op().equals("watch") || request.op().equals("unwatch")) {
            // The output panel: the computer's screen, streamed only while it is open.
            ServerComputers computers = ComputeCommon.computers();
            if (s.computer() < 0) {
                reply(player, s.id(), p.request(), ProgrammerProtocol.error("ValueError", "There is no computer to watch.", -1, -1));
                return;
            }
            computers.unwatchAll(player);
            if (request.op().equals("watch")) computers.watch(s.computer(), player);
            reply(player, s.id(), p.request(), ProgrammerProtocol.reply(true, null, -1, -1));
            return;
        }
        s.inFlight().incrementAndGet();
        Object[] args = switch (request.op()) {
            case "tree" -> new Object[]{(long) ProgrammerProtocol.MAX_TREE};
            case "read" -> new Object[]{request.args().get(0), (long) ProgrammerProtocol.MAX_FILE};
            default -> request.args().toArray();
        };
        files.request(s.root(), s.capacity(), s.readOnly(), s.computer() >= 0, request.op(), args).thenAccept(r -> {
            s.inFlight().decrementAndGet();
            byte[] answer = r.ok()
                ? ProgrammerProtocol.reply(true, r.value(), r.used(), r.capacity())
                : ProgrammerProtocol.error(r.exception(), r.message(), r.used(), r.capacity());
            reply(player, s.id(), p.request(), answer);
        });
    }

    /** Sends a reply in parts. Any thread: the connection queues packets safely. */
    private static void reply(ServerPlayer player, int session, int request, byte[] body) {
        if (player.hasDisconnected()) return;
        List<byte[]> parts = ProgrammerProtocol.split(body);
        for (int i = 0; i < parts.size(); i++) {
            player.connection.send(new ClientboundCustomPayloadPacket(
                new ProgrammerReplyPayload(session, request, i, i == parts.size() - 1, parts.get(i))));
        }
    }
}

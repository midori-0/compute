package io.github.midori0.compute;

import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import io.github.midori0.compute.cable.CableBlock;
import io.github.midori0.compute.cable.CableBlockEntity;
import io.github.midori0.compute.cable.ConnectorItem;
import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ComputerItem;
import io.github.midori0.compute.computer.ComputerMenu;
import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscUpgradeRecipe;
import io.github.midori0.compute.disc.RomDiscItem;
import io.github.midori0.compute.disc.SharedDiscData;
import io.github.midori0.compute.drive.DiscDriveBlock;
import io.github.midori0.compute.drive.DiscDriveBlockEntity;
import io.github.midori0.compute.link.LinkCard;
import io.github.midori0.compute.link.LinkCardItem;
import io.github.midori0.compute.monitor.MonitorBlock;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import io.github.midori0.compute.parts.DriveSize;
import io.github.midori0.compute.parts.GraphicsCardItem;
import io.github.midori0.compute.parts.HardDriveItem;
import io.github.midori0.compute.parts.HardDriveRecipe;
import io.github.midori0.compute.parts.MemoryItem;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.Parts;
import io.github.midori0.compute.parts.PartsMenu;
import io.github.midori0.compute.programmer.HandheldProgrammerItem;
import io.github.midori0.compute.programmer.ProgrammerMenu;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlock;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlockEntity;
import io.github.midori0.compute.platform.Platform;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.ItemContainerContents;
import net.minecraft.world.item.crafting.RecipeSerializer;
import net.minecraft.world.item.crafting.SimpleCraftingRecipeSerializer;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.material.MapColor;

import java.util.function.Supplier;

/** Everything Compute registers: blocks, items, block entities, menus and components. */
public final class ComputeContent {
    /** The one computer block: its parts set its specs. */
    public static Supplier<ComputerBlock> COMPUTER;
    public static Supplier<ComputerItem> COMPUTER_ITEM;
    public static Supplier<BlockEntityType<ComputerBlockEntity>> COMPUTER_BLOCK_ENTITY;
    public static Supplier<MenuType<ComputerMenu>> COMPUTER_MENU;
    /** On a computer item: the ID of the computer it was broken from. */
    public static Supplier<DataComponentType<Integer>> COMPUTER_ID;
    /** On a computer item: the computer's label. */
    public static Supplier<DataComponentType<String>> COMPUTER_LABEL;
    /** On a computer item: its parts, which stay inside when it is broken. */
    public static Supplier<DataComponentType<ItemContainerContents>> COMPUTER_PARTS;
    /** On memory and graphics cards: the part's level, from 1. */
    public static Supplier<DataComponentType<Integer>> PART_LEVEL;
    /** On a hard drive: its ID and the stamp of its last use, as for discs. */
    public static Supplier<DataComponentType<DiscData>> HARD_DRIVE;
    /** On a hard drive: how many data discs went into it, which gives its capacity. */
    public static Supplier<DataComponentType<DriveSize>> DRIVE_SIZE;
    public static Supplier<Item> SCREWDRIVER;
    public static Supplier<Item> HARD_DRIVE_CASING;
    public static Supplier<HardDriveItem> HARD_DRIVE_ITEM;
    public static Supplier<MemoryItem> MEMORY;
    public static Supplier<GraphicsCardItem> GRAPHICS_CARD;
    public static Supplier<RecipeSerializer<HardDriveRecipe>> HARD_DRIVE_SERIALIZER;
    public static Supplier<MenuType<PartsMenu>> PARTS_MENU;
    /** On a data disc: its ID and the stamp of its last use. */
    public static Supplier<DataComponentType<DiscData>> DISC;
    /** On a data disc: how many redstone dust upgraded its capacity. */
    public static Supplier<DataComponentType<Integer>> DISC_UPGRADES;
    /** On a data disc: its label. */
    public static Supplier<DataComponentType<String>> DISC_LABEL;
    /** On a data disc: the music disc it was burned from, whose look it keeps. */
    public static Supplier<DataComponentType<ResourceLocation>> BURNED_FROM;
    /** On a ROM disc: which of the data packs' ROM discs it is. */
    public static Supplier<DataComponentType<ResourceLocation>> ROM_DISC_ID;
    public static Supplier<DataDiscItem> DATA_DISC;
    public static Supplier<RomDiscItem> ROM_DISC;
    public static Supplier<RecipeSerializer<DiscUpgradeRecipe>> DISC_UPGRADE_SERIALIZER;
    public static Supplier<DiscDriveBlock> DISC_DRIVE;
    public static Supplier<BlockItem> DISC_DRIVE_ITEM;
    public static Supplier<BlockEntityType<DiscDriveBlockEntity>> DISC_DRIVE_BLOCK_ENTITY;
    /** On a Handheld Programmer: the disc in its slot. */
    public static Supplier<DataComponentType<ItemStack>> PROGRAMMER_DISC;
    public static Supplier<HandheldProgrammerItem> PROGRAMMER;
    public static Supplier<MenuType<ProgrammerMenu>> PROGRAMMER_MENU;
    /** On a Link Card: its ID, and the computer it is linked to. */
    public static Supplier<DataComponentType<LinkCard>> LINK_CARD;
    public static Supplier<LinkCardItem> LINK_CARD_ITEM;
    public static Supplier<CreativeModeTab> CREATIVE_TAB;
    public static Supplier<CableBlock> CABLE;
    public static Supplier<BlockItem> CABLE_ITEM;
    public static Supplier<ConnectorItem> CONNECTOR;
    public static Supplier<BlockEntityType<CableBlockEntity>> CABLE_BLOCK_ENTITY;
    /** Lets programs read and send redstone away from the computer. */
    public static Supplier<RedstoneInterfaceBlock> REDSTONE_INTERFACE;
    public static Supplier<BlockItem> REDSTONE_INTERFACE_ITEM;
    public static Supplier<BlockEntityType<RedstoneInterfaceBlockEntity>> REDSTONE_INTERFACE_BLOCK_ENTITY;
    /** A screen that programs draw on; monitors side by side join into walls. */
    public static Supplier<MonitorBlock> MONITOR;
    public static Supplier<BlockItem> MONITOR_ITEM;
    public static Supplier<BlockEntityType<MonitorBlockEntity>> MONITOR_BLOCK_ENTITY;

    private ComputeContent() {
    }

    /**
     * A hard drive as large as the config allows, made of fully upgraded discs: the
     * creative menu's drive.
     */
    private static ItemStack fullHardDrive() {
        DiscSettings discs = SharedDiscData.settings();
        DriveSettings drives = SharedDiscData.drives();
        long perDisc = discs.capacity(Integer.MAX_VALUE);
        int discCount = (int) Math.max(1, Math.min(Integer.MAX_VALUE, drives.maxCapacity() / Math.max(1, perDisc)));
        int upgrades = (int) Math.min(Integer.MAX_VALUE, (long) discCount * Math.max(0,
            discs.capacityPerRedstone() == 0 ? 0 : (perDisc - discs.baseCapacity()) / discs.capacityPerRedstone()));
        ItemStack drive = new ItemStack(HARD_DRIVE_ITEM.get());
        drive.set(DRIVE_SIZE.get(), new DriveSize(discCount, upgrades));
        return drive;
    }

    static void register(Platform platform) {
        COMPUTER_ID = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "computer_id",
            () -> DataComponentType.<Integer>builder().persistent(Codec.INT).networkSynchronized(ByteBufCodecs.VAR_INT).build());
        COMPUTER_LABEL = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "computer_label",
            () -> DataComponentType.<String>builder()
                .persistent(Codec.STRING.validate(s -> s.codePointCount(0, s.length()) <= ComputerBlockEntity.MAX_LABEL
                    ? DataResult.success(s)
                    : DataResult.error(() -> "Computer label exceeds " + ComputerBlockEntity.MAX_LABEL + " characters")))
                .networkSynchronized(ByteBufCodecs.stringUtf8(ComputerBlockEntity.MAX_LABEL_UTF16)).build());
        COMPUTER_PARTS = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "computer_parts",
            () -> DataComponentType.<ItemContainerContents>builder().persistent(ItemContainerContents.CODEC)
                .networkSynchronized(ItemContainerContents.STREAM_CODEC).cacheEncoding().build());
        PART_LEVEL = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "part_level",
            () -> DataComponentType.<Integer>builder().persistent(Codec.intRange(1, 16))
                .networkSynchronized(ByteBufCodecs.VAR_INT).build());
        HARD_DRIVE = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "hard_drive",
            () -> DataComponentType.<DiscData>builder().persistent(DiscData.CODEC).networkSynchronized(DiscData.STREAM_CODEC).build());
        DRIVE_SIZE = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "drive_size",
            () -> DataComponentType.<DriveSize>builder().persistent(DriveSize.CODEC).networkSynchronized(DriveSize.STREAM_CODEC).build());
        SCREWDRIVER = platform.register(BuiltInRegistries.ITEM, "screwdriver",
            () -> new Item(new Item.Properties().stacksTo(1)));
        HARD_DRIVE_CASING = platform.register(BuiltInRegistries.ITEM, "hard_drive_casing",
            () -> new Item(new Item.Properties()));
        HARD_DRIVE_ITEM = platform.register(BuiltInRegistries.ITEM, "hard_drive",
            () -> new HardDriveItem(new Item.Properties().stacksTo(1)));
        MEMORY = platform.register(BuiltInRegistries.ITEM, "memory",
            () -> new MemoryItem(new Item.Properties()));
        GRAPHICS_CARD = platform.register(BuiltInRegistries.ITEM, "graphics_card",
            () -> new GraphicsCardItem(new Item.Properties()));
        HARD_DRIVE_SERIALIZER = platform.register(BuiltInRegistries.RECIPE_SERIALIZER, "hard_drive",
            () -> new SimpleCraftingRecipeSerializer<>(HardDriveRecipe::new));

        DISC = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "disc",
            () -> DataComponentType.<DiscData>builder().persistent(DiscData.CODEC).networkSynchronized(DiscData.STREAM_CODEC).build());
        DISC_UPGRADES = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "disc_upgrades",
            () -> DataComponentType.<Integer>builder().persistent(Codec.intRange(0, Integer.MAX_VALUE))
                .networkSynchronized(ByteBufCodecs.VAR_INT).build());
        DISC_LABEL = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "disc_label",
            () -> DataComponentType.<String>builder().persistent(Codec.string(1, DataDiscItem.MAX_LABEL))
                .networkSynchronized(ByteBufCodecs.stringUtf8(DataDiscItem.MAX_LABEL)).build());
        BURNED_FROM = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "burned_from",
            () -> DataComponentType.<ResourceLocation>builder().persistent(ResourceLocation.CODEC)
                .networkSynchronized(ResourceLocation.STREAM_CODEC).build());
        ROM_DISC_ID = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "rom_disc",
            () -> DataComponentType.<ResourceLocation>builder().persistent(ResourceLocation.CODEC)
                .networkSynchronized(ResourceLocation.STREAM_CODEC).build());
        DATA_DISC = platform.register(BuiltInRegistries.ITEM, "data_disc",
            () -> new DataDiscItem(new Item.Properties().stacksTo(1)));
        ROM_DISC = platform.register(BuiltInRegistries.ITEM, "rom_disc",
            () -> new RomDiscItem(new Item.Properties().stacksTo(1)));
        DISC_UPGRADE_SERIALIZER = platform.register(BuiltInRegistries.RECIPE_SERIALIZER, "disc_upgrade",
            () -> new SimpleCraftingRecipeSerializer<>(DiscUpgradeRecipe::new));

        DISC_DRIVE = platform.register(BuiltInRegistries.BLOCK, "disc_drive",
            () -> new DiscDriveBlock(BlockBehaviour.Properties.of()
                .mapColor(MapColor.METAL).strength(2.0f).sound(SoundType.METAL)));
        DISC_DRIVE_ITEM = platform.register(BuiltInRegistries.ITEM, "disc_drive",
            () -> new BlockItem(DISC_DRIVE.get(), new Item.Properties()));
        DISC_DRIVE_BLOCK_ENTITY = platform.register(BuiltInRegistries.BLOCK_ENTITY_TYPE, "disc_drive",
            () -> platform.blockEntityType(DiscDriveBlockEntity::new, DISC_DRIVE.get()));

        PROGRAMMER_DISC = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "programmer_disc",
            () -> DataComponentType.<ItemStack>builder().persistent(ItemStack.OPTIONAL_CODEC)
                .networkSynchronized(ItemStack.OPTIONAL_STREAM_CODEC).build());
        PROGRAMMER = platform.register(BuiltInRegistries.ITEM, "handheld_programmer",
            () -> new HandheldProgrammerItem(new Item.Properties().stacksTo(1)));
        PROGRAMMER_MENU = platform.register(BuiltInRegistries.MENU, "handheld_programmer",
            () -> platform.menuType(ProgrammerMenu::new, ProgrammerMenu.OpenData.CODEC));

        LINK_CARD = platform.register(BuiltInRegistries.DATA_COMPONENT_TYPE, "link_card",
            () -> DataComponentType.<LinkCard>builder().persistent(LinkCard.CODEC)
                .networkSynchronized(LinkCard.STREAM_CODEC).build());
        LINK_CARD_ITEM = platform.register(BuiltInRegistries.ITEM, "link_card",
            () -> new LinkCardItem(new Item.Properties().stacksTo(1)));

        COMPUTER = platform.register(BuiltInRegistries.BLOCK, "computer",
            () -> new ComputerBlock(BlockBehaviour.Properties.of()
                .mapColor(MapColor.METAL).strength(2.0f).sound(SoundType.METAL)));
        COMPUTER_ITEM = platform.register(BuiltInRegistries.ITEM, "computer",
            () -> new ComputerItem(COMPUTER.get(), new Item.Properties().stacksTo(1)));
        COMPUTER_BLOCK_ENTITY = platform.register(BuiltInRegistries.BLOCK_ENTITY_TYPE, "computer",
            () -> platform.blockEntityType(ComputerBlockEntity::new, COMPUTER.get()));
        COMPUTER_MENU = platform.register(BuiltInRegistries.MENU, "computer",
            () -> platform.menuType(ComputerMenu::new, ComputerMenu.OpenData.CODEC));
        PARTS_MENU = platform.register(BuiltInRegistries.MENU, "computer_parts",
            () -> platform.menuType(PartsMenu::new, PartsMenu.OpenData.CODEC));

        CABLE = platform.register(BuiltInRegistries.BLOCK, "cable",
            () -> new CableBlock(BlockBehaviour.Properties.of()
                .mapColor(MapColor.METAL).strength(1.0f).sound(SoundType.METAL).noOcclusion()));
        CABLE_ITEM = platform.register(BuiltInRegistries.ITEM, "cable", () -> new BlockItem(CABLE.get(), new Item.Properties()));
        CONNECTOR = platform.register(BuiltInRegistries.ITEM, "connector", () -> new ConnectorItem(new Item.Properties()));
        CABLE_BLOCK_ENTITY = platform.register(BuiltInRegistries.BLOCK_ENTITY_TYPE, "cable",
            () -> platform.blockEntityType(CableBlockEntity::new, CABLE.get()));

        REDSTONE_INTERFACE = platform.register(BuiltInRegistries.BLOCK, "redstone_interface",
            () -> new RedstoneInterfaceBlock(BlockBehaviour.Properties.of()
                .mapColor(MapColor.METAL).strength(2.0f).sound(SoundType.METAL)));
        REDSTONE_INTERFACE_ITEM = platform.register(BuiltInRegistries.ITEM, "redstone_interface",
            () -> new BlockItem(REDSTONE_INTERFACE.get(), new Item.Properties()));
        REDSTONE_INTERFACE_BLOCK_ENTITY = platform.register(BuiltInRegistries.BLOCK_ENTITY_TYPE, "redstone_interface",
            () -> platform.blockEntityType(RedstoneInterfaceBlockEntity::new, REDSTONE_INTERFACE.get()));

        MONITOR = platform.register(BuiltInRegistries.BLOCK, "monitor",
            () -> new MonitorBlock(BlockBehaviour.Properties.of()
                .mapColor(MapColor.METAL).strength(2.0f).sound(SoundType.METAL)));
        MONITOR_ITEM = platform.register(BuiltInRegistries.ITEM, "monitor",
            () -> new BlockItem(MONITOR.get(), new Item.Properties()));
        MONITOR_BLOCK_ENTITY = platform.register(BuiltInRegistries.BLOCK_ENTITY_TYPE, "monitor",
            () -> platform.blockEntityType(MonitorBlockEntity::new, MONITOR.get()));

        CREATIVE_TAB = platform.register(BuiltInRegistries.CREATIVE_MODE_TAB, "computers",
            () -> platform.creativeTab()
                .title(Component.translatable("itemGroup.compute"))
                .icon(() -> new ItemStack(COMPUTER_ITEM.get()))
                // In the order of the sections the creative screen shows them in (see
                // client.CreativeSections): devices, parts, then tools.
                .displayItems((params, output) -> {
                    output.accept(COMPUTER_ITEM.get());
                    output.accept(DISC_DRIVE_ITEM.get());
                    output.accept(MONITOR_ITEM.get());
                    output.accept(REDSTONE_INTERFACE_ITEM.get());
                    output.accept(CABLE_ITEM.get());
                    output.accept(CONNECTOR.get());
                    output.accept(HARD_DRIVE_CASING.get());
                    // Until there are recipes for them, every level of each part comes from here.
                    output.accept(fullHardDrive());
                    for (int level = 1; level <= Parts.MEMORY_LEVELS; level++) output.accept(PartLevel.stack(MEMORY.get(), level));
                    for (int level = 1; level <= Parts.GRAPHICS_LEVELS; level++) {
                        output.accept(PartLevel.stack(GRAPHICS_CARD.get(), level));
                    }
                    output.accept(LINK_CARD_ITEM.get());
                    // A blank data disc, as a drive burns one from a music disc.
                    output.accept(DATA_DISC.get());
                    SharedDiscData.romDiscs().keySet().stream().sorted().forEach(id -> {
                        ItemStack rom = new ItemStack(ROM_DISC.get());
                        rom.set(ROM_DISC_ID.get(), id);
                        output.accept(rom);
                    });
                    output.accept(SCREWDRIVER.get());
                    output.accept(PROGRAMMER.get());
                })
                .build());
    }
}

import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.attribute.EnvironmentAttributes;
import net.minecraft.world.level.block.AbstractBedBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.FenceGateBlock;
import net.minecraft.world.level.block.IronBarsBlock;
import net.minecraft.world.level.block.FallingBlock;
import net.minecraft.world.level.block.LeavesBlock;
import net.minecraft.world.entity.item.FallingBlockEntity;
import net.minecraft.world.level.block.RedstoneWireBlock;
import net.minecraft.world.level.block.RespawnAnchorBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.WallBlock;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.phys.shapes.BooleanOp;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

public class BlockBehaviors {
    static final int SOLID_RENDER = 1;
    static final int COLLISION_FULL = 2;
    static final int ANALOG_OUTPUT = 4;
    static final int CONDUCTOR = 8;
    static final int BLOCK_ENTITY = 16;
    static final int STAIRS = 32;
    static final int BARS = 64;
    static final int LEAVES = 128;
    static final int WALL_BLOCK = 256;
    static final int FENCE_GATE = 512;
    static final int AIR = 1024;
    static final int RESPAWN_FREE = 1 << 20;
    static final int OPEN_TRAPDOOR = 1 << 21;
    static final int LIT = 1 << 22;
    static final int BED = 1 << 23;
    static final int STRAW_BED = 1 << 24;
    static final int RESPAWN_ANCHOR = 1 << 25;

    static final String[] TURNS_INTO = {"concrete", "candleBlock", "potted", "turnsInto"};
    static final Class<?>[] FALL_ON = {Level.class, BlockState.class, BlockPos.class, Entity.class, double.class};
    static final Class<?>[] FELL_FROM = {BlockState.class, Level.class, BlockPos.class, LivingEntity.class};

    static final Object[][] HOOKS = {
        {"updateShape", new Class<?>[] {BlockState.class, LevelReader.class, ScheduledTickAccess.class, BlockPos.class, Direction.class, BlockPos.class, BlockState.class, RandomSource.class}},
        {"neighborChanged", new Class<?>[] {BlockState.class, Level.class, BlockPos.class, Block.class, Orientation.class, boolean.class}},
        {"onPlace", new Class<?>[] {BlockState.class, Level.class, BlockPos.class, BlockState.class, boolean.class}},
        {"affectNeighborsAfterRemoval", new Class<?>[] {BlockState.class, ServerLevel.class, BlockPos.class, boolean.class}},
        {"updateIndirectNeighbourShapes", new Class<?>[] {BlockState.class, LevelAccessor.class, BlockPos.class, int.class, int.class}},
        {"spawnAfterBreak", new Class<?>[] {BlockState.class, ServerLevel.class, BlockPos.class, ItemStack.class, boolean.class, Entity.class}},
        {"spawnDestroyParticles", new Class<?>[] {Level.class, BlockPos.class, BlockState.class}},
        {"spawnDestroyByEntityParticles", new Class<?>[] {Level.class, Entity.class, BlockPos.class, BlockState.class}},
    };

    static String declaringClass(Class<?> type, String name, Class<?>[] parameters) {
        for (Class<?> current = type; current != null; current = current.getSuperclass()) {
            try {
                current.getDeclaredMethod(name, parameters);
                return current.getSimpleName();
            } catch (NoSuchMethodException missing) {
            }
        }
        throw new IllegalStateException(type + " has no " + name);
    }

    static int turnsInto(Block block) throws IllegalAccessException {
        for (Class<?> current = block.getClass(); current != null; current = current.getSuperclass()) {
            for (String name : TURNS_INTO) {
                try {
                    Field field = current.getDeclaredField(name);
                    field.setAccessible(true);
                    return BuiltInRegistries.BLOCK.getId((Block) field.get(block));
                } catch (NoSuchFieldException missing) {
                }
            }
        }
        return -1;
    }

    static boolean isCovered(VoxelShape aboveShape, VoxelShape testShape) {
        return !Shapes.joinIsNotEmpty(testShape, aboveShape, BooleanOp.ONLY_FIRST);
    }

    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Field postField = WallBlock.class.getDeclaredField("TEST_SHAPE_POST");
        postField.setAccessible(true);
        VoxelShape post = (VoxelShape) postField.get(null);
        Field wallField = WallBlock.class.getDeclaredField("TEST_SHAPES_WALL");
        wallField.setAccessible(true);
        @SuppressWarnings("unchecked")
        Map<Direction, VoxelShape> walls = (Map<Direction, VoxelShape>) wallField.get(null);
        VoxelShape[] wallTests = {post, walls.get(Direction.NORTH), walls.get(Direction.EAST), walls.get(Direction.SOUTH), walls.get(Direction.WEST)};
        Method fallDelay = FallingBlock.class.getDeclaredMethod("getDelayAfterPlace");
        fallDelay.setAccessible(true);
        Field suffocationField = BlockBehaviour.Properties.class.getDeclaredField("isSuffocating");
        suffocationField.setAccessible(true);
        Class<?> tagSuffocation = suffocationField.get(BlockBehaviour.Properties.of()).getClass();
        Method bedAttribute = AbstractBedBlock.class.getDeclaredMethod("getBedEnvironmentAttribute");
        bedAttribute.setAccessible(true);
        StringBuilder states = new StringBuilder();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            Block block = state.getBlock();
            int flags = 0;
            if (state.isSolidRender()) {
                flags |= SOLID_RENDER;
            }
            if (state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                flags |= COLLISION_FULL;
            }
            if (state.hasAnalogOutputSignal()) {
                flags |= ANALOG_OUTPUT;
            }
            if (state.isRedstoneConductor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                flags |= CONDUCTOR;
            }
            if (state.hasBlockEntity()) {
                flags |= BLOCK_ENTITY;
            }
            if (block instanceof StairBlock) {
                flags |= STAIRS;
            }
            if (block instanceof IronBarsBlock) {
                flags |= BARS;
            }
            if (block instanceof LeavesBlock) {
                flags |= LEAVES;
            }
            if (block instanceof WallBlock) {
                flags |= WALL_BLOCK;
            }
            if (block instanceof FenceGateBlock) {
                flags |= FENCE_GATE;
            }
            if (state.isAir()) {
                flags |= AIR;
            }
            if (block.isPossibleToRespawnInThis(state)) {
                flags |= RESPAWN_FREE;
            }
            if (block instanceof TrapDoorBlock && state.getValue(TrapDoorBlock.OPEN)) {
                flags |= OPEN_TRAPDOOR;
            }
            if (state.hasProperty(BlockStateProperties.LIT) && state.getValue(BlockStateProperties.LIT)) {
                flags |= LIT;
            }
            if (block instanceof AbstractBedBlock) {
                Object attribute = bedAttribute.invoke(block);
                if (attribute == EnvironmentAttributes.BED_RULE) {
                    flags |= BED;
                } else if (attribute == EnvironmentAttributes.STRAW_BED_RULE) {
                    flags |= STRAW_BED;
                } else {
                    throw new IllegalStateException(block + " uses an unported bed rule");
                }
            }
            if (block instanceof RespawnAnchorBlock) {
                flags |= RESPAWN_ANCHOR;
            }
            int sturdy = 0;
            for (Direction direction : Direction.values()) {
                if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, direction)) {
                    sturdy |= 1 << direction.ordinal();
                }
            }
            VoxelShape below = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).getFaceShape(Direction.DOWN);
            int covers = 0;
            for (int test = 0; test < wallTests.length; test++) {
                if (isCovered(below, wallTests[test])) {
                    covers |= 1 << test;
                }
            }
            int blockEntity = -1;
            if (state.hasBlockEntity()) {
                for (BlockEntityType<?> type : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
                    if (type.isValid(state)) {
                        blockEntity = BuiltInRegistries.BLOCK_ENTITY_TYPE.getId(type);
                    }
                }
            }
            long signals = 0;
            if (!(block instanceof RedstoneWireBlock)) {
                for (Direction direction : Direction.values()) {
                    long weak = state.getSignal(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, direction) & 15;
                    long strong = state.getDirectSignal(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, direction) & 15;
                    signals |= weak << (direction.ordinal() * 8);
                    signals |= strong << (direction.ordinal() * 8 + 4);
                }
            }
            if (id > 0) {
                states.append(',');
            }
            states.append('[').append(flags).append(',').append(sturdy).append(',').append(covers)
                .append(',').append(blockEntity)
                .append(',').append(signals)
                .append(',').append(BuiltInRegistries.BLOCK.getId(block))
                .append(',').append(suffocationField.get(block.properties()).getClass() == tagSuffocation ? 0
                    : state.isSuffocating(EmptyBlockGetter.INSTANCE, BlockPos.ZERO) ? 1 : 2).append(']');
        }
        StringBuilder blocks = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.BLOCK.size(); id++) {
            Block block = BuiltInRegistries.BLOCK.byId(id);
            if (id > 0) {
                blocks.append(',');
            }
            blocks.append("[\"").append(BuiltInRegistries.BLOCK.getKey(block)).append('"');
            blocks.append(',').append(block.getLootTable().isPresent());
            for (Object[] hook : HOOKS) {
                blocks.append(",\"").append(declaringClass(block.getClass(), (String) hook[0], (Class<?>[]) hook[1])).append('"');
            }
            blocks.append(",\"").append(declaringClass(block.getClass(), "fallOn", FALL_ON)).append('"');
            blocks.append(',').append(Float.floatToRawIntBits(block.getFallDistanceReduction()));
            if (block instanceof FallingBlock) {
                blocks.append(',').append(fallDelay.invoke(block));
                blocks.append(",\"").append(declaringClass(block.getClass(), "falling", new Class<?>[] {FallingBlockEntity.class})).append('"');
            } else {
                blocks.append(",-1,\"\"");
            }
            blocks.append(',').append(turnsInto(block));
            blocks.append(',').append(Float.floatToRawIntBits(block.getBounceRestitution()));
            blocks.append(",\"").append(declaringClass(block.getClass(), "bounceOn", FALL_ON)).append('"');
            blocks.append(",\"").append(declaringClass(block.getClass(), "getFellFromLocation", FELL_FROM)).append('"');
            blocks.append(']');
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            out.write("{\"states\":[");
            out.write(states.toString());
            out.write("],\"blocks\":[");
            out.write(blocks.toString());
            out.write("],\"maxChunk\":");
            out.write(Integer.toString(ChunkPyramid.MAX_CHUNK_COORDINATE_VALUE));
            out.write("}");
        }
    }
}

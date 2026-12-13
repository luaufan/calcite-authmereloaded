import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Optional;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.attribute.EnvironmentAttribute;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.attribute.EnvironmentAttributes;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.BucketItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.MobBucketItem;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.BucketPickup;
import net.minecraft.world.level.block.IceBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.LiquidBlockContainer;
import net.minecraft.world.level.block.PowderSnowBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;

public class FluidRules {
    static final int SOLID = 1;
    static final int REPLACEABLE_BY_FLUID = 2;
    static final int LIQUID = 4;

    static LevelReader level(boolean fastLava) {
        EnvironmentAttributeReader attributes = (EnvironmentAttributeReader) Proxy.newProxyInstance(
            FluidRules.class.getClassLoader(),
            new Class<?>[] {EnvironmentAttributeReader.class},
            (proxy, method, arguments) -> {
                if (!method.getName().equals("getDimensionValue")) {
                    throw new UnsupportedOperationException(method.getName());
                }
                EnvironmentAttribute<?> attribute = (EnvironmentAttribute<?>) arguments[0];
                return attribute == EnvironmentAttributes.FAST_LAVA ? Boolean.valueOf(fastLava) : attribute.defaultValue();
            });
        return (LevelReader) Proxy.newProxyInstance(
            FluidRules.class.getClassLoader(),
            new Class<?>[] {LevelReader.class},
            (proxy, method, arguments) -> {
                if (!method.getName().equals("environmentAttributes")) {
                    throw new UnsupportedOperationException(method.getName());
                }
                return attributes;
            });
    }

    static int call(Fluid fluid, String name, LevelReader level) throws ReflectiveOperationException {
        Method method = fluid.getClass().getMethod(name, LevelReader.class);
        method.setAccessible(true);
        return (Integer) method.invoke(fluid, level);
    }

    static int sound(Optional<SoundEvent> event) {
        return event.map(BuiltInRegistries.SOUND_EVENT::getId).orElse(-1);
    }

    static EntityType<?> mobBucketType(MobBucketItem bucket) throws ReflectiveOperationException {
        Field field = MobBucketItem.class.getDeclaredField("type");
        field.setAccessible(true);
        return (EntityType<?>) field.get(bucket);
    }

    static SoundEvent mobBucketSound(MobBucketItem bucket) throws ReflectiveOperationException {
        Field field = MobBucketItem.class.getDeclaredField("emptySound");
        field.setAccessible(true);
        return (SoundEvent) field.get(bucket);
    }

    static String declaring(Block block, String name, Class<?>... parameters) throws ReflectiveOperationException {
        return block.getClass().getMethod(name, parameters).getDeclaringClass().getSimpleName();
    }

    static int fluidId(Fluid fluid) {
        return BuiltInRegistries.FLUID.getId(fluid);
    }

    static int bucketItem(Fluid fluid) {
        return BuiltInRegistries.ITEM.getId(BuiltInRegistries.ITEM.getValueOrThrow(fluid.getBucket()));
    }

    static Item pickupItem(Block block) throws ReflectiveOperationException {
        if (block instanceof LiquidBlock) {
            Field field = LiquidBlock.class.getDeclaredField("fluid");
            field.setAccessible(true);
            return BuiltInRegistries.ITEM.getValueOrThrow(((FlowingFluid) field.get(block)).getBucket());
        }
        if (block instanceof PowderSnowBlock) {
            return Items.POWDER_SNOW_BUCKET;
        }
        return Items.WATER_BUCKET;
    }

    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        LevelReader slow = level(false);
        LevelReader fast = level(true);
        StringBuilder fluids = new StringBuilder();
        StringBuilder fluidStates = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.FLUID.size(); id++) {
            Fluid fluid = BuiltInRegistries.FLUID.byId(id);
            int[] rules = new int[6];
            if (fluid instanceof FlowingFluid) {
                rules = new int[] {
                    fluid.getTickDelay(slow), fluid.getTickDelay(fast),
                    call(fluid, "getSlopeFindDistance", slow), call(fluid, "getSlopeFindDistance", fast),
                    call(fluid, "getDropOff", slow), call(fluid, "getDropOff", fast),
                };
            }
            if (id > 0) {
                fluids.append(',');
            }
            fluids.append("[\"").append(BuiltInRegistries.FLUID.getKey(fluid)).append('"')
                .append(',').append(fluid instanceof FlowingFluid);
            for (int rule : rules) {
                fluids.append(',').append(rule);
            }
            fluids.append(',').append(bucketItem(fluid))
                .append(',').append(sound(fluid.getPickupSound()))
                .append(',').append(Float.floatToRawIntBits(fluid.defaultFluidState().getExplosionResistance()))
                .append(',').append(Float.floatToRawIntBits(fluid.getDrag()))
                .append(',').append(Float.floatToRawIntBits(fluid.getFallDistanceMultiplier()))
                .append(',').append(Double.doubleToRawLongBits(fluid.dripstoneTransferProbability().orElse(Double.NaN)))
                .append(']');
            for (FluidState state : fluid.getStateDefinition().getPossibleStates()) {
                if (fluidStates.length() > 0) {
                    fluidStates.append(',');
                }
                fluidStates.append('[').append(id).append(',').append(state.getAmount())
                    .append(',').append(state.isSource())
                    .append(',').append(Block.getId(state.createLegacyBlock())).append(']');
            }
        }
        StringBuilder states = new StringBuilder();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            FluidState fluid = state.getFluidState();
            int flags = 0;
            if (state.isSolid()) {
                flags |= SOLID;
            }
            if (state.canBeReplaced(Fluids.EMPTY)) {
                flags |= REPLACEABLE_BY_FLUID;
            }
            if (state.liquid()) {
                flags |= LIQUID;
            }
            if (id > 0) {
                states.append(',');
            }
            states.append('[').append(fluidId(fluid.getType())).append(',').append(fluid.getAmount())
                .append(',').append(fluid.isSource()).append(',').append(flags).append(']');
        }
        StringBuilder blocks = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.BLOCK.size(); id++) {
            Block block = BuiltInRegistries.BLOCK.byId(id);
            String place = "";
            String canPlace = "";
            if (block instanceof LiquidBlockContainer) {
                place = declaring(block, "placeLiquid", LevelAccessor.class, BlockPos.class, BlockState.class, FluidState.class);
                canPlace = declaring(block, "canPlaceLiquid", LivingEntity.class, BlockGetter.class, BlockPos.class, BlockState.class, FluidState.class);
            }
            String pickup = "";
            int pickupItem = -1;
            int pickupSound = -1;
            if (block instanceof BucketPickup bucketPickup) {
                pickup = declaring(block, "pickupBlock", LivingEntity.class, LevelAccessor.class, BlockPos.class, BlockState.class);
                pickupItem = BuiltInRegistries.ITEM.getId(pickupItem(block));
                pickupSound = sound(bucketPickup.getPickupSound());
            }
            if (id > 0) {
                blocks.append(',');
            }
            blocks.append("[\"").append(BuiltInRegistries.BLOCK.getKey(block)).append("\",\"").append(place)
                .append("\",\"").append(canPlace).append("\",\"").append(pickup).append("\",")
                .append(pickupItem).append(',').append(pickupSound).append(',').append(block instanceof IceBlock).append(']');
        }
        StringBuilder buckets = new StringBuilder();
        for (Item item : BuiltInRegistries.ITEM) {
            if (item instanceof BucketItem bucket) {
                if (buckets.length() > 0) {
                    buckets.append(',');
                }
                buckets.append('[').append(BuiltInRegistries.ITEM.getId(item)).append(',').append(fluidId(bucket.getContent()))
                    .append(",\"").append(item.getClass().getSimpleName()).append('"');
                if (item instanceof MobBucketItem mobBucket) {
                    buckets.append(',').append(BuiltInRegistries.ENTITY_TYPE.getId(mobBucketType(mobBucket)))
                        .append(',').append(BuiltInRegistries.SOUND_EVENT.getId(mobBucketSound(mobBucket)));
                }
                buckets.append(']');
            }
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            out.write("{\"fluids\":[" + fluids + "],\"fluidStates\":[" + fluidStates + "],\"states\":[" + states
                + "],\"blocks\":[" + blocks + "],\"buckets\":[" + buckets + "],\"emptyBucket\":"
                + BuiltInRegistries.ITEM.getId(Items.BUCKET) + "}");
        }
    }
}

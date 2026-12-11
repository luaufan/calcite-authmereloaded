import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassHierarchyResolver;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.instruction.ReturnInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

public final class SeededEntities implements ClassFileTransformer {
    private static final String ENTITY = "net/minecraft/world/entity/Entity";
    private static final ClassDesc ENTITY_TYPE = ClassDesc.ofInternalName(ENTITY);
    private static final String SHUFFLING = "net/minecraft/world/entity/ai/behavior/ShufflingList";
    private static final String RAID = "net/minecraft/world/entity/raid/Raid";
    private static final String TRADER_SPAWNER = "net/minecraft/world/entity/npc/wanderingtrader/WanderingTraderSpawner";
    private static final long TRADER_SPAWNER_SEED = 10;
    private static final String ANGER = "net/minecraft/world/entity/monster/warden/AngerManagement";
    private static final String TICK_RATE = "net/minecraft/server/ServerTickRateManager";
    private static final ClassDesc RANDOM = ClassDesc.ofInternalName("net/minecraft/util/RandomSource");
    private static final MethodTypeDesc SET_SEED = MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_long);
    private static final String WRAPPED_GOAL = "net/minecraft/world/entity/ai/goal/WrappedGoal";
    private static final ClassDesc GOAL = ClassDesc.ofInternalName("net/minecraft/world/entity/ai/goal/Goal");
    private static final MethodTypeDesc TRACE = MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_Object, ConstantDescs.CD_String);
    private static final String LEGACY_RANDOM = "net/minecraft/world/level/levelgen/LegacyRandomSource";
    private static final String MOB = "net/minecraft/world/entity/Mob";
    private static final String LIVING = "net/minecraft/world/entity/LivingEntity";
    private static final String ITEM = "net/minecraft/world/entity/item/ItemEntity";
    private static final java.util.Set<String> TRACED_CALLS = java.util.Set.of("jumpFromGround", "jumpInLiquid", "travelInWater", "travelInAir", "travelInLava", "dealDefaultKnockback", "push", "doPush");
    private static final MethodTypeDesc TRACE_TURN = MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_Object);
    private static final java.util.Map<Long, Integer> TRACED_DRAWS = tracedDraws();
    private final boolean traceGoals;

    private SeededEntities(boolean traceGoals) {
        this.traceGoals = traceGoals;
    }

    public static void premain(String arguments, Instrumentation instrumentation) {
        instrumentation.addTransformer(new SeededEntities("goals".equals(arguments)));
    }

    @Override
    public byte[] transform(Module module, ClassLoader loader, String name, Class<?> redefined, ProtectionDomain domain, byte[] bytes) {
        if (this.traceGoals && WRAPPED_GOAL.equals(name)) {
            return traceGoals(loader, bytes);
        }
        if (this.traceGoals && LEGACY_RANDOM.equals(name)) {
            return traceDraws(loader, bytes);
        }
        if (this.traceGoals && MOB.equals(name)) {
            return traceTurns(loader, bytes);
        }
        if (this.traceGoals && LIVING.equals(name)) {
            return traceCalls(loader, bytes, TRACED_CALLS);
        }
        if (this.traceGoals && ITEM.equals(name)) {
            return traceCalls(loader, bytes, java.util.Set.of("tick"));
        }
        if (TICK_RATE.equals(name)) {
            return reseedOnFreeze(loader, bytes);
        }
        if (SHUFFLING.equals(name)) {
            return seedFixed(loader, bytes, SHUFFLING, 0);
        }
        if (RAID.equals(name)) {
            return seedFixed(loader, bytes, RAID, 0);
        }
        if (TRADER_SPAWNER.equals(name)) {
            return seedFixed(loader, bytes, TRADER_SPAWNER, TRADER_SPAWNER_SEED);
        }
        if (ANGER.equals(name)) {
            return fixConversionDelay(loader, bytes);
        }
        if (!ENTITY.equals(name)) {
            return null;
        }
        try {
            ClassHierarchyResolver resolver = ClassHierarchyResolver.defaultResolver().orElse(ClassHierarchyResolver.ofResourceParsing(loader));
            ClassFile file = ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(resolver));
            CodeTransform reseed = (code, element) -> {
                if (element instanceof ReturnInstruction) {
                    code.aload(0).getfield(ENTITY_TYPE, "random", RANDOM).aload(0).getfield(ENTITY_TYPE, "id", ConstantDescs.CD_int).i2l();
                    code.invokeinterface(RANDOM, "setSeed", SET_SEED);
                }
                code.with(element);
            };
            byte[] seeded = file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> method.methodName().equalsString("<init>"), reseed));
            System.err.println("SeededEntities: entity randoms follow entity ids");
            return seeded;
        } catch (RuntimeException error) {
            error.printStackTrace();
            throw error;
        }
    }

    private static byte[] seedFixed(ClassLoader loader, byte[] bytes, String owner, long seed) {
        ClassFile file = classFile(loader);
        ClassDesc type = ClassDesc.ofInternalName(owner);
        CodeTransform reseed = (code, element) -> {
            if (element instanceof ReturnInstruction) {
                code.aload(0).getfield(type, "random", RANDOM).loadConstant(seed);
                code.invokeinterface(RANDOM, "setSeed", SET_SEED);
            }
            code.with(element);
        };
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> method.methodName().equalsString("<init>"), reseed));
    }

    private static byte[] fixConversionDelay(ClassLoader loader, byte[] bytes) {
        ClassFile file = classFile(loader);
        ClassDesc anger = ClassDesc.ofInternalName(ANGER);
        CodeTransform fixed = (code, element) -> {
            if (element instanceof ReturnInstruction) {
                code.aload(0).iconst_0().putfield(anger, "conversionDelay", ConstantDescs.CD_int);
            }
            code.with(element);
        };
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> method.methodName().equalsString("<init>"), fixed));
    }

    private static byte[] reseedOnFreeze(ClassLoader loader, byte[] bytes) {
        ClassFile file = classFile(loader);
        ClassDesc manager = ClassDesc.ofInternalName(TICK_RATE);
        ClassDesc server = ClassDesc.ofInternalName("net/minecraft/server/MinecraftServer");
        ClassDesc agent = ClassDesc.of("SeededEntities");
        MethodTypeDesc reseed = MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_Object, ConstantDescs.CD_boolean);
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> method.methodName().equalsString("setFrozen"), new CodeTransform() {

            @Override
            public void accept(java.lang.classfile.CodeBuilder code, java.lang.classfile.CodeElement element) {
                code.with(element);
            }

            @Override
            public void atStart(java.lang.classfile.CodeBuilder code) {
                code.aload(0).getfield(manager, "server", server).iload(1).invokestatic(agent, "reseedLevels", reseed);
            }
        }));
    }

    public static void reseedLevels(Object server, boolean frozen) {
        if (!frozen) {
            return;
        }
        try {
            ClassLoader loader = server.getClass().getClassLoader();
            Class<?> level = Class.forName("net.minecraft.world.level.Level", false, loader);
            Class<?> random = Class.forName("net.minecraft.util.RandomSource", false, loader);
            java.lang.reflect.Field randomField = level.getDeclaredField("random");
            java.lang.reflect.Field valueField = level.getDeclaredField("randValue");
            randomField.setAccessible(true);
            valueField.setAccessible(true);
            for (Object each : (Iterable<?>) server.getClass().getMethod("getAllLevels").invoke(server)) {
                random.getMethod("setSeed", long.class).invoke(randomField.get(each), 0L);
                valueField.setInt(each, 0);
            }
        } catch (ReflectiveOperationException error) {
            error.printStackTrace();
        }
    }

    private static ClassFile classFile(ClassLoader loader) {
        ClassHierarchyResolver resolver = ClassHierarchyResolver.defaultResolver().orElse(ClassHierarchyResolver.ofResourceParsing(loader));
        return ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(resolver));
    }

    private static byte[] traceGoals(ClassLoader loader, byte[] bytes) {
        ClassFile file = classFile(loader);
        ClassDesc wrapped = ClassDesc.ofInternalName(WRAPPED_GOAL);
        ClassDesc agent = ClassDesc.of("SeededEntities");
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethods(
            method -> java.util.Set.of("start", "stop", "canUse", "canContinueToUse").contains(method.methodName().stringValue()),
            (methods, element) -> {
                if (element instanceof java.lang.classfile.CodeModel code) {
                    String event = ((java.lang.classfile.MethodModel) code.parent().orElseThrow()).methodName().stringValue();
                    methods.transformCode(code, java.lang.classfile.CodeTransform.ofStateful(() -> new CodeTransform() {
                        private boolean first = true;

                        @Override
                        public void accept(java.lang.classfile.CodeBuilder builder, java.lang.classfile.CodeElement inner) {
                            if (this.first && inner instanceof java.lang.classfile.Instruction) {
                                this.first = false;
                                builder.aload(0).getfield(wrapped, "goal", GOAL).ldc(event).invokestatic(agent, "traceGoal", TRACE);
                            }
                            builder.with(inner);
                        }
                    }));
                } else {
                    methods.with(element);
                }
            }));
    }

    private static java.util.Map<Long, Integer> tracedDraws() {
        java.util.Map<Long, Integer> states = new java.util.HashMap<>();
        String id = System.getenv("CALCITE_DRAW_TRACE");
        if (id == null) {
            return states;
        }
        long state = (Long.parseLong(id) ^ 0x5DEECE66DL) & ((1L << 48) - 1);
        for (int index = 0; index < 20000; index++) {
            states.put(state, index);
            state = (state * 0x5DEECE66DL + 0xBL) & ((1L << 48) - 1);
        }
        return states;
    }

    private static byte[] traceDraws(ClassLoader loader, byte[] bytes) {
        ClassFile file = classFile(loader);
        ClassDesc random = ClassDesc.ofInternalName(LEGACY_RANDOM);
        ClassDesc atomic = ClassDesc.of("java.util.concurrent.atomic.AtomicLong");
        ClassDesc agent = ClassDesc.of("SeededEntities");
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethods(
            method -> method.methodName().equalsString("next"),
            (methods, element) -> {
                if (element instanceof java.lang.classfile.CodeModel code) {
                    methods.transformCode(code, java.lang.classfile.CodeTransform.ofStateful(() -> new CodeTransform() {
                        private boolean first = true;

                        @Override
                        public void accept(java.lang.classfile.CodeBuilder builder, java.lang.classfile.CodeElement inner) {
                            if (this.first && inner instanceof java.lang.classfile.Instruction) {
                                this.first = false;
                                builder.aload(0).getfield(random, "seed", atomic).invokevirtual(atomic, "get", MethodTypeDesc.of(ConstantDescs.CD_long));
                                builder.invokestatic(agent, "traceDraw", MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_long));
                            }
                            builder.with(inner);
                        }
                    }));
                } else {
                    methods.with(element);
                }
            }));
    }

    public static void traceDraw(long seed) {
        Integer index = TRACED_DRAWS.get(seed);
        if (index == null) {
            return;
        }
        StringBuilder frames = new StringBuilder();
        int shown = 0;
        for (StackTraceElement frame : new Throwable().getStackTrace()) {
            String type = frame.getClassName();
            if (!type.startsWith("net.minecraft") || type.contains("RandomSource") || shown >= 6) {
                continue;
            }
            frames.append(shown++ == 0 ? "" : " < ").append(type.substring(type.lastIndexOf('.') + 1)).append('.').append(frame.getMethodName());
        }
        System.err.println("DRAWTRACE " + index + " " + frames);
    }

    private static byte[] traceTurns(ClassLoader loader, byte[] bytes) {
        ClassFile file = classFile(loader);
        ClassDesc agent = ClassDesc.of("SeededEntities");
        CodeTransform trace = (code, element) -> {
            if (element instanceof ReturnInstruction) {
                code.aload(0).invokestatic(agent, "traceTurn", TRACE_TURN);
            }
            code.with(element);
        };
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> method.methodName().equalsString("serverAiStep"), trace));
    }

    private static byte[] traceCalls(ClassLoader loader, byte[] bytes, java.util.Set<String> traced) {
        ClassFile file = classFile(loader);
        ClassDesc agent = ClassDesc.of("SeededEntities");
        return file.transformClass(file.parse(bytes), ClassTransform.transformingMethodBodies(method -> traced.contains(method.methodName().stringValue()), new CodeTransform() {

            @Override
            public void accept(java.lang.classfile.CodeBuilder code, java.lang.classfile.CodeElement element) {
                code.with(element);
            }

            @Override
            public void atStart(java.lang.classfile.CodeBuilder code) {
                code.aload(0).ldc("call").invokestatic(agent, "traceCall", TRACE);
            }
        }));
    }

    public static void traceCall(Object living, String ignored) {
        try {
            Class<?> entity = Class.forName("net.minecraft.world.entity.Entity", false, living.getClass().getClassLoader());
            int id = (int) entity.getMethod("getId").invoke(living);
            int tick = entity.getField("tickCount").getInt(living);
            StackTraceElement caller = new Throwable().getStackTrace()[1];
            Object delta = entity.getMethod("getDeltaMovement").invoke(living);
            double dy = delta.getClass().getField("y").getDouble(delta);
            boolean onGround = (boolean) entity.getMethod("onGround").invoke(living);
            boolean inWater = (boolean) entity.getMethod("isInWater").invoke(living);
            Object water = Class.forName("net.minecraft.tags.FluidTags", true, living.getClass().getClassLoader()).getField("WATER").get(null);
            double height = (double) entity.getMethod("getFluidHeight", Class.forName("net.minecraft.tags.TagKey", false, living.getClass().getClassLoader())).invoke(living, water);
            double x = (double) entity.getMethod("getX").invoke(living);
            double z = (double) entity.getMethod("getZ").invoke(living);
            float yRot = (float) entity.getMethod("getYRot").invoke(living);
            if (caller.getMethodName().equals("tick")) {
                double y = (double) entity.getMethod("getY").invoke(living);
                double dx = delta.getClass().getField("x").getDouble(delta);
                double dz = delta.getClass().getField("z").getDouble(delta);
                System.err.println(String.format("ITEMTRACE %d %d %016x %016x %016x %016x %016x %016x %b %016x", id, tick, Double.doubleToRawLongBits(x), Double.doubleToRawLongBits(y), Double.doubleToRawLongBits(z), Double.doubleToRawLongBits(dx), Double.doubleToRawLongBits(dy), Double.doubleToRawLongBits(dz), inWater, Double.doubleToRawLongBits(height)));
                return;
            }
            System.err.println(String.format("CALLTRACE %d %d %s dy %016x ground %b water %b height %s x %s z %s yaw %s", id, tick, caller.getMethodName(), Double.doubleToRawLongBits(dy), onGround, inWater, height, x, z, yRot));
        } catch (ReflectiveOperationException error) {
            error.printStackTrace();
        }
    }

    public static void traceTurn(Object mob) {
        try {
            Class<?> entity = Class.forName("net.minecraft.world.entity.Entity", false, mob.getClass().getClassLoader());
            int id = (int) entity.getMethod("getId").invoke(mob);
            int tick = entity.getField("tickCount").getInt(mob);
            float xRot = (float) entity.getMethod("getXRot").invoke(mob);
            float yRot = (float) entity.getMethod("getYRot").invoke(mob);
            float yHeadRot = (float) entity.getMethod("getYHeadRot").invoke(mob);
            double x = (double) entity.getMethod("getX").invoke(mob);
            double y = (double) entity.getMethod("getY").invoke(mob);
            double z = (double) entity.getMethod("getZ").invoke(mob);
            Object delta = entity.getMethod("getDeltaMovement").invoke(mob);
            StringBuilder motion = new StringBuilder();
            for (String axis : new String[] {"x", "y", "z"}) {
                motion.append(String.format(" %016x", Double.doubleToRawLongBits(delta.getClass().getField(axis).getDouble(delta))));
            }
            java.lang.reflect.Field randomField = entity.getDeclaredField("random");
            randomField.setAccessible(true);
            Object random = randomField.get(mob);
            java.lang.reflect.Field seedField = random.getClass().getDeclaredField("seed");
            seedField.setAccessible(true);
            motion.append(" ").append(((java.util.concurrent.atomic.AtomicLong) seedField.get(random)).get());
            System.err.println(String.format("TURNTRACE %d %d %08x %08x %08x %016x %016x %016x", id, tick, Float.floatToRawIntBits(xRot), Float.floatToRawIntBits(yRot), Float.floatToRawIntBits(yHeadRot), Double.doubleToRawLongBits(x), Double.doubleToRawLongBits(y), Double.doubleToRawLongBits(z)) + motion);
            Object look = mob.getClass().getMethod("getLookControl").invoke(mob);
            Class<?> control = Class.forName("net.minecraft.world.entity.ai.control.LookControl", false, mob.getClass().getClassLoader());
            String[] names = {"lookAtCooldown", "wantedX", "wantedY", "wantedZ"};
            java.lang.reflect.Field[] fields = new java.lang.reflect.Field[names.length];
            for (int index = 0; index < names.length; index++) {
                fields[index] = control.getDeclaredField(names[index]);
                fields[index].setAccessible(true);
            }
            System.err.println(String.format("LOOKTRACE %d %d %d %016x %016x %016x", id, tick, fields[0].getInt(look), Double.doubleToRawLongBits(fields[1].getDouble(look)), Double.doubleToRawLongBits(fields[2].getDouble(look)), Double.doubleToRawLongBits(fields[3].getDouble(look))));
            Object move = mob.getClass().getMethod("getMoveControl").invoke(mob);
            Class<?> moving = Class.forName("net.minecraft.world.entity.ai.control.MoveControl", false, mob.getClass().getClassLoader());
            double[] wanted = new double[3];
            String[] axes = {"wantedX", "wantedY", "wantedZ"};
            for (int index = 0; index < axes.length; index++) {
                java.lang.reflect.Field field = moving.getDeclaredField(axes[index]);
                field.setAccessible(true);
                wanted[index] = field.getDouble(move);
            }
            System.err.println(String.format("MOVETRACE %d %d %016x %016x %016x", id, tick, Double.doubleToRawLongBits(wanted[0]), Double.doubleToRawLongBits(wanted[1]), Double.doubleToRawLongBits(wanted[2])));
        } catch (ReflectiveOperationException error) {
            error.printStackTrace();
        }
    }

    public static void traceGoal(Object goal, String event) {
        try {
            Object mob = findMob(goal);
            if (mob == null) {
                return;
            }
            Class<?> entity = Class.forName("net.minecraft.world.entity.Entity", false, mob.getClass().getClassLoader());
            int id = (int) entity.getMethod("getId").invoke(mob);
            int tick = entity.getField("tickCount").getInt(mob);
            String name = goal.getClass().getName();
            String shown = event;
            if (event.startsWith("can")) {
                java.lang.reflect.Field randomField = entity.getDeclaredField("random");
                randomField.setAccessible(true);
                Object random = randomField.get(mob);
                java.lang.reflect.Field seedField = random.getClass().getDeclaredField("seed");
                seedField.setAccessible(true);
                shown = event + " " + ((java.util.concurrent.atomic.AtomicLong) seedField.get(random)).get();
            }
            System.err.println("GOALTRACE " + id + " " + tick + " " + shown + " " + name.substring(name.lastIndexOf('.') + 1));
        } catch (ReflectiveOperationException error) {
            error.printStackTrace();
        }
    }

    private static Object findMob(Object goal) throws ReflectiveOperationException {
        Class<?> mobType = Class.forName("net.minecraft.world.entity.Mob", false, goal.getClass().getClassLoader());
        for (Class<?> type = goal.getClass(); type != null; type = type.getSuperclass()) {
            for (java.lang.reflect.Field field : type.getDeclaredFields()) {
                if (java.lang.reflect.Modifier.isStatic(field.getModifiers()) || !field.getName().equals("mob") && !field.getName().startsWith("this$")) {
                    continue;
                }
                field.setAccessible(true);
                Object value = field.get(goal);
                if (mobType.isInstance(value)) {
                    return value;
                }
            }
        }
        for (Class<?> type = goal.getClass(); type != null; type = type.getSuperclass()) {
            for (java.lang.reflect.Field field : type.getDeclaredFields()) {
                if (java.lang.reflect.Modifier.isStatic(field.getModifiers()) || field.getType().isPrimitive()) {
                    continue;
                }
                field.setAccessible(true);
                Object value = field.get(goal);
                if (mobType.isInstance(value)) {
                    return value;
                }
            }
        }
        return null;
    }
}

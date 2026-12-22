import java.io.BufferedOutputStream;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.SharedConstants;
import net.minecraft.commands.arguments.blocks.BlockStateParser;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.PathNavigationRegion;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.pathfinder.AmphibiousNodeEvaluator;
import net.minecraft.world.level.pathfinder.FlyNodeEvaluator;
import net.minecraft.world.level.pathfinder.Node;
import net.minecraft.world.level.pathfinder.NodeEvaluator;
import net.minecraft.world.level.pathfinder.Path;
import net.minecraft.world.level.pathfinder.PathFinder;
import net.minecraft.world.level.pathfinder.PathType;
import net.minecraft.world.level.pathfinder.PathfindingContext;
import net.minecraft.world.level.pathfinder.SwimNodeEvaluator;
import net.minecraft.world.level.pathfinder.WalkNodeEvaluator;

public class PathParity {
    static final int REGION_OFFSET = 8;
    static final int TYPES_RADIUS = 40;
    static final int STATES_PER_LINE = 64;
    static PrintStream out;

    static final class Profile {
        TestMob mob;
        NodeEvaluator evaluator;
        PathFinder finder;
        PathFinder classFinder;
    }

    static BlockState state(String text) throws Exception {
        return BlockStateParser.parseForBlock(BuiltInRegistries.BLOCK, text, false).blockState();
    }

    static int bits(float value) {
        return Float.floatToRawIntBits(value);
    }

    static PathNavigationRegion region(PathShells.ShellLevel level, BlockPos from, int radius) {
        return new PathNavigationRegion(level, from.offset(-radius, -radius, -radius), from.offset(radius, radius, radius));
    }

    static NodeEvaluator evaluator(String kind) {
        return switch (kind) {
            case "walk" -> new WalkNodeEvaluator();
            case "swim" -> new SwimNodeEvaluator(false);
            case "swim_breach" -> new SwimNodeEvaluator(true);
            case "fly" -> new FlyNodeEvaluator();
            case "amphibious" -> new AmphibiousNodeEvaluator(false);
            case "amphibious_shallow" -> new AmphibiousNodeEvaluator(true);
            default -> throw new IllegalArgumentException("unknown evaluator " + kind);
        };
    }

    static Profile profile(PathShells.ShellLevel level, String[] words) {
        Profile profile = new Profile();
        float width = Float.parseFloat(words[3]);
        float height = Float.parseFloat(words[4]);
        long seed = 0L;
        BlockPos home = null;
        for (int i = 5; i < words.length; i++) {
            if (words[i].startsWith("seed=")) {
                seed = Long.parseLong(words[i].substring(5));
            } else if (words[i].startsWith("home=")) {
                home = position(words[i].substring(5));
            }
        }
        profile.mob = PathShells.mob(level, EntityTypes.PIG, width, height, seed);
        net.minecraft.world.entity.ai.navigation.PathNavigation classNavigation = MobClasses.navigation(words[2], level, home);
        profile.evaluator = classNavigation == null ? evaluator(words[2]) : MobClasses.evaluator(classNavigation);
        profile.classFinder = classNavigation == null ? null : MobClasses.finder(classNavigation);
        for (int i = 5; i < words.length; i++) {
            String word = words[i];
            TestMob mob = profile.mob;
            if (word.startsWith("step=")) {
                mob.step = Float.parseFloat(word.substring(5));
            } else if (word.startsWith("fall=")) {
                mob.fall = Integer.parseInt(word.substring(5));
            } else if (word.startsWith("malus.")) {
                String[] parts = word.substring(6).split("=");
                mob.setPathfindingMalus(PathType.valueOf(parts[0].toUpperCase()), Float.parseFloat(parts[1]));
            } else if (word.startsWith("seed=") || word.startsWith("home=")) {
                continue;
            } else {
                switch (word) {
                    case "open_doors" -> profile.evaluator.setCanOpenDoors(true);
                    case "no_pass_doors" -> profile.evaluator.setCanPassDoors(false);
                    case "float" -> profile.evaluator.setCanFloat(true);
                    case "fences" -> profile.evaluator.setCanWalkOverFences(true);
                    case "ground" -> mob.ground = true;
                    case "water" -> mob.water = true;
                    case "floatable" -> mob.floatable = true;
                    case "lava_walker" -> mob.lavaWalker = true;
                    default -> throw new IllegalArgumentException("unknown mob option " + word);
                }
            }
        }
        return profile;
    }

    static BlockPos position(String text) {
        String[] parts = text.split(",");
        return new BlockPos(Integer.parseInt(parts[0]), Integer.parseInt(parts[1]), Integer.parseInt(parts[2]));
    }

    static Path find(PathShells.ShellLevel level, Profile profile, String[] words, int first) {
        float range = Float.parseFloat(words[first]);
        int reach = Integer.parseInt(words[first + 1]);
        profile.finder.setMaxVisitedNodes(Integer.parseInt(words[first + 2]));
        float multiplier = Float.parseFloat(words[first + 3]);
        Set<BlockPos> targets = new LinkedHashSet<>();
        for (int i = first + 4; i < words.length; i++) {
            targets.add(position(words[i]));
        }
        PathNavigationRegion region = region(level, profile.mob.blockPosition(), (int) (range + REGION_OFFSET));
        return profile.finder.findPath(region, profile.mob, targets, range, reach, multiplier);
    }

    static void print(String label, Path path) {
        if (path == null) {
            out.println(label + " none");
            return;
        }
        BlockPos target = path.getTarget();
        out.println(label + " reached=" + path.canReach() + " target=" + target.getX() + "," + target.getY() + "," + target.getZ()
            + " dist=" + bits(path.getDistToTarget()) + " nodes=" + path.getNodeCount());
        for (int i = 0; i < path.getNodeCount(); i++) {
            Node node = path.getNode(i);
            out.println(label + " node " + i + "=" + node.x + "," + node.y + "," + node.z + "," + node.type.ordinal() + "," + bits(node.g) + ","
                + bits(node.h) + "," + bits(node.f) + "," + bits(node.walkedDistance) + "," + bits(node.costMalus) + "," + node.closed);
        }
    }

    static void types(PathShells.ShellLevel level, Profile profile, String[] words) {
        PathNavigationRegion region = region(level, profile.mob.blockPosition(), TYPES_RADIUS);
        for (int y = Integer.parseInt(words[3]); y <= Integer.parseInt(words[6]); y++) {
            for (int z = Integer.parseInt(words[4]); z <= Integer.parseInt(words[7]); z++) {
                StringBuilder line = new StringBuilder();
                for (int x = Integer.parseInt(words[2]); x <= Integer.parseInt(words[5]); x++) {
                    profile.evaluator.prepare(region, profile.mob);
                    PathType type = profile.evaluator.getPathTypeOfMob(new PathfindingContext(region, profile.mob), x, y, z, profile.mob);
                    profile.evaluator.done();
                    line.append(line.length() == 0 ? "" : ",").append(type.ordinal());
                }
                out.println("types " + words[1] + " " + words[2] + "," + y + "," + z + "=" + line);
            }
        }
    }

    static void malus(Profile profile, String name) {
        StringBuilder line = new StringBuilder();
        for (PathType type : PathType.values()) {
            line.append(line.length() == 0 ? "" : ",").append(bits(profile.mob.getPathfindingMalus(type)));
        }
        out.println("malus " + name + "=" + line);
    }

    static void states() throws Exception {
        Method method = WalkNodeEvaluator.class.getDeclaredMethod("getPathTypeFromState", BlockGetter.class, BlockPos.class);
        method.setAccessible(true);
        BlockState[] current = new BlockState[1];
        BlockGetter single = new BlockGetter() {
            public BlockEntity getBlockEntity(BlockPos pos) {
                return null;
            }

            public BlockState getBlockState(BlockPos pos) {
                return current[0];
            }

            public FluidState getFluidState(BlockPos pos) {
                return current[0].getFluidState();
            }

            public int getHeight() {
                return 384;
            }

            public int getMinY() {
                return -64;
            }
        };
        StringBuilder line = new StringBuilder();
        int size = Block.BLOCK_STATE_REGISTRY.size();
        for (int id = 0; id < size; id++) {
            current[0] = Block.BLOCK_STATE_REGISTRY.byId(id);
            PathType type = (PathType) method.invoke(null, single, BlockPos.ZERO);
            line.append(id % STATES_PER_LINE == 0 ? "" : ",").append(type.ordinal());
            if (id % STATES_PER_LINE == STATES_PER_LINE - 1 || id == size - 1) {
                out.println("states " + (id - id % STATES_PER_LINE) + "=" + line);
                line.setLength(0);
            }
        }
    }

    public static void main(String[] args) throws Exception {
        PrintStream err = System.err;
        try {
            run();
        } catch (Throwable error) {
            error.printStackTrace(err);
            System.exit(1);
        }
    }

    static void run() throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        MultiPackResourceManager resources = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
        TagLoader.loadTagsForExistingRegistries(resources, new RegistryAccess.ImmutableRegistryAccess(List.<Registry<?>>of(BuiltInRegistries.BLOCK, BuiltInRegistries.FLUID))).forEach(Registry.PendingTags::apply);
        out = new PrintStream(new BufferedOutputStream(System.out), false, StandardCharsets.UTF_8);
        BufferedReader input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        PathShells.ShellLevel level = null;
        Map<String, Profile> profiles = new HashMap<>();
        Map<String, PathNavigations.Navigator> navigators = new HashMap<>();
        int paths = 0;
        String line;
        while ((line = input.readLine()) != null) {
            int comment = line.indexOf('#');
            String text = (comment >= 0 ? line.substring(0, comment) : line).trim();
            if (text.isEmpty()) {
                continue;
            }
            String[] words = text.split("\\s+");
            switch (words[0]) {
                case "world" -> {
                    level = PathShells.level(Integer.parseInt(words[1]), Integer.parseInt(words[2]), Integer.parseInt(words[3]));
                    profiles.clear();
                    navigators.clear();
                }
                case "fill" -> {
                    BlockState state = state(words[7]);
                    for (int y = Integer.parseInt(words[2]); y <= Integer.parseInt(words[5]); y++) {
                        for (int z = Integer.parseInt(words[3]); z <= Integer.parseInt(words[6]); z++) {
                            for (int x = Integer.parseInt(words[1]); x <= Integer.parseInt(words[4]); x++) {
                                level.put(x, y, z, state);
                            }
                        }
                    }
                }
                case "set", "update" -> {
                    BlockPos pos = new BlockPos(Integer.parseInt(words[1]), Integer.parseInt(words[2]), Integer.parseInt(words[3]));
                    level.put(pos.getX(), pos.getY(), pos.getZ(), state(words[4]));
                    if (words[0].equals("update")) {
                        level.getPathTypeCache().invalidate(pos);
                    }
                }
                case "mob" -> {
                    Profile profile = profile(level, words);
                    profile.finder = profile.classFinder != null ? profile.classFinder : new PathFinder(profile.evaluator, 256);
                    profiles.put(words[1], profile);
                }
                case "at" -> {
                    if (!profiles.containsKey(words[1])) {
                        PathNavigations.run(level, navigators, words);
                        continue;
                    }
                    Profile profile = profiles.get(words[1]);
                    profile.mob.moveTo(Double.parseDouble(words[2]), Double.parseDouble(words[3]), Double.parseDouble(words[4]));
                }
                case "path" -> print("path " + paths++ + " " + words[1], find(level, profiles.get(words[1]), words, 2));
                case "types" -> types(level, profiles.get(words[1]), words);
                case "neighbors" -> {
                    Profile profile = profiles.get(words[1]);
                    PathNavigationRegion region = region(level, profile.mob.blockPosition(), TYPES_RADIUS);
                    profile.evaluator.prepare(region, profile.mob);
                    BlockPos pos = position(words[2]);
                    Method getNode = NodeEvaluator.class.getDeclaredMethod("getNode", int.class, int.class, int.class);
                    getNode.setAccessible(true);
                    Node node = (Node) getNode.invoke(profile.evaluator, pos.getX(), pos.getY(), pos.getZ());
                    Node[] found = new Node[32];
                    int count = profile.evaluator.getNeighbors(found, node);
                    for (int i = 0; i < count; i++) {
                        out.println("neighbor " + words[1] + " " + words[2] + "=" + found[i].x + "," + found[i].y + "," + found[i].z + "," + found[i].type.ordinal() + "," + bits(found[i].costMalus));
                    }
                    profile.evaluator.done();
                }
                case "malus" -> malus(profiles.get(words[1]), words[1]);
                case "states" -> states();
                default -> {
                    if (!PathNavigations.run(level, navigators, words)) {
                        throw new IllegalArgumentException("unknown path script command " + words[0]);
                    }
                }
            }
        }
        out.flush();
    }
}

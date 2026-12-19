import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.brigadier.Command;
import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.builder.RequiredArgumentBuilder;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.LiteralCommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Proxy;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.TreeSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Predicate;
import net.minecraft.SharedConstants;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.commands.ArgumentUtils;
import net.minecraft.commands.CommandBox;
import net.minecraft.commands.SuggestionBox;
import net.minecraft.commands.arguments.SerializableArgument;
import net.minecraft.commands.arguments.StringArgument;
import net.minecraft.commands.suggestions.CustomSuggestion;
import net.minecraft.commands.suggestions.SuggestionContext;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundCommandsPacket;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.permissions.PermissionLevel;
import net.minecraft.server.permissions.PermissionSetSupplier;
import net.minecraft.server.permissions.PermissionProviderCheck;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.gamerules.GameRule;

public class CommandTrees {
    @SuppressWarnings("unchecked")
    static <S> void sortGameRules(RootCommandNode<S> root) throws ReflectiveOperationException {
        CommandNode<S> gameRule = root.getChild("gamerule");
        if (gameRule == null) {
            return;
        }
        Field field = CommandNode.class.getDeclaredField("children");
        field.setAccessible(true);
        Map<String, CommandNode<S>> children = (Map<String, CommandNode<S>>) field.get(gameRule);
        Map<String, CommandNode<S>> sorted = new LinkedHashMap<>();
        for (GameRule<?> rule : BuiltInRegistries.GAME_RULE) {
            for (String name : new String[] {rule.id(), rule.getIdentifier().toString()}) {
                CommandNode<S> child = children.get(name);
                if (child != null) {
                    sorted.put(name, child);
                }
            }
        }
        if (sorted.size() != children.size()) {
            throw new IllegalStateException("gamerule has children that are not game rules");
        }
        children.clear();
        children.putAll(sorted);
    }

    static JsonObject describe(
        CommandDispatcher<CommandSourceStack> dispatcher, CommandNode<CommandSourceStack> node, SuggestionContext[] sources, Method argumentToJson, Method suggestionToJson, Method permissionCheck
    ) throws ReflectiveOperationException {
        JsonObject result = new JsonObject();
        result.addProperty("name", node.getName());
        if (node instanceof LiteralCommandNode<CommandSourceStack>) {
            result.addProperty("type", "literal");
        } else if (node instanceof ArgumentCommandNode<CommandSourceStack, ?> argument) {
            JsonObject encoded = new JsonObject();
            argumentToJson.invoke(null, encoded, SerializableArgument.unwrapOrThrow(argument.getType()));
            JsonObject properties = encoded.getAsJsonObject("argument").deepCopy();
            result.addProperty("type", "argument");
            result.addProperty("parser", properties.remove("type").getAsString());
            if (properties.size() > 0) {
                result.add("properties", properties);
            }
            if (argument.getCustomSuggestions() != null) {
                JsonObject suggestion = new JsonObject();
                suggestionToJson.invoke(null, suggestion, CustomSuggestion.unwrapOrThrow(argument.getCustomSuggestions()).serializable());
                result.addProperty("suggests", true);
                result.add("suggestion", suggestion.get("custom_suggestion"));
            } else {
                result.addProperty("suggests", false);
            }
        } else {
            result.addProperty("type", "root");
        }
        int level = 0;
        if (!(node instanceof RootCommandNode<CommandSourceStack>)) {
            @SuppressWarnings("unchecked")
            Predicate<SuggestionContext> requirement = (Predicate<SuggestionContext>) permissionCheck.invoke(null, node.getRequirement());
            level = sources.length;
            for (int i = sources.length - 1; i >= 0; i--) {
                if (requirement.test(sources[i])) {
                    level = i;
                }
            }
        }
        result.addProperty("level", level);
        result.addProperty("executable", node.getCommand() != null);
        result.addProperty("fork", node.isFork());
        result.addProperty("modifier", node.getRedirectModifier() != null);
        if (node.getRedirect() != null) {
            JsonArray path = new JsonArray();
            for (String piece : dispatcher.getPath(node.getRedirect())) {
                path.add(piece);
            }
            result.add("redirect", path);
        }
        JsonArray children = new JsonArray();
        for (CommandNode<CommandSourceStack> child : node.getChildren()) {
            children.add(describe(dispatcher, child, sources, argumentToJson, suggestionToJson, permissionCheck));
        }
        result.add("children", children);
        return result;
    }

    static List<Identifier> ruleFeatures() {
        TreeSet<Identifier> names = new TreeSet<>();
        for (GameRule<?> rule : BuiltInRegistries.GAME_RULE) {
            names.addAll(FeatureFlags.REGISTRY.toNames(rule.requiredFeatures()));
        }
        names.removeAll(FeatureFlags.REGISTRY.toNames(FeatureFlags.DEFAULT_FLAGS));
        return new ArrayList<>(names);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Path out = Path.of(args[0]);
        List<Identifier> features = ruleFeatures();
        Files.writeString(out.resolve("command_features.txt"), String.join("\n", features.stream().map(Identifier::toString).toList()));
        for (int mask = 0; mask < 1 << features.size(); mask++) {
            List<Identifier> enabled = new ArrayList<>();
            for (int bit = 0; bit < features.size(); bit++) {
                if ((mask & 1 << bit) != 0) {
                    enabled.add(features.get(bit));
                }
            }
            FeatureFlagSet flags = FeatureFlags.DEFAULT_FLAGS.join(FeatureFlags.REGISTRY.fromNames(enabled));
            writeTrees(flags, out, mask, Commands.CommandSelection.DEDICATED, "");
            writeTrees(flags, out, mask, Commands.CommandSelection.INTEGRATED, "integrated_");
        }
        writeCustomTrees(out);
    }

    // The optional AuthMe and SkinsRestorer replacement commands. The server appends these trees to the
    // vanilla command tree at runtime when the matching server.properties setting is enabled, so they are
    // generated with the vanilla packet serializer here to guarantee the same wire format. The server-side
    // parse tree in calcite-server registers the same shapes; keep the two in step.
    static void writeCustomTrees(Path out) throws Exception {
        Field inspectorField = SuggestionBox.class.getDeclaredField("COMMAND_NODE_INSPECTOR");
        inspectorField.setAccessible(true);
        ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier> inspector = (ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier>) inspectorField.get(null);
        writeCustomTree(out, "auth_commands.bin", inspector,
            command("register", "password"),
            command("reg", "password"),
            command("login", "password"),
            command("l", "password"),
            command("changepassword", "passwords"),
            command("changepass", "passwords"),
            command("cp", "passwords"),
            command("unregister", "password"));
        writeCustomTree(out, "skin_commands.bin", inspector, command("skin", "skin"));
    }

    @SuppressWarnings("unchecked")
    static void writeCustomTree(Path out, String file, ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier> inspector, RootCommandNode<PermissionSetSupplier>... trees) throws Exception {
        RootCommandNode<PermissionSetSupplier> root = new RootCommandNode<>();
        for (RootCommandNode<PermissionSetSupplier> tree : trees) {
            for (CommandNode<PermissionSetSupplier> child : tree.getChildren()) {
                root.addChild(child);
            }
        }
        ClientboundCommandsPacket packet = new ClientboundCommandsPacket(root, inspector);
        ByteBuf buffer = new FriendlyByteBuf(Unpooled.buffer());
        ClientboundCommandsPacket.STREAM_CODEC.encode(buffer, packet);
        byte[] bytes = new byte[buffer.readableBytes()];
        buffer.readBytes(bytes);
        Files.write(out.resolve(file), bytes);
    }

    static RootCommandNode<PermissionSetSupplier> command(String name, String argument) {
        RootCommandNode<PermissionSetSupplier> root = new RootCommandNode<>();
        root.addChild(LiteralArgumentBuilder.<PermissionSetSupplier>literal(name)
            .requires(PermissionProviderCheck.ALWAYS_PASS.cast())
            .then(RequiredArgumentBuilder.<PermissionSetSupplier, String>argument(argument, StringArgument.greedyString())
                .requires(PermissionProviderCheck.ALWAYS_PASS.cast())
                .executes(context -> Command.SINGLE_SUCCESS))
            .build());
        return root;
    }

    static SuggestionContext withPermissions(PermissionSet permissions) {
        return (SuggestionContext) Proxy.newProxyInstance(
            SuggestionContext.class.getClassLoader(),
            new Class<?>[] {SuggestionContext.class},
            (proxy, method, arguments) -> {
                if (method.getName().equals("permissions")) {
                    return permissions;
                }
                throw new UnsupportedOperationException("the tree filter only asks for permissions, not " + method.getName());
            }
        );
    }

    @SuppressWarnings("unchecked")
    static void writeTrees(FeatureFlagSet flags, Path out, int mask, Commands.CommandSelection selection, String prefix) throws Exception {
        CommandDispatcher<CommandSourceStack> dispatcher = new CommandDispatcher<>();
        Commands.registerVanillaCommands(dispatcher, selection, CommandBuildContext.simple(flags));
        RootCommandNode<CommandSourceStack> dispatcherRoot = dispatcher.getRoot();
        sortGameRules(dispatcherRoot);
        SuggestionBox box = SuggestionBox.fromFullTree(dispatcher);
        Field boxDispatcher = CommandBox.class.getDeclaredField("dispatcher");
        boxDispatcher.setAccessible(true);
        RootCommandNode<SuggestionContext> suggestionRoot = ((CommandDispatcher<SuggestionContext>) boxDispatcher.get(box)).getRoot();
        Method fill = SuggestionBox.class.getDeclaredMethod("fillUsableCommands", CommandNode.class, CommandNode.class, Object.class, Map.class);
        fill.setAccessible(true);
        Field inspectorField = SuggestionBox.class.getDeclaredField("COMMAND_NODE_INSPECTOR");
        inspectorField.setAccessible(true);
        ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier> inspector = (ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier>) inspectorField.get(null);
        PermissionLevel[] levels = PermissionLevel.values();
        SuggestionContext[] sources = new SuggestionContext[levels.length];
        for (int i = 0; i < levels.length; i++) {
            sources[i] = withPermissions(LevelBasedPermissionSet.forLevel(levels[i]));
        }
        if (mask == 0) {
            Method argumentToJson = ArgumentUtils.class.getDeclaredMethod("serializeArgumentToJson", JsonObject.class, SerializableArgument.class);
            argumentToJson.setAccessible(true);
            Method suggestionToJson = ArgumentUtils.class.getDeclaredMethod("serializeSuggestionToJson", JsonObject.class, net.minecraft.commands.suggestions.SerializableCustomSuggestion.class);
            suggestionToJson.setAccessible(true);
            Method permissionCheck = CommandBox.class.getDeclaredMethod("convertNodePermissionCheck", Predicate.class);
            permissionCheck.setAccessible(true);
            JsonObject tree = describe(dispatcher, dispatcherRoot, sources, argumentToJson, suggestionToJson, permissionCheck);
            Files.writeString(out.resolve(prefix + "command_tree.json"), new GsonBuilder().disableHtmlEscaping().create().toJson(tree));
        }
        for (PermissionLevel level : levels) {
            RootCommandNode<SuggestionContext> root = new RootCommandNode<>();
            Map<CommandNode<SuggestionContext>, CommandNode<SuggestionContext>> converted = new HashMap<>();
            converted.put(suggestionRoot, root);
            fill.invoke(null, suggestionRoot, root, sources[level.ordinal()], converted);
            ClientboundCommandsPacket packet = new ClientboundCommandsPacket(root, inspector);
            ByteBuf buffer = new FriendlyByteBuf(Unpooled.buffer());
            ClientboundCommandsPacket.STREAM_CODEC.encode(buffer, packet);
            byte[] bytes = new byte[buffer.readableBytes()];
            buffer.readBytes(bytes);
            ClientboundCommandsPacket.STREAM_CODEC.decode(new FriendlyByteBuf(Unpooled.wrappedBuffer(bytes)));
            Files.write(out.resolve(prefix + "commands_" + mask + "_" + level.ordinal() + ".bin"), bytes);
        }
    }
}

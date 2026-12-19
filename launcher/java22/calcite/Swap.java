package calcite;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.VarHandle;
import java.util.List;
import java.util.Locale;

final class Swap {
    private static final int SIG_SETMASK = 2;
    private static final long SIGSET_BYTES = 128;

    private Swap() {
    }

    static void into(List<String> command) {
        if (!System.getProperty("os.name").toLowerCase(Locale.ROOT).startsWith("linux")) {
            return;
        }
        Linker linker = Linker.nativeLinker();
        SymbolLookup libc = linker.defaultLookup();
        Linker.Option errno = Linker.Option.captureCallState("errno");
        MethodHandle sigprocmask = linker.downcallHandle(libc.find("sigprocmask").orElseThrow(),
                FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_INT, ValueLayout.ADDRESS, ValueLayout.ADDRESS));
        MethodHandle execv = linker.downcallHandle(libc.find("execv").orElseThrow(),
                FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.ADDRESS, ValueLayout.ADDRESS), errno);
        MemoryLayout state = Linker.Option.captureStateLayout();
        VarHandle errnoValue = state.varHandle(MemoryLayout.PathElement.groupElement("errno"));
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment argv = arena.allocate(ValueLayout.ADDRESS, command.size() + 1L);
            for (int i = 0; i < command.size(); i++) {
                argv.setAtIndex(ValueLayout.ADDRESS, i, arena.allocateFrom(command.get(i)));
            }
            argv.setAtIndex(ValueLayout.ADDRESS, command.size(), MemorySegment.NULL);
            MemorySegment path = arena.allocateFrom(command.get(0));
            MemorySegment unblocked = arena.allocate(SIGSET_BYTES);
            MemorySegment captured = arena.allocate(state);
            System.out.flush();
            System.err.flush();
            int masked = (int) sigprocmask.invokeExact(SIG_SETMASK, unblocked, MemorySegment.NULL);
            if (masked != 0) {
                throw new IllegalStateException("sigprocmask failed");
            }
            int result = (int) execv.invokeExact(captured, path, argv);
            throw new IllegalStateException("execv returned " + result + " with errno " + (int) errnoValue.get(captured, 0L));
        } catch (Throwable e) {
            System.err.println("Can't turn into " + command.get(0) + ": " + e.getMessage());
            System.exit(1);
        }
    }
}

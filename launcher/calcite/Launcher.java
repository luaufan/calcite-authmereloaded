package calcite;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;

public final class Launcher {
    private static final String DOWNLOADS = "https://calcite.commonpowered.com/downloads";
    private static final int HEADER_BYTES = 4096;
    private static final int ELF_X86_64 = 0x3E;
    private static final int ELF_AARCH64 = 0xB7;
    private static final int PE_X86_64 = 0x8664;

    private enum Format { ELF, PE }

    private static final class Target {
        final String name;
        final Format format;
        final int machine;

        Target(String name, Format format, int machine) {
            this.name = name;
            this.format = format;
            this.machine = machine;
        }

        boolean matches(Target other) {
            return format == other.format && machine == other.machine;
        }
    }

    private static final List<Target> TARGETS = Arrays.asList(
            new Target("Linux x86_64", Format.ELF, ELF_X86_64),
            new Target("Linux ARM", Format.ELF, ELF_AARCH64),
            new Target("Windows x86_64", Format.PE, PE_X86_64));

    private Launcher() {
    }

    public static void main(String[] args) throws InterruptedException {
        File folder = new File(System.getProperty("user.dir")).getAbsoluteFile();
        Target here = currentTarget();
        File server = pickServer(folder, here);
        if (!server.canExecute() && !server.setExecutable(true)) {
            fail("Can't make " + server.getName() + " runnable in " + folder + ".");
        }
        List<String> command = new ArrayList<String>();
        command.add(server.getAbsolutePath());
        command.addAll(Arrays.asList(args));
        System.out.println("Starting " + server.getName());
        Swap.into(command);
        Process process;
        try {
            process = new ProcessBuilder(command).directory(folder).inheritIO().start();
        } catch (IOException e) {
            fail("Can't start " + server.getName() + ": " + e.getMessage()
                    + ". The host may not allow running programs in " + folder + ".");
            return;
        }
        boolean windows = here.format == Format.PE;
        final Process running = process;
        Runtime.getRuntime().addShutdownHook(new Thread(() -> stop(running, windows)));
        System.exit(process.waitFor());
    }

    private static void stop(Process process, boolean windows) {
        if (!process.isAlive()) {
            return;
        }
        if (!windows) {
            process.destroy();
        }
        try {
            process.waitFor();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    private static Target currentTarget() {
        String os = System.getProperty("os.name");
        String arch = System.getProperty("os.arch").toLowerCase(Locale.ROOT);
        boolean x86 = arch.equals("amd64") || arch.equals("x86_64");
        boolean arm = arch.equals("aarch64") || arch.equals("arm64");
        Format format = null;
        int machine = 0;
        if (os.toLowerCase(Locale.ROOT).startsWith("linux") && (x86 || arm)) {
            format = Format.ELF;
            machine = x86 ? ELF_X86_64 : ELF_AARCH64;
        } else if (os.toLowerCase(Locale.ROOT).startsWith("windows") && x86) {
            format = Format.PE;
            machine = PE_X86_64;
        }
        for (Target target : TARGETS) {
            if (target.format == format && target.machine == machine) {
                return target;
            }
        }
        fail("Calcite has no build for " + os + " on " + arch + ".");
        return null;
    }

    private static File pickServer(File folder, Target here) {
        File[] files = folder.listFiles();
        if (files == null) {
            fail("Can't read the folder " + folder + ".");
        }
        File newest = null;
        List<String> others = new ArrayList<String>();
        for (File file : files) {
            String name = file.getName().toLowerCase(Locale.ROOT);
            if (!file.isFile() || !name.startsWith("calcite") || name.endsWith(".jar")) {
                continue;
            }
            Target target = targetOf(file);
            if (target == null) {
                continue;
            }
            if (!target.matches(here)) {
                others.add(file.getName() + " is for " + target.name);
            } else if (newest == null || file.lastModified() > newest.lastModified()) {
                newest = file;
            }
        }
        if (newest == null) {
            StringBuilder message = new StringBuilder("No Calcite server for " + here.name + " in " + folder
                    + ". Download it from " + DOWNLOADS + " and upload it next to this jar.");
            for (String other : others) {
                message.append(' ').append(other).append('.');
            }
            fail(message.toString());
        }
        return newest;
    }

    private static Target targetOf(File file) {
        byte[] header = new byte[HEADER_BYTES];
        int length;
        try (InputStream in = new FileInputStream(file)) {
            length = readFully(in, header);
        } catch (IOException e) {
            return null;
        }
        Format format;
        int machine;
        if (length >= 20 && header[0] == 0x7F && header[1] == 'E' && header[2] == 'L' && header[3] == 'F') {
            format = Format.ELF;
            machine = u16(header, 18);
        } else if (length >= 64 && header[0] == 'M' && header[1] == 'Z') {
            int pe = (int) u32(header, 0x3C);
            if (pe < 0 || pe + 6 > length || header[pe] != 'P' || header[pe + 1] != 'E'
                    || header[pe + 2] != 0 || header[pe + 3] != 0) {
                return null;
            }
            format = Format.PE;
            machine = u16(header, pe + 4);
        } else {
            return null;
        }
        for (Target target : TARGETS) {
            if (target.format == format && target.machine == machine) {
                return target;
            }
        }
        return null;
    }

    private static int readFully(InputStream in, byte[] buffer) throws IOException {
        int total = 0;
        while (total < buffer.length) {
            int read = in.read(buffer, total, buffer.length - total);
            if (read < 0) {
                break;
            }
            total += read;
        }
        return total;
    }

    private static int u16(byte[] bytes, int at) {
        return (bytes[at] & 0xFF) | (bytes[at + 1] & 0xFF) << 8;
    }

    private static long u32(byte[] bytes, int at) {
        return u16(bytes, at) | (long) u16(bytes, at + 2) << 16;
    }

    private static void fail(String message) {
        System.err.println(message);
        System.exit(1);
    }
}

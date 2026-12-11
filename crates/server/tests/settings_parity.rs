use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use calcite_parity::{FolderRun, scratch_dir, vanilla_server};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const INIT_SETTINGS: &str = "--initSettings";

const TRICKY_PROPERTIES: &str = concat!(
    "# a comment\n",
    "! another comment\n",
    "   motd = \\u00a7aHello \"quoted\" \\\\ back <tag> & caf\\u00e9 \\u2028 tab\\there \u{e9}\n",
    "max-players=0007\n",
    "server-port : 25570\n",
    "difficulty=7\n",
    "gamemode=foo\n",
    "hardcore\tTRUE\n",
    "op-permission-level=99\n",
    "function-permission-level=-3\n",
    "max-world-size=0\n",
    "level-type=MINECRAFT:FLAT\n",
    "online-mode=yes\n",
    "view-distance=+12\n",
    "spawn-protection=99999999999\n",
    "max-tick-time=-5\n",
    "announce-player-achievements=true\n",
    "resource-pack-hash=abc\n",
    "unknown.key=keep me\n",
    "key\\ with\\ spaces=value with \\\n",
    "    continuation\r\n",
    "emptyvalue=\n",
    "novalue\n",
    "  :colonkey\n",
    "weird\\=key=x:y#z!w\n",
    "generator-settings=\n",
    "management-server-secret=ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmn\n",
    "emoji=\\uD83D\\uDE00 and \u{1f600}\n",
    "\u{ff21}=fullwidth key sorts by UTF-16\n",
    "\u{10400}=supplementary key\n",
    "trailing=space   \n",
    "\\",
);

fn ours(dir: &Path, args: &[&str]) -> Command {
    calcite_parity::provide_game_jar(env!("CARGO_MANIFEST_DIR"), dir);
    let mut command = Command::new(env!("CARGO_BIN_EXE_calcite-server"));
    command.args(args).current_dir(dir).env_remove("DISPLAY");
    command
}

fn finish(mut command: Command, what: &str) -> Output {
    command
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("cannot run {what}: {error}"))
}

fn exit_code(output: &Output) -> String {
    format!("{:?}", output.status.code())
}

fn read_without_date(path: &Path) -> String {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    assert!(
        lines.get(1).is_some_and(|line| line.starts_with('#')),
        "{} has no date line",
        path.display()
    );
    lines.remove(1);
    lines.concat()
}

fn mask_secret(text: &str) -> String {
    text.lines()
        .map(|line| match line.strip_prefix("management-server-secret=") {
            Some(secret) => {
                assert_eq!(secret.len(), 40, "secret length");
                assert!(secret.bytes().all(|byte| byte.is_ascii_alphanumeric()));
                "management-server-secret=<random>".to_owned()
            }
            None => line.to_owned(),
        })
        // Calcite's optional AuthMe and SkinsRestorer replacements add their own keys, which vanilla
        // does not write; they carry Calcite-only settings, so they are not part of the comparison.
        .filter(|line| !line.starts_with("auth-") && !line.starts_with("skin-"))
        .collect::<Vec<String>>()
        .join("\n")
        + "\n"
}

fn compare_init_settings(name: &str, input: Option<&[u8]>) {
    let vanilla_dir = scratch_dir(&format!("{name}-vanilla"));
    let our_dir = scratch_dir(&format!("{name}-ours"));
    for dir in [&vanilla_dir, &our_dir] {
        if let Some(input) = input {
            fs::write(dir.join("server.properties"), input).expect("scratch dir is writable");
        }
    }
    let vanilla = FolderRun {
        manifest_dir: MANIFEST_DIR,
        label: &format!("settings-{name}"),
        recipe: &[INIT_SETTINGS.as_bytes()],
        dir: &vanilla_dir,
        texts: &[],
    }
    .run(|| exit_code(&finish(vanilla_server(MANIFEST_DIR, &vanilla_dir, &[INIT_SETTINGS]), "vanilla")));
    let our = exit_code(&finish(ours(&our_dir, &[INIT_SETTINGS]), "our server"));
    assert_eq!(vanilla, our, "{name}: exit code");
    for file in ["server.properties", "eula.txt"] {
        let vanilla_path = vanilla_dir.join(file);
        let our_path = our_dir.join(file);
        assert_eq!(
            vanilla_path.exists(),
            our_path.exists(),
            "{name}: {file} exists"
        );
        if !vanilla_path.exists() {
            continue;
        }
        let unchanged = input.is_some_and(|input| fs::read(&vanilla_path).unwrap() == input);
        let (vanilla_text, our_text) = if unchanged {
            (
                String::from_utf8_lossy(&fs::read(&vanilla_path).unwrap()).into_owned(),
                mask_secret(&String::from_utf8_lossy(&fs::read(&our_path).unwrap())),
            )
        } else {
            (
                mask_secret(&read_without_date(&vanilla_path)),
                mask_secret(&read_without_date(&our_path)),
            )
        };
        assert_eq!(vanilla_text, our_text, "{name}: {file} differs");
    }
}

#[test]
fn settings_files_match_vanilla() {
    compare_init_settings("defaults", None);
    compare_init_settings("tricky", Some(TRICKY_PROPERTIES.as_bytes()));
    compare_init_settings("latin1", Some(b"motd=caf\xe9 \xff\nmax-players=3\n"));
    compare_init_settings("strict", Some(b"entity-broadcast-range-percentage=lots\n"));
    compare_init_settings("bad-escape", Some(b"motd=\\u12zz\n"));
    compare_init_settings("generator", Some(b"generator-settings={ \"layers\" : [ {\"block\":\"stone\", \"height\":2} ] , \"biome\" : \"plains\" } trailing\n"));
    compare_init_settings("generator-broken", Some(b"generator-settings={\"layers\":[\n"));
    compare_init_settings("generator-array", Some(b"generator-settings=[1,2]\n"));
}

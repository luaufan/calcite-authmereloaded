<p align="center">
  <img src=".github/logo.svg" width="96" height="96" alt="Calcite logo">
</p>

<h1 align="center">Calcite (AuthMeReloaded + SkinsRestorer Fork)</h1>

<p align="center">
  <a href="https://github.com/tinuxongit/calcite">Calcite</a> with built-in AuthMeReloaded support for offline/cracked clients as well as SkinsRestorer.
  <br>
  Updates and changes from the upstream repo are usually merged ~2 times a day.
</p>

Calcite is a Minecraft: Java Edition server written from scratch in Rust that mirrors vanilla behavior while using much less memory and CPU. This fork tracks [`tinuxongit/calcite`](https://github.com/tinuxongit/calcite) and adds native, plugin-free **AuthMeReloaded** password authentication and **SkinsRestorer** skin support, compatible with existing Bukkit/Paper data files.

## Quick Start (Offline Mode + Auth + Skins)

Add or update these keys in `server.properties`:

```properties
online-mode=false
auth-enabled=true
skin-enabled=true
```

## AuthMeReloaded Support

### Configuration (`server.properties`)

| Key | Default | Description |
| --- | --- | --- |
| `auth-enabled` | `false` | Enables password registration and login gating. |
| `auth-database` | `authme.db` | Path to the SQLite database file. |
| `auth-hash` | `SHA256` | Hash algorithm for newly registered/changed passwords: `SHA256`, `BCRYPT`, or `ARGON2ID`. |
| `auth-session-seconds` | `0` | Seconds a logged-in session stays valid after disconnect so players can rejoin without re-entering their password (`0` disables sessions). |
| `auth-max-login-attempts` | `5` | Wrong password attempts before disconnecting the player (minimum `1`). |

### Commands

All auth commands are available to every player (permission level `0`):

- `/register <password> <password>` (alias: `/reg`) — Register a new account and log in. Passwords must be at least 5 characters.
- `/login <password>` (alias: `/l`) — Log in to an existing account.
- `/changepassword <old> <new> <new>` (aliases: `/changepass`, `/cp`) — Change your password while logged in (minimum 5 characters).
- `/unregister <password>` — Delete your account after confirming your current password.

### Behavior & Compatibility

- **Pre-login gating:** Until a player registers or logs in, movement, chat, world interaction, and all other commands are blocked; only `/login` (`/l`) and `/register` (`/reg`) are permitted. Position is resynced once authenticated.
- **Database format:** Uses AuthMeReloaded's standard SQLite `authme` table schema (`username`, `realname`, `password`, `ip`, `lastlogin`, `regip`, `regdate`, `x`, `y`, `z`, `world`, `yaw`, `pitch`, `email`, `isLogged`, `hasSession`, `premiumUUID`). Existing `authme.db` files can be moved directly between Bukkit/Paper AuthMeReloaded and Calcite.
- **Password verification:** Supports AuthMe `$SHA$<salt>$<hash>`, bcrypt (`$2a$`/`$2b$`/`$2y$`), Argon2 (`$argon2...`), and legacy 32-hex MD5 / double-MD5 hashes.

## SkinsRestorer Support

### Configuration (`server.properties`)

| Key | Default | Description |
| --- | --- | --- |
| `skin-enabled` | `false` | Enables SkinsRestorer-compatible skins and the `/skin` command. |
| `skin-database` | `SkinsRestorer` | Path to the SkinsRestorer data directory. |

### Commands

Available to all players (permission level `0`):

- `/skin <name>` — Applies a matching custom server skin from `skin-database` if one exists; otherwise fetches that player's Mojang account skin, caches it, and applies it.
- `/skin update` — Re-resolves your saved skin (re-fetches Mojang player skins or reloads custom/URL skins from disk).
- `/skin clear` — Clears your saved skin and cached textures, restoring default textures.

### Storage Compatibility

- Writes player selections and cached textures in **SkinsRestorer 15** JSON format (`players/<uuid>.player`, `skins/<uuid>.playerskin`).
- Reads existing **SkinsRestorer 15** custom and URL skins (`skins/<name>.customskin`, `skins/<sha256>_<CLASSIC|SLIM>.urlskin`), migrated legacy 14.x files (`legacy/players/*.legacyplayer`, `legacy/skins/*.legacyskin`), and **SkinsRestorer 14** files (`Players/<name>.player`, `Skins/<name>.skin`).

## Building

You need a recent stable Rust toolchain, `curl`, `jq`, `unzip` and an internet connection. The first script downloads the vanilla server that Calcite is built and checked against.

```sh
tools/vanilla.sh
cargo build --profile dist -p calcite-server
```

The binary lands in `target/dist`. Add `--features gui` to include the server window.

On Windows, run the same commands in Git Bash with Rust's GNU toolchain and [MinGW-w64](https://github.com/niXman/mingw-builds-binaries/releases) on your PATH. MSVC can't compile one of the C dependencies.

```sh
rustup toolchain install stable-x86_64-pc-windows-gnu
tools/vanilla.sh
cargo +stable-x86_64-pc-windows-gnu build --profile dist -p calcite-server --features gui
```

## Upstream

Upstream Calcite is maintained at [tinuxongit/calcite](https://github.com/tinuxongit/calcite) ([Website](https://calcite.commonpowered.com) · [Docs](https://calcite.commonpowered.com/docs.html) · [Benchmarks](https://calcite.commonpowered.com/benchmarks.html)).

## License

Calcite is licensed under the [GNU Affero General Public License v3.0](LICENSE). Code and data from other projects are credited in [NOTICE](NOTICE). Calcite is not an official Minecraft product and is not approved by or associated with Mojang or Microsoft.

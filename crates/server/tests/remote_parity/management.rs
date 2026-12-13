use std::io::{ErrorKind, Read};
use std::time::Duration;

use super::ws::{self, Client, connect, http_exchange, upgrade_request};

pub const SECRET: &str = "ParitySecret0123456789abcdefABCDEFghijkl";
pub const READY: &str = "Json-RPC Management connection listening on";
pub const PROPERTIES: &str = "management-server-enabled=true\nmanagement-server-tls-enabled=false\nmanagement-server-secret=ParitySecret0123456789abcdefABCDEFghijkl\nmanagement-server-allowed-origins=http://allowed.example,http://other.example\n";
pub const USER_CACHE: &str = r#"[{"name":"Alice","uuid":"11111111-2222-4333-8444-555555555555","expiresOn":"2099-01-01 00:00:00 +0000"},{"name":"Bob","uuid":"66666666-7777-4888-9999-aaaaaaaaaaaa","expiresOn":"2099-01-01 00:00:00 +0000"}]"#;
const SILENT: [&str; 3] = [r#""result":{"ok""#, r#""result":1}"#, r#""error":{"code":1"#];
const SYNC: &str = r#"{"jsonrpc":"2.0","id":"sync","method":"minecraft:serversettings/motd"}"#;
const SYNC_MARKER: &str = r#""id":"sync""#;
const IDLE_LIMIT: Duration = Duration::from_secs(12);

const REQUESTS: &[&str] = &[
    r#"{"jsonrpc":"2.0","id":1,"method":"minecraft:allowlist"}"#,
    r#"{"jsonrpc":"2.0","id":2,"method":"rpc.discover"}"#,
    r#"{"jsonrpc":"2.0","id":3,"method":"minecraft:nothing"}"#,
    r#"{"jsonrpc":"2.0","id":4,"method":"Bad Method"}"#,
    r#"{"jsonrpc":"2.0","id":5,"method":"minecraft:notification/server/started"}"#,
    r#"{"jsonrpc":"2.0","id":"text-id","method":"minecraft:allowlist","params":[]}"#,
    r#"{"jsonrpc":"2.0","id":null,"method":"minecraft:allowlist"}"#,
    r#"{"jsonrpc":"2.0","id":{"a":1},"method":"minecraft:allowlist"}"#,
    r#"{"jsonrpc":"2.0","id":6,"method":"minecraft:allowlist","params":[1]}"#,
    r#"{"jsonrpc":"2.0","id":7,"method":"minecraft:allowlist/add"}"#,
    r#"{"jsonrpc":"2.0","id":8,"method":"minecraft:allowlist/add","params":[]}"#,
    r#"{"jsonrpc":"2.0","id":9,"method":"minecraft:allowlist/add","params":{"players":[]}}"#,
    r#"{"jsonrpc":"2.0","id":10,"method":"minecraft:allowlist/add","params":[[{"id":"nope"},{"name":5}]]}"#,
    r#"{"jsonrpc":"2.0","id":11,"method":"minecraft:allowlist/add","params":[{"name":"Alice"}]}"#,
    r#"{"jsonrpc":"2.0","id":12,"method":"minecraft:allowlist/add","params":{"add":[{"name":"Alice"},{"id":"66666666-7777-4888-9999-aaaaaaaaaaaa"},{"name":"bad name!"}]}}"#,
    r#"{"jsonrpc":"2.0","id":13,"method":"minecraft:allowlist/remove","params":[[{"name":"bad name!"}]]}"#,
    r#"{"jsonrpc":"2.0","id":14,"method":"minecraft:allowlist/set","params":[[{"name":"Bob"},{"name":"Carol_7"}]]}"#,
    r#"{"jsonrpc":"2.0","id":15,"method":"minecraft:allowlist/clear"}"#,
    r#"{"jsonrpc":"2.0","id":16,"method":"minecraft:bans/add","params":[[{"player":{"name":"Alice"},"reason":"griefing","expires":"2099-05-01T10:20:30.500Z"},{"player":{"name":"Bob"}}]]}"#,
    r#"{"jsonrpc":"2.0","id":17,"method":"minecraft:bans/add","params":[[{"player":{"name":"Bob"}}]]}"#,
    r#"{"jsonrpc":"2.0","id":18,"method":"minecraft:bans/add","params":[[{"player":{"name":"Alice"},"expires":"tomorrow"},{"reason":"no player"}]]}"#,
    r#"{"jsonrpc":"2.0","id":19,"method":"minecraft:bans/remove","params":[[{"name":"Alice"}]]}"#,
    r#"{"jsonrpc":"2.0","id":20,"method":"minecraft:bans/set","params":[[{"player":{"name":"Carol_7"},"source":"tests"}]]}"#,
    r#"{"jsonrpc":"2.0","id":21,"method":"minecraft:bans"}"#,
    r#"{"jsonrpc":"2.0","id":22,"method":"minecraft:bans/clear"}"#,
    r#"{"jsonrpc":"2.0","id":23,"method":"minecraft:ip_bans/add","params":[[{"ip":"10.0.0.7","reason":"spam"},{"ip":"not an ip"},{"ip":"fe80::1%eth0"},{"ip":"1.2.3.4%x"},{"ip":"::ffff:1.2.3.4"},{"player":{"name":"Alice"}}]]}"#,
    r#"{"jsonrpc":"2.0","id":24,"method":"minecraft:ip_bans/set","params":[[{"ip":"10.0.0.8"},{"ip":"300.1.1.1"}]]}"#,
    r#"{"jsonrpc":"2.0","id":25,"method":"minecraft:ip_bans/remove","params":[["10.0.0.8","10.9.9.9"]]}"#,
    r#"{"jsonrpc":"2.0","id":26,"method":"minecraft:ip_bans/add","params":[[{"ip":"::1","expires":"2099-01-01T00:00:00+02:00"}]]}"#,
    r#"{"jsonrpc":"2.0","id":27,"method":"minecraft:ip_bans"}"#,
    r#"{"jsonrpc":"2.0","id":28,"method":"minecraft:ip_bans/clear"}"#,
    r#"{"jsonrpc":"2.0","id":29,"method":"minecraft:operators/add","params":[[{"player":{"name":"Alice"},"permissionLevel":2},{"player":{"name":"Bob"},"bypassesPlayerLimit":true,"permissionLevel":9}]]}"#,
    r#"{"jsonrpc":"2.0","id":30,"method":"minecraft:operators/remove","params":[[{"name":"Bob"}]]}"#,
    r#"{"jsonrpc":"2.0","id":31,"method":"minecraft:operators/set","params":[[{"player":{"name":"Bob"},"permissionLevel":3,"bypassesPlayerLimit":false}]]}"#,
    r#"{"jsonrpc":"2.0","id":32,"method":"minecraft:operators"}"#,
    r#"{"jsonrpc":"2.0","id":33,"method":"minecraft:operators/clear"}"#,
    r#"{"jsonrpc":"2.0","id":34,"method":"minecraft:server/status"}"#,
    r#"{"jsonrpc":"2.0","id":35,"method":"minecraft:server/save","params":[true]}"#,
    r#"{"jsonrpc":"2.0","id":36,"method":"minecraft:server/save","params":["yes"]}"#,
    r#"{"jsonrpc":"2.0","id":37,"method":"minecraft:server/system_message","params":[{"message":{"literal":"Hello"},"overlay":false}]}"#,
    r#"{"jsonrpc":"2.0","id":38,"method":"minecraft:server/system_message","params":[{"message":{"translatable":"chat.type.announcement","translatableParams":["Server","hi"]},"overlay":true,"receivingPlayers":[]}]}"#,
    r#"{"jsonrpc":"2.0","id":39,"method":"minecraft:server/system_message","params":[{"message":{},"overlay":false}]}"#,
    r#"{"jsonrpc":"2.0","id":40,"method":"minecraft:server/system_message","params":[{"message":{"literal":"x"}}]}"#,
    r#"{"jsonrpc":"2.0","id":41,"method":"minecraft:players"}"#,
    r#"{"jsonrpc":"2.0","id":42,"method":"minecraft:players/kick","params":[[{"player":{"name":"Alice"},"message":{"literal":"bye"}}]]}"#,
    r#"{"jsonrpc":"2.0","id":43,"method":"minecraft:gamerules"}"#,
    r#"{"jsonrpc":"2.0","id":44,"method":"minecraft:gamerules/update","params":[{"key":"minecraft:keep_inventory","value":true}]}"#,
    r#"{"jsonrpc":"2.0","id":45,"method":"minecraft:gamerules/update","params":[{"key":"spawn_radius","value":12}]}"#,
    r#"{"jsonrpc":"2.0","id":46,"method":"minecraft:gamerules/update","params":[{"key":"spawn_radius","value":-5}]}"#,
    r#"{"jsonrpc":"2.0","id":47,"method":"minecraft:gamerules/update","params":[{"key":"minecraft:no_such_rule","value":1}]}"#,
    r#"{"jsonrpc":"2.0","id":48,"method":"minecraft:gamerules/update","params":[{"value":1}]}"#,
    r#"{"jsonrpc":"2.0","id":49,"method":"minecraft:gamerules/update","params":[{"key":"Bad Key","value":1}]}"#,
    r#"{"jsonrpc":"2.0","id":50,"method":"minecraft:gamerules/update","params":[{"key":"keep_inventory","value":"no"}]}"#,
    r#"{"jsonrpc":"2.0","id":63,"method":"minecraft:allowlist/add","params":[[{"name":"Outage"}]]}"#,
    r#"{"jsonrpc":"2.0","method":"minecraft:serversettings/motd/set","params":["Silent change"]}"#,
    r#"[{"jsonrpc":"2.0","id":51,"method":"minecraft:serversettings/motd"},{"jsonrpc":"2.0","method":"minecraft:players"},{"jsonrpc":"2.0","id":52}]"#,
    r#"[]"#,
    r#"{"jsonrpc":"2.0","id":53,"result":{"ok":true}}"#,
    r#"{"jsonrpc":"2.0","id":"x","result":1}"#,
    r#"{"jsonrpc":"2.0","id":54,"error":{"code":1,"message":"m"}}"#,
    r#"{"jsonrpc":"2.0","id":55,"method":{"nested":"object"}}"#,
    r#"{"jsonrpc":"2.0","id":56,"method":"minecraft:allowlist","error":5}"#,
    r#"{"jsonrpc":"2.0","id":57,"method":"minecraft:allowlist","result":null}"#,
    r#"{"jsonrpc":"2.0","id":58,"method":"minecraft:allowlist","params":null}"#,
    "{",
    "hello",
    "not json",
    "",
    "// comment only\n[ ]",
    "{'jsonrpc':'2.0',id:59,method:'minecraft:allowlist',}",
];

const SETTINGS: &[(&str, &str)] = &[
    ("autosave", "false"),
    ("difficulty", "\"hard\""),
    ("difficulty", "\"impossible\""),
    ("enforce_allowlist", "true"),
    ("use_allowlist", "false"),
    ("max_players", "7"),
    ("pause_when_empty_seconds", "0"),
    ("player_idle_timeout", "15"),
    ("allow_flight", "true"),
    ("motd", "\"New \\u00e9 motd\""),
    ("spawn_protection_radius", "4"),
    ("force_game_mode", "true"),
    ("game_mode", "\"creative\""),
    ("view_distance", "6"),
    ("simulation_distance", "5"),
    ("accept_transfers", "true"),
    ("status_heartbeat_interval", "0"),
    ("operator_user_permission_level", "2"),
    ("operator_user_permission_level", "9"),
    ("hide_online_players", "true"),
    ("status_replies", "false"),
    ("entity_broadcast_range", "5"),
    ("entity_broadcast_range", "true"),
];

pub fn transcript(port: u16) -> Vec<String> {
    let mut lines = http_checks(port);
    let mut client = Client::open(port, SECRET);
    for request in REQUESTS {
        exchange(&mut client, &mut lines, request);
    }
    for (setting, value) in SETTINGS {
        exchange(&mut client, &mut lines, &format!(r#"{{"jsonrpc":"2.0","id":"get","method":"minecraft:serversettings/{setting}"}}"#));
        exchange(&mut client, &mut lines, &format!(r#"{{"jsonrpc":"2.0","id":"set","method":"minecraft:serversettings/{setting}/set","params":[{value}]}}"#));
    }
    heartbeat(&mut client, &mut lines);
    frame_checks(port, &mut client, &mut lines);
    lines.push(format!("unmasked frame: {:?}", violation(port, &[0x81, 0x02, b'h', b'i'])));
    lines.push(format!("reserved opcode: {:?}", violation(port, &ws::frame(3, true, b"x"))));
    lines.push(format!("bad utf-8: {:?}", violation(port, &ws::frame(1, true, &[0xff, 0xfe]))));
    lines.push(format!("batch of numbers: {:?}", violation(port, &ws::frame(1, true, b"[1,2]"))));
    lines
}

fn heartbeat(client: &mut Client, lines: &mut Vec<String>) {
    let heartbeat = "notification/server/status";
    client.send(r#"{"jsonrpc":"2.0","id":"beat","method":"minecraft:serversettings/status_heartbeat_interval/set","params":[1]}"#);
    let (seen, beat) = client.until_with(heartbeat);
    lines.push(format!("heartbeat on: {seen:?} then {beat}"));
    client.send(r#"{"jsonrpc":"2.0","id":"unbeat","method":"minecraft:serversettings/status_heartbeat_interval/set","params":[0]}"#);
    client.send(SYNC);
    let mut rest = client.until(SYNC_MARKER);
    rest.retain(|frame| !frame.contains(heartbeat));
    lines.push(format!("heartbeat off: {rest:?}"));
}

fn expects_reply(request: &str) -> bool {
    request.contains(r#""id""#) && !SILENT.iter().any(|silent| request.contains(silent))
}

fn exchange(client: &mut Client, lines: &mut Vec<String>, request: &str) {
    client.send(request);
    lines.push(format!("> {request}"));
    if expects_reply(request) {
        let reply = client.next().map_or_else(|| "<closed>".to_owned(), |(opcode, payload)| ws::describe(opcode, &payload));
        lines.push(format!("< {}", sorted_rules(&reply)));
    }
    client.send(SYNC);
    let frames = client.until(SYNC_MARKER);
    lines.extend(frames.into_iter().map(|frame| format!("< {}", sorted_rules(&frame))));
}

fn sorted_rules(frame: &str) -> String {
    let Some(start) = frame.find(r#""result":[{"type""#) else {
        return frame.to_owned();
    };
    let body = &frame[start + r#""result":["#.len()..frame.len() - 2];
    let mut rules: Vec<&str> = body.split("},{").collect();
    for rule in &mut rules {
        *rule = rule.trim_start_matches('{').trim_end_matches('}');
    }
    rules.sort_unstable();
    format!("{}{{{}}}]}}", &frame[..start + r#""result":["#.len()], rules.join("},{"))
}

fn http_checks(port: u16) -> Vec<String> {
    let bearer = format!("Bearer {SECRET}");
    let protocol = format!("minecraft-v1, {SECRET}");
    let cases: Vec<(&str, String)> = vec![
        ("no key", upgrade_request("/", &[])),
        ("wrong key", upgrade_request("/", &[("Authorization", "Bearer wrong")])),
        ("empty bearer", upgrade_request("/", &[("Authorization", "Bearer ")])),
        ("protocol without origin", upgrade_request("/", &[("Sec-WebSocket-Protocol", &protocol)])),
        ("protocol bad origin", upgrade_request("/", &[("Sec-WebSocket-Protocol", &protocol), ("Origin", "http://evil.example")])),
        ("protocol good origin", upgrade_request("/", &[("Sec-WebSocket-Protocol", &protocol), ("Origin", "http://other.example")])),
        ("missing key", format!("GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nAuthorization: {bearer}\r\n\r\n")),
        ("post", format!("POST / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nContent-Length: 0\r\nAuthorization: {bearer}\r\n\r\n")),
        ("no upgrade", format!("GET / HTTP/1.1\r\nHost: x\r\nConnection: keep-alive\r\nSec-WebSocket-Version: 13\r\nAuthorization: {bearer}\r\n\r\n")),
        ("garbage", "BLAH\r\n\r\n".to_owned()),
    ];
    let mut lines = Vec::new();
    for (name, request) in cases {
        let mut stream = connect(port);
        lines.push(format!("{name}: {:?}", http_exchange(&mut stream, &request)));
    }
    let mut stream = connect(port);
    let authorized = [("Authorization", bearer.as_str())];
    lines.push(format!("other path: {:?}", http_exchange(&mut stream, &upgrade_request("/other", &authorized))));
    lines.push(format!("then version 99: {:?}", http_exchange(&mut stream, &upgrade_request("/", &authorized).replace("Version: 13", "Version: 99"))));
    lines.push(format!("then upgrade: {:?}", http_exchange(&mut stream, &upgrade_request("/", &authorized))));
    lines
}

fn frame_checks(port: u16, client: &mut Client, lines: &mut Vec<String>) {
    client.send_raw(&ws::frame(9, true, b"ping!"));
    client.send_raw(&ws::frame(2, true, br#"{"jsonrpc":"2.0","id":60,"method":"minecraft:players"}"#));
    client.send_raw(&ws::frame(1, false, br#"{"jsonrpc":"2.0","id":61,"#));
    client.send_raw(&ws::frame(0, true, br#""method":"minecraft:players"}"#));
    client.send(SYNC);
    lines.push(format!("frames: {:?}", client.until(SYNC_MARKER)));
    client.send_raw(&ws::frame(8, true, &[0x03, 0xe8, b'b', b'y', b'e']));
    lines.push(format!("close: {:?}", client.rest()));
    let mut second = Client::open(port, SECRET);
    second.send(r#"{"jsonrpc":"2.0","id":62,"method":"minecraft:players"}"#);
    second.send_raw(&ws::frame(8, true, &[]));
    lines.push(format!("empty close: {:?}", second.rest()));
}

fn violation(port: u16, bytes: &[u8]) -> Vec<String> {
    let mut client = Client::open(port, SECRET);
    client.send_raw(bytes);
    client.rest()
}

pub fn shutdown_watch(port: u16) -> Client {
    let mut client = Client::open(port, SECRET);
    client.send(SYNC);
    client.until(SYNC_MARKER);
    client
}

pub fn shutdown_transcript(mut client: Client) -> Vec<String> {
    client.rest().into_iter().map(|frame| format!("at stop: {frame}")).collect()
}

pub fn idle_transcript(port: u16) -> Vec<String> {
    let mut upgraded = Client::open(port, SECRET);
    let mut idle = connect(port);
    idle.set_read_timeout(Some(IDLE_LIMIT)).expect("the timeout is valid");
    let mut byte = [0u8; 1];
    let ending = match idle.read(&mut byte) {
        Ok(0) => "closed".to_owned(),
        Ok(_) => "answered".to_owned(),
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => "still open".to_owned(),
        Err(error) => format!("{:?}", error.kind()),
    };
    upgraded.send(SYNC);
    vec![format!("idle: {ending}"), format!("upgraded after the idle wait: {:?}", upgraded.until(SYNC_MARKER))]
}

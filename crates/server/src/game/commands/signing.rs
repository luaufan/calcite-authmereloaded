use std::rc::Rc;
use std::sync::Arc;

use calcite_brigadier::{ContextBuilder, Kind};

use super::super::chat::{PlayerChatMessage, epoch_millis};
use super::super::play::{Body, ChainProblem, SignedCommandRequest};
use super::super::text::Text;
use super::super::{Game, Listener};
use super::arguments::{Parser, Value};
use super::source::{Origin, Source};
use super::{COMMANDS, Parse, parse_command};
use crate::log;
use crate::messages::ConnectionId;

const INVALID_COMMAND_SIGNATURE: &str = "chat.disabled.invalid_command_signature";

struct SignableArgument {
    name: String,
    value: String,
}

fn signable_arguments(parse: &Parse, command: &str) -> Vec<SignableArgument> {
    let root = parse.context.root;
    let mut arguments = Vec::new();
    visit_node_arguments(&parse.context, command, &mut arguments);
    let mut context = &parse.context;
    while let Some(child) = context.child.as_deref() {
        if child.root == root {
            break;
        }
        visit_node_arguments(child, command, &mut arguments);
        context = child;
    }
    arguments
}

fn visit_node_arguments(context: &ContextBuilder<Source, Value>, command: &str, arguments: &mut Vec<SignableArgument>) {
    for parsed in &context.nodes {
        let Kind::Argument { name, parser: Parser::Message } = &COMMANDS.tree.node(parsed.node).kind else {
            continue;
        };
        if let Some((_, value)) = context.arguments.iter().find(|(argument, _)| argument == name) {
            arguments.push(SignableArgument {
                name: name.to_string(),
                value: value.range.get(command).to_owned(),
            });
        }
    }
}

impl Game {
    pub(in crate::game) fn perform_unsigned_player_command(&mut self, id: ConnectionId, source: Source, command: &str) {
        if !self.auth_allows(id, command) {
            self.tell_player(id, &Text::literal("You have to log in before running commands!").into_tag());
            return;
        }
        let parse = parse_command(source, command);
        let enforced = self.shared.services.enforces_secure_profile(&self.shared.properties);
        if enforced && !signable_arguments(&parse, command).is_empty() {
            let name = self.player(id).map(|player| player.profile.name.clone()).unwrap_or_default();
            log::error(&format!(
                "Received unsigned command packet from {name}, but the command requires signable arguments: {command}"
            ));
            let message = Text::translatable(INVALID_COMMAND_SIGNATURE, Vec::new()).color("red").into_tag();
            self.tell(Origin::Player(id), &message);
            return;
        }
        self.perform_parsed(parse, command);
    }

    pub(in crate::game) fn perform_signed_player_command(
        &mut self,
        id: ConnectionId,
        source: Source,
        request: &SignedCommandRequest,
    ) {
        if !self.auth_allows(id, &request.command) {
            self.tell_player(id, &Text::literal("You have to log in before running commands!").into_tag());
            return;
        }
        let mut parse = parse_command(source, &request.command);
        let expected = signable_arguments(&parse, &request.command);
        match self.collect_signed_arguments(id, request, &expected) {
            Ok(signed) => {
                let mut source = (*parse.context.source).clone();
                source.signed_arguments = signed;
                parse.context.source = Rc::new(source);
                self.perform_parsed(parse, &request.command);
            }
            Err(problem) => {
                if let Some(peer) = self.peers.get(&id)
                    && let Listener::Play(player) = &peer.listener
                {
                    player.report_decode_failure(&problem, &peer.commands);
                }
            }
        }
    }

    fn collect_signed_arguments(
        &mut self,
        id: ConnectionId,
        request: &SignedCommandRequest,
        expected: &[SignableArgument],
    ) -> Result<Vec<(String, PlayerChatMessage)>, ChainProblem> {
        let Some(Listener::Play(player)) = self.peers.get_mut(&id).map(|peer| &mut peer.listener) else {
            return Ok(Vec::new());
        };
        let shared = &self.shared;
        if request.arguments.is_empty() {
            return expected
                .iter()
                .map(|argument| {
                    let body = Body {
                        content: &argument.value,
                        timestamp: epoch_millis(),
                        salt: 0,
                        last_seen: &[],
                    };
                    let message = player.unpack(None, &body, shared)?;
                    Ok((argument.name.clone(), message))
                })
                .collect();
        }
        let mut signed: Vec<(String, PlayerChatMessage)> = Vec::new();
        for (name, signature) in &request.arguments {
            let Some(argument) = expected.iter().find(|argument| argument.name == *name) else {
                player.break_chain();
                return Err(mismatch(request, expected));
            };
            let body = Body {
                content: &argument.value,
                timestamp: request.timestamp,
                salt: request.salt,
                last_seen: &request.last_seen,
            };
            let message = player.unpack(Some(Arc::clone(signature)), &body, shared)?;
            match signed.iter_mut().find(|(known, _)| *known == argument.name) {
                Some((_, slot)) => *slot = message,
                None => signed.push((argument.name.clone(), message)),
            }
        }
        if expected
            .iter()
            .any(|argument| !signed.iter().any(|(name, _)| *name == argument.name))
        {
            return Err(mismatch(request, expected));
        }
        Ok(signed)
    }
}

fn mismatch(request: &SignedCommandRequest, expected: &[SignableArgument]) -> ChainProblem {
    let client: Vec<&str> = request.arguments.iter().map(|(name, _)| name.as_str()).collect();
    let server: Vec<&str> = expected.iter().map(|argument| argument.name.as_str()).collect();
    log::error(&format!(
        "Signed command mismatch between server and client ('{}'): got [{}] from client, but expected [{}]",
        request.command,
        client.join(", "),
        server.join(", ")
    ));
    ChainProblem::InvalidCommandSignature
}

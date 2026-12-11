use crate::outbox::Outbox;
use calcite_items::ItemStack;
use calcite_loot::{BlockEntityFacts, EntityParams, LootCondition, LootParams, conditions_hold};


use super::PlayListener;
use super::advancements::{PlayerAdvancements, Rewards};
use super::sight::Signal;
use crate::game::Shared;
use crate::game::scoreboard::Scoreboard;
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::drops::center;

struct UsedAt<'a> {
    level: &'a Level,
    pos: Pos,
    tool: Option<&'a ItemStack>,
    block_entity: Option<BlockEntityFacts>,
    player: EntityParams,
}

impl UsedAt<'_> {
    fn matches(&self, location: &Option<LootCondition>) -> bool {
        let Some(location) = location else {
            return true;
        };
        let params = LootParams {
            state: Some(self.level.block(self.pos)),
            origin: center(self.pos),
            tool: self.tool,
            breaker: false,
            block_entity: self.block_entity.as_ref(),
            explosion_radius: None,
            entity: Some(&self.player),
            level: self.level,
            dynamic: &[],
            container: None,
            additional_cost: false,
            enchantment: None,
        };
        crate::uncaught::uncaught(self.level.random.draw_shared(|random| conditions_hold(std::slice::from_ref(location), &params, random)))
    }
}

type Fire = fn(&mut PlayerAdvancements, &dyn Fn(&Option<LootCondition>) -> bool, &mut Rewards);

impl PlayListener {
    fn used_on_block(&mut self, (pos, tool): (Pos, Option<&ItemStack>), fire: Fire, commands: &Outbox, (shared, board): (&Shared, &Scoreboard)) {
        let level = &shared.world.levels[self.level];
        let block_entity = tool.and_then(|_| level.block_entity(pos)).map(|block_entity| block_entity.loot().facts);
        let used = UsedAt { level, pos, tool, block_entity, player: EntityParams { this: self.loot_facts(shared), ..EntityParams::default() } };
        let mut announcements = Vec::new();
        let (advancements, mut rewards) = self.rewards(commands, shared, board, &mut announcements);
        fire(advancements, &|location| used.matches(location), &mut rewards);
        for announcement in announcements {
            self.signal(Signal::Announce(announcement));
        }
    }

    pub(super) fn item_used_on_block(&mut self, pos: Pos, tool: &ItemStack, commands: &Outbox, shared: &Shared, board: &Scoreboard) {
        self.used_on_block((pos, Some(tool)), PlayerAdvancements::item_used_on_block, commands, (shared, board));
    }

    pub fn allay_dropped_item(&mut self, pos: Pos, tool: &ItemStack, commands: &Outbox, places: (&Shared, &Scoreboard)) {
        self.used_on_block((pos, Some(tool)), PlayerAdvancements::allay_dropped_item, commands, places);
    }

    pub(super) fn any_block_use(&mut self, pos: Pos, tool: &ItemStack, commands: &Outbox, places: (&Shared, &Scoreboard)) {
        self.used_on_block((pos, Some(tool)), PlayerAdvancements::any_block_use, commands, places);
    }

    pub(super) fn default_block_use(&mut self, pos: Pos, commands: &Outbox, places: (&Shared, &Scoreboard)) {
        self.used_on_block((pos, None), PlayerAdvancements::default_block_use, commands, places);
    }

    pub(super) fn placed_block(&mut self, pos: Pos, tool: &ItemStack, commands: &Outbox, shared: &Shared, board: &Scoreboard) {
        self.used_on_block((pos, Some(tool)), PlayerAdvancements::placed_block, commands, (shared, board));
    }
}

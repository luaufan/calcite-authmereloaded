const HOLD: &str = "NoAI:1b,NoGravity:1b,Invulnerable:1b,PersistenceRequired:1b";
const ERODED_BADLANDS: (i32, i32) = (929, 1039);
const FROZEN_OCEAN: (i32, i32) = (88, 465);
const OLD_STRUCTURES: (i32, i32) = (-64, 91);
pub const SITES_VERSION: &str = "1.16.5";
pub const SITES: [(i32, i32); 3] = [ERODED_BADLANDS, FROZEN_OCEAN, OLD_STRUCTURES];
pub const SITE_RADIUS: i32 = 10;

pub fn commands(version: &str, spawn: (i32, i32, i32)) -> Vec<String> {
    let (x, _, z) = spawn;
    let y = 150;
    let era: fn(i32, i32, i32) -> Vec<String> = match version {
        "1.8.9" => ancient,
        "1.12.2" => legacy,
        "1.21.4" => components,
        "26.3" | "26.4" => sounds_and_fluids,
        _ => flattened,
    };
    let mut commands = era(x, y, z);
    commands.extend(scoreboard(version));
    commands
}

fn scoreboard(version: &str) -> Vec<String> {
    let mut commands = vec![
        "scoreboard objectives add kills minecraft.custom:minecraft.mob_kills".to_owned(),
        "scoreboard objectives add points dummy".to_owned(),
        "scoreboard players set alice points 7".to_owned(),
        "scoreboard teams add red".to_owned(),
        "team add blue".to_owned(),
        "bossbar add parity:bar \"Parity\"".to_owned(),
        "data merge storage parity:store {value:5,list:[1,2,3]}".to_owned(),
    ];
    if matches!(version, "1.8.9" | "1.12.2") {
        commands[0] = "scoreboard objectives add kills stat.mobKills".to_owned();
    }
    commands
}

fn ancient(x: i32, y: i32, z: i32) -> Vec<String> {
    let hold = "NoAI:1b,Invulnerable:1b,PersistenceRequired:1b";
    let ground = y + 2;
    let row = z + 3;
    vec![
        format!("fill {} {} {} {} {} {} minecraft:stone", x - 1, y + 1, z + 2, x + 30, y + 1, z + 4),
        format!(
            "setblock {x} {y} {z} minecraft:chest 0 replace {{Items:[{{Slot:0b,id:\"minecraft:stone\",Count:3b,Damage:2s}},{{Slot:1b,id:\"minecraft:diamond_sword\",Count:1b,Damage:5s,tag:{{display:{{Name:\"Blade\",Lore:[\"one\"]}},ench:[{{id:16s,lvl:3s}}]}}}},{{Slot:2b,id:\"minecraft:spawn_egg\",Count:1b,Damage:50s}},{{Slot:3b,id:\"minecraft:potion\",Count:1b,Damage:16385s,tag:{{display:{{Name:\"Splash\"}}}}}},{{Slot:4b,id:\"minecraft:written_book\",Count:1b,tag:{{title:\"T\",author:\"A\",pages:[\"plain\",\"\\\"quoted\\\"\",\"{{\\\"text\\\":\\\"hi\\\"}}\"]}}}},{{Slot:5b,id:\"minecraft:banner\",Count:1b,Damage:4s,tag:{{BlockEntityTag:{{Base:4,Patterns:[{{Pattern:\"bri\",Color:2}}]}}}}}},{{Slot:6b,id:\"minecraft:potion\",Count:1b,Damage:8194s}},{{Slot:7b,id:\"minecraft:spawn_egg\",Count:1b,Damage:92s,tag:{{EntityTag:{{CustomName:\"Moo\"}}}}}},{{Slot:8b,id:\"minecraft:bed\",Count:1b}}]}}"
        ),
        format!("setblock {} {y} {z} minecraft:standing_sign 0 replace {{Text1:\"Hello\",Text2:\"\\\"plain\\\"\",Text3:\"\",Text4:\"\"}}", x + 2),
        format!("setblock {} {y} {z} minecraft:mob_spawner 0 replace {{EntityId:\"Skeleton\",SpawnPotentials:[{{Type:\"Zombie\",Weight:1,Properties:{{CustomName:\"Zed\"}}}}]}}", x + 4),
        format!("setblock {} {y} {z} minecraft:furnace 0 replace {{Items:[{{Slot:0b,id:\"minecraft:iron_ore\",Count:4b}}],BurnTime:5s}}", x + 6),
        format!("setblock {} {y} {z} minecraft:wall_banner 2 replace {{Base:1,Patterns:[{{Pattern:\"cr\",Color:4}}]}}", x + 8),
        format!("setblock {} {y} {} minecraft:bed 8", x + 10, z + 1),
        format!("setblock {} {y} {z} minecraft:bed 0", x + 10),
        format!("setblock {} {y} {z} minecraft:flower_pot 0 replace {{Item:\"minecraft:red_flower\",Data:2}}", x + 12),
        format!("setblock {} {y} {z} minecraft:jukebox 0 replace {{RecordItem:{{id:\"minecraft:record_cat\",Count:1b}}}}", x + 14),
        format!("summon Zombie {x} {ground} {row} {{CustomName:\"Bob\",Equipment:[{{id:\"minecraft:iron_sword\",Count:1b}},{{}},{{}},{{}},{{id:\"minecraft:leather_helmet\",Count:1b,tag:{{display:{{color:255}}}}}}],DropChances:[0.5f,0.0f,0.0f,0.0f,0.25f],{hold}}}"),
        format!("summon Villager {} {ground} {row} {{Profession:2,Career:1,Offers:{{Recipes:[{{buy:{{id:\"minecraft:emerald\",Count:1b}},sell:{{id:\"minecraft:bread\",Count:3b}},uses:0,maxUses:7}}]}},{hold}}}", x + 2),
        format!("summon EntityHorse {} {ground} {row} {{Type:0,Tame:1b,SaddleItem:{{id:\"minecraft:saddle\",Count:1b}},ArmorItem:{{id:\"minecraft:iron_horse_armor\",Count:1b}},Variant:513,{hold}}}", x + 4),
        format!("summon EntityHorse {} {ground} {row} {{Type:1,Tame:1b,ChestedHorse:1b,Items:[{{Slot:2b,id:\"minecraft:apple\",Count:1b}}],{hold}}}", x + 6),
        format!("summon EntityHorse {} {ground} {row} {{Type:3,{hold}}}", x + 8),
        format!("summon Skeleton {} {ground} {row} {{Riding:{{id:\"Pig\",Saddle:1b,Riding:{{id:\"Cow\",{hold}}},{hold}}},{hold}}}", x + 10),
        format!("summon Skeleton {} {ground} {row} {{SkeletonType:1b,{hold}}}", x + 12),
        format!("summon Guardian {} {ground} {row} {{Elder:1b,{hold}}}", x + 14),
        format!("summon ArmorStand {} {ground} {row} {{Equipment:[{{id:\"minecraft:torch\",Count:1b}},{{id:\"minecraft:golden_boots\",Count:1b}},{{}},{{}},{{id:\"minecraft:pumpkin\",Count:1b}}],ShowArms:1b,Silent:1b}}", x + 16),
        format!("summon MinecartChest {} {ground} {row} {{Items:[{{Slot:0b,id:\"minecraft:coal\",Count:9b}}]}}", x + 18),
        format!("summon Item {} {ground} {row} {{Item:{{id:\"minecraft:apple\",Count:5b}},PickupDelay:32767,Age:-32768}}", x + 20),
        format!("summon Ozelot {} {ground} {row} {{CatType:2,Owner:\"Notch\",{hold}}}", x + 22),
        format!("summon Wolf {} {ground} {row} {{CollarColor:3b,{hold}}}", x + 24),
        format!("summon Zombie {} {ground} {row} {{IsBaby:1b,{hold}}}", x + 26),
    ]
}

fn legacy(x: i32, y: i32, z: i32) -> Vec<String> {
    vec![
        format!(
            "setblock {x} {y} {z} chest 0 replace {{Items:[{{Slot:0b,id:\"minecraft:stone\",Count:3b,Damage:2s}},{{Slot:1b,id:\"minecraft:diamond_sword\",Count:1b,Damage:5s,tag:{{display:{{Name:\"Blade\",Lore:[\"one\",\"two\"]}},ench:[{{id:16s,lvl:3s}}]}}}},{{Slot:2b,id:\"minecraft:spawn_egg\",Count:1b,tag:{{EntityTag:{{id:\"minecraft:cow\"}}}}}},{{Slot:3b,id:\"minecraft:potion\",Count:1b,tag:{{Potion:\"minecraft:swiftness\"}}}},{{Slot:4b,id:\"minecraft:written_book\",Count:1b,tag:{{title:\"T\",author:\"A\",pages:[\"{{\\\"text\\\":\\\"hi\\\"}}\"]}}}},{{Slot:5b,id:\"minecraft:banner\",Count:1b,Damage:4s,tag:{{BlockEntityTag:{{Patterns:[{{Pattern:\"bri\",Color:2}}]}}}}}},{{Slot:6b,id:\"minecraft:wool\",Count:2b,Damage:14s}},{{Slot:7b,id:\"minecraft:skull\",Count:1b,Damage:3s,tag:{{SkullOwner:\"Notch\"}}}},{{Slot:8b,id:\"minecraft:fireworks\",Count:1b,tag:{{Fireworks:{{Flight:2b,Explosions:[{{Type:1b,Colors:[I;255]}}]}}}}}}]}}"
        ),
        format!("setblock {} {y} {z} standing_sign 0 replace {{Text1:\"{{\\\"text\\\":\\\"Hello\\\"}}\",Text2:\"\\\"plain\\\"\",Text3:\"\",Text4:\"\"}}", x + 2),
        format!("setblock {} {y} {z} mob_spawner 0 replace {{SpawnData:{{id:\"minecraft:skeleton\"}},SpawnPotentials:[{{Weight:1,Entity:{{id:\"minecraft:zombie\"}}}}]}}", x + 4),
        format!("setblock {} {y} {z} furnace 0 replace {{Items:[{{Slot:0b,id:\"minecraft:iron_ore\",Count:4b}}],BurnTime:5s}}", x + 6),
        format!("setblock {} {y} {z} wall_banner 2 replace {{Base:1,Patterns:[{{Pattern:\"cr\",Color:4}}]}}", x + 8),
        format!("setblock {} {y} {z} bed 0", x + 10),
        format!("setblock {} {y} {z} flower_pot 0 replace {{Item:\"minecraft:red_flower\",Data:2}}", x + 12),
        format!("setblock {} {y} {z} noteblock 0 replace {{note:5b}}", x + 14),
        format!("setblock {} {y} {z} jukebox 0 replace {{RecordItem:{{id:\"minecraft:record_cat\",Count:1b}}}}", x + 16),
        format!("summon zombie {x} {} {} {{CustomName:\"Bob\",HandItems:[{{id:\"minecraft:iron_sword\",Count:1b}},{{}}],ArmorItems:[{{}},{{}},{{}},{{id:\"minecraft:leather_helmet\",Count:1b,tag:{{display:{{color:255}}}}}}],{HOLD}}}", y + 2, z + 3),
        format!("summon villager {} {} {} {{Profession:2,Career:1,Offers:{{Recipes:[{{buy:{{id:\"minecraft:emerald\",Count:1b}},sell:{{id:\"minecraft:bread\",Count:3b}},uses:0,maxUses:7}}]}},{HOLD}}}", x + 2, y + 2, z + 3),
        format!("summon horse {} {} {} {{Tame:1b,SaddleItem:{{id:\"minecraft:saddle\",Count:1b}},ArmorItem:{{id:\"minecraft:iron_horse_armor\",Count:1b}},Variant:513,{HOLD}}}", x + 4, y + 2, z + 3),
        format!("summon pig {} {} {} {{Saddle:1b,Passengers:[{{id:\"minecraft:skeleton\",HandItems:[{{id:\"minecraft:bow\",Count:1b}},{{}}]}}],{HOLD}}}", x + 6, y + 2, z + 3),
        format!("summon chest_minecart {} {} {} {{Items:[{{Slot:0b,id:\"minecraft:coal\",Count:9b}}],NoGravity:1b}}", x + 8, y + 2, z + 3),
        format!("summon item {} {} {} {{Item:{{id:\"minecraft:apple\",Count:5b}},PickupDelay:32767,Age:-32768,NoGravity:1b}}", x + 10, y + 2, z + 3),
        format!("summon armor_stand {} {} {} {{ArmorItems:[{{id:\"minecraft:golden_boots\",Count:1b}},{{}},{{}},{{id:\"minecraft:pumpkin\",Count:1b}}],HandItems:[{{id:\"minecraft:torch\",Count:1b}},{{}}],ShowArms:1b,NoGravity:1b}}", x + 12, y + 2, z + 3),
        format!("summon ocelot {} {} {} {{CatType:2,Owner:\"Notch\",{HOLD}}}", x + 14, y + 2, z + 3),
        format!("summon falling_block {} {} {} {{Block:\"minecraft:wool\",Data:3b,Time:1,NoGravity:1b,DropItem:0b}}", x + 16, y + 2, z + 3),
        format!("summon arrow {} {} {} {{NoGravity:1b,pickup:1b}}", x + 18, y + 2, z + 3),
        format!("summon wolf {} {} {} {{CollarColor:3b,Angry:0b,{HOLD}}}", x + 20, y + 2, z + 3),
        format!("summon skeleton_horse {} {} {} {{{HOLD}}}", x + 22, y + 2, z + 3),
        format!("summon guardian {} {} {} {{Elder:1b,{HOLD}}}", x + 24, y + 2, z + 3),
        format!("summon zombie_villager {} {} {} {{Profession:3,{HOLD}}}", x + 26, y + 2, z + 3),
    ]
}

fn flattened(x: i32, y: i32, z: i32) -> Vec<String> {
    vec![
        format!(
            "setblock {x} {y} {z} minecraft:chest{{Items:[{{Slot:0b,id:\"minecraft:granite\",Count:3b}},{{Slot:1b,id:\"minecraft:diamond_sword\",Count:1b,tag:{{Damage:5,display:{{Name:'{{\"text\":\"Blade\"}}',Lore:['\"one\"']}},Enchantments:[{{id:\"minecraft:sharpness\",lvl:3s}}],HideFlags:2,Unbreakable:1b}}}},{{Slot:2b,id:\"minecraft:cow_spawn_egg\",Count:1b,tag:{{EntityTag:{{id:\"minecraft:cow\",CustomName:'\"Moo\"'}}}}}},{{Slot:3b,id:\"minecraft:potion\",Count:1b,tag:{{Potion:\"minecraft:swiftness\",CustomPotionEffects:[{{Id:1b,Amplifier:1b,Duration:200}}]}}}},{{Slot:4b,id:\"minecraft:written_book\",Count:1b,tag:{{title:\"T\",author:\"A\",pages:['{{\"text\":\"hi\"}}']}}}},{{Slot:5b,id:\"minecraft:red_banner\",Count:1b,tag:{{BlockEntityTag:{{Patterns:[{{Pattern:\"bri\",Color:2}}]}}}}}},{{Slot:6b,id:\"minecraft:player_head\",Count:1b,tag:{{SkullOwner:{{Name:\"Notch\"}}}}}},{{Slot:7b,id:\"minecraft:firework_rocket\",Count:1b,tag:{{Fireworks:{{Flight:2b,Explosions:[{{Type:1b,Colors:[I;255]}}]}}}}}},{{Slot:8b,id:\"minecraft:leather_chestplate\",Count:1b,tag:{{display:{{color:255}},AttributeModifiers:[{{AttributeName:\"generic.armor\",Name:\"a\",Amount:2.0d,Operation:0,UUID:[I;1,2,3,4],Slot:\"chest\"}}]}}}},{{Slot:9b,id:\"minecraft:shield\",Count:1b,tag:{{BlockEntityTag:{{Base:3,Patterns:[{{Pattern:\"cr\",Color:4}}]}}}}}},{{Slot:10b,id:\"minecraft:enchanted_book\",Count:1b,tag:{{StoredEnchantments:[{{id:\"minecraft:mending\",lvl:1s}}]}}}},{{Slot:11b,id:\"minecraft:filled_map\",Count:1b,tag:{{map:0}}}},{{Slot:12b,id:\"minecraft:crossbow\",Count:1b,tag:{{Charged:1b,ChargedProjectiles:[{{id:\"minecraft:arrow\",Count:1b}}]}}}},{{Slot:13b,id:\"minecraft:suspicious_stew\",Count:1b,tag:{{Effects:[{{EffectId:9,EffectDuration:100}}]}}}}]}}"
        ),
        format!("setblock {} {y} {z} minecraft:oak_sign{{Text1:'{{\"text\":\"Hello\"}}',Text2:'\"plain\"',Color:\"red\",GlowingText:1b}}", x + 2),
        format!("setblock {} {y} {z} minecraft:spawner{{SpawnData:{{id:\"minecraft:skeleton\"}},SpawnPotentials:[{{Weight:1,Entity:{{id:\"minecraft:zombie\"}}}}]}}", x + 4),
        format!("setblock {} {y} {z} minecraft:furnace{{Items:[{{Slot:0b,id:\"minecraft:iron_ore\",Count:4b}}],BurnTime:5s,CustomName:'\"Oven\"'}}", x + 6),
        format!("setblock {} {y} {z} minecraft:red_wall_banner{{Patterns:[{{Pattern:\"cr\",Color:4}}],CustomName:'\"Flag\"'}}", x + 8),
        format!("setblock {} {y} {z} minecraft:beehive{{Bees:[{{EntityData:{{id:\"minecraft:bee\"}},TicksInHive:3,MinOccupationTicks:600}}]}}", x + 10),
        format!("setblock {} {y} {z} minecraft:jukebox{{RecordItem:{{id:\"minecraft:music_disc_cat\",Count:1b}}}}", x + 12),
        format!("setblock {} {y} {z} minecraft:player_head{{SkullOwner:{{Name:\"Notch\",Id:[I;1,2,3,4]}}}}", x + 14),
        format!("setblock {} {y} {z} minecraft:lectern{{Book:{{id:\"minecraft:writable_book\",Count:1b,tag:{{pages:[\"p\"]}}}},Page:0}}", x + 16),
        format!("setblock {} {y} {z} minecraft:campfire{{Items:[{{Slot:0b,id:\"minecraft:beef\",Count:1b}}],CookingTimes:[I;5,0,0,0],CookingTotalTimes:[I;600,0,0,0]}}", x + 18),
        format!("summon minecraft:zombie {x} {} {} {{CustomName:'\"Bob\"',HandItems:[{{id:\"minecraft:iron_sword\",Count:1b,tag:{{Damage:2}}}},{{}}],ArmorItems:[{{}},{{}},{{}},{{id:\"minecraft:leather_helmet\",Count:1b,tag:{{display:{{color:255}}}}}}],Attributes:[{{Name:\"generic.max_health\",Base:30.0d}}],{HOLD}}}", y + 2, z + 3),
        format!("summon minecraft:villager {} {} {} {{VillagerData:{{profession:\"minecraft:farmer\",level:2,type:\"minecraft:plains\"}},Offers:{{Recipes:[{{buy:{{id:\"minecraft:emerald\",Count:1b}},sell:{{id:\"minecraft:bread\",Count:3b}},uses:0,maxUses:7}}]}},Gossips:[{{Type:\"minor_positive\",Value:5,Target:[I;1,2,3,4]}}],{HOLD}}}", x + 2, y + 2, z + 3),
        format!("summon minecraft:horse {} {} {} {{Tame:1b,SaddleItem:{{id:\"minecraft:saddle\",Count:1b}},ArmorItem:{{id:\"minecraft:iron_horse_armor\",Count:1b}},Variant:513,{HOLD}}}", x + 4, y + 2, z + 3),
        format!("summon minecraft:pig {} {} {} {{Saddle:1b,Passengers:[{{id:\"minecraft:skeleton\",HandItems:[{{id:\"minecraft:bow\",Count:1b}},{{}}]}}],{HOLD}}}", x + 6, y + 2, z + 3),
        format!("summon minecraft:chest_minecart {} {} {} {{Items:[{{Slot:0b,id:\"minecraft:coal\",Count:9b}}],NoGravity:1b}}", x + 8, y + 2, z + 3),
        format!("summon minecraft:item {} {} {} {{Item:{{id:\"minecraft:apple\",Count:5b}},PickupDelay:32767,Age:-32768,NoGravity:1b}}", x + 10, y + 2, z + 3),
        format!("summon minecraft:armor_stand {} {} {} {{ArmorItems:[{{id:\"minecraft:golden_boots\",Count:1b}},{{}},{{}},{{id:\"minecraft:carved_pumpkin\",Count:1b}}],HandItems:[{{id:\"minecraft:torch\",Count:1b}},{{}}],ShowArms:1b,NoGravity:1b}}", x + 12, y + 2, z + 3),
        format!("summon minecraft:cat {} {} {} {{CatType:2,{HOLD}}}", x + 14, y + 2, z + 3),
        format!("summon minecraft:falling_block {} {} {} {{BlockState:{{Name:\"minecraft:red_wool\"}},Time:1,NoGravity:1b,DropItem:0b}}", x + 16, y + 2, z + 3),
        format!("summon minecraft:arrow {} {} {} {{NoGravity:1b,pickup:1b,Potion:\"minecraft:healing\"}}", x + 18, y + 2, z + 3),
        format!("summon minecraft:wolf {} {} {} {{CollarColor:3b,{HOLD}}}", x + 20, y + 2, z + 3),
        format!("summon minecraft:fox {} {} {} {{Type:\"snow\",{HOLD}}}", x + 22, y + 2, z + 3),
        format!("summon minecraft:tropical_fish {} {} {} {{Variant:65536,{HOLD}}}", x + 24, y + 2, z + 3),
        format!("summon minecraft:area_effect_cloud {} {} {} {{Particle:\"minecraft:entity_effect\",Radius:2.0f,Duration:999999,Potion:\"minecraft:swiftness\"}}", x + 26, y + 2, z + 3),
        format!("summon minecraft:item_frame {} {} {} {{Facing:3b,Item:{{id:\"minecraft:compass\",Count:1b}},Fixed:1b}}", x + 28, y, z),
        format!("summon minecraft:llama {} {} {} {{DecorItem:{{id:\"minecraft:red_carpet\",Count:1b}},Strength:3,{HOLD}}}", x + 30, y + 2, z + 3),
        format!("summon minecraft:panda {} {} {} {{MainGene:\"lazy\",HiddenGene:\"worried\",{HOLD}}}", x + 32, y + 2, z + 3),
    ]
}

fn sounds_and_fluids(x: i32, y: i32, z: i32) -> Vec<String> {
    vec![
        format!(
            "setblock {x} {y} {z} minecraft:chest{{Items:[{{Slot:0b,id:\"minecraft:stick\",count:1,components:{{\"minecraft:equippable\":{{slot:\"head\"}},\"minecraft:consumable\":{{consume_seconds:2.0f}}}}}},{{Slot:1b,id:\"minecraft:diamond_helmet\",count:1,components:{{\"minecraft:equippable\":{{slot:\"head\",equip_sound:\"minecraft:item.armor.equip_gold\"}}}}}},{{Slot:2b,id:\"minecraft:apple\",count:2,components:{{\"minecraft:consumable\":{{sound:\"minecraft:entity.generic.drink\"}}}}}},{{Slot:3b,id:\"minecraft:carved_pumpkin\",count:1,components:{{\"minecraft:tooltip_display\":{{hidden_components:[\"equippable\",\"minecraft:consumable\"]}},\"!minecraft:equippable\":{{}}}}}}]}}"
        ),
        format!("summon minecraft:zombie {} {} {} {{equipment:{{head:{{id:\"minecraft:leather_helmet\",count:1,components:{{\"minecraft:equippable\":{{slot:\"head\",shearing_sound:\"minecraft:item.shears.snip\"}}}}}}}},{HOLD}}}", x + 2, y + 2, z + 3),
        format!("fill {} {} {} {} {} {} minecraft:stone", x - 4, y - 1, z - 4, x + 4, y - 1, z + 4),
        format!("setblock {} {y} {z} minecraft:water", x - 3),
        format!("setblock {} {y} {z} minecraft:lava", x + 3),
    ]
}

fn components(x: i32, y: i32, z: i32) -> Vec<String> {
    vec![
        format!(
            "setblock {x} {y} {z} minecraft:chest{{Items:[{{Slot:0b,id:\"minecraft:granite\",count:3}},{{Slot:1b,id:\"minecraft:diamond_sword\",count:1,components:{{\"minecraft:damage\":5,\"minecraft:custom_name\":'\"Blade\"',\"minecraft:lore\":['\"one\"'],\"minecraft:enchantments\":{{levels:{{\"minecraft:sharpness\":3}},show_in_tooltip:false}},\"minecraft:unbreakable\":{{}}}}}},{{Slot:2b,id:\"minecraft:cow_spawn_egg\",count:1,components:{{\"minecraft:entity_data\":{{id:\"minecraft:cow\",CustomName:'\"Moo\"'}}}}}},{{Slot:3b,id:\"minecraft:potion\",count:1,components:{{\"minecraft:potion_contents\":{{potion:\"minecraft:swiftness\",custom_effects:[{{id:\"minecraft:speed\",amplifier:1b,duration:200}}]}}}}}},{{Slot:4b,id:\"minecraft:written_book\",count:1,components:{{\"minecraft:written_book_content\":{{title:\"T\",author:\"A\",pages:['\"hi\"']}}}}}},{{Slot:5b,id:\"minecraft:red_banner\",count:1,components:{{\"minecraft:banner_patterns\":[{{pattern:\"minecraft:bricks\",color:\"lime\"}}]}}}},{{Slot:6b,id:\"minecraft:player_head\",count:1,components:{{\"minecraft:profile\":{{name:\"Notch\"}}}}}},{{Slot:7b,id:\"minecraft:firework_rocket\",count:1,components:{{\"minecraft:fireworks\":{{flight_duration:2b,explosions:[{{shape:\"large_ball\",colors:[I;255]}}]}}}}}},{{Slot:8b,id:\"minecraft:leather_chestplate\",count:1,components:{{\"minecraft:dyed_color\":{{rgb:255,show_in_tooltip:false}},\"minecraft:attribute_modifiers\":{{modifiers:[{{type:\"minecraft:armor\",id:\"parity:a\",amount:2.0d,operation:\"add_value\",slot:\"chest\"}}]}}}}}},{{Slot:9b,id:\"minecraft:filled_map\",count:1,components:{{\"minecraft:map_id\":0}}}},{{Slot:10b,id:\"minecraft:crossbow\",count:1,components:{{\"minecraft:charged_projectiles\":[{{id:\"minecraft:arrow\",count:1}}]}}}},{{Slot:11b,id:\"minecraft:bundle\",count:1,components:{{\"minecraft:bundle_contents\":[{{id:\"minecraft:stick\",count:2}}]}}}}]}}"
        ),
        format!("setblock {} {y} {z} minecraft:oak_sign{{front_text:{{messages:['\"Hello\"','\"\"','\"\"','\"\"'],color:\"red\",has_glowing_text:1b}},is_waxed:1b}}", x + 2),
        format!("setblock {} {y} {z} minecraft:spawner{{SpawnData:{{entity:{{id:\"minecraft:skeleton\"}}}},SpawnPotentials:[{{weight:1,data:{{entity:{{id:\"minecraft:zombie\"}}}}}}]}}", x + 4),
        format!("setblock {} {y} {z} minecraft:furnace{{Items:[{{Slot:0b,id:\"minecraft:iron_ore\",count:4}}],lit_time_remaining:5s,CustomName:'\"Oven\"'}}", x + 6),
        format!("setblock {} {y} {z} minecraft:red_wall_banner{{patterns:[{{pattern:\"minecraft:cross\",color:\"yellow\"}}],CustomName:'\"Flag\"'}}", x + 8),
        format!("setblock {} {y} {z} minecraft:beehive{{bees:[{{entity_data:{{id:\"minecraft:bee\"}},ticks_in_hive:3,min_ticks_in_hive:600}}]}}", x + 10),
        format!("setblock {} {y} {z} minecraft:jukebox{{RecordItem:{{id:\"minecraft:music_disc_cat\",count:1}}}}", x + 12),
        format!("setblock {} {y} {z} minecraft:decorated_pot{{sherds:[\"minecraft:brick\",\"minecraft:angler_pottery_sherd\",\"minecraft:brick\",\"minecraft:brick\"],item:{{id:\"minecraft:stick\",count:1}}}}", x + 14),
        format!("setblock {} {y} {z} minecraft:campfire{{Items:[{{Slot:0b,id:\"minecraft:beef\",count:1}}],CookingTimes:[I;5,0,0,0],CookingTotalTimes:[I;600,0,0,0]}}", x + 16),
        format!("setblock {} {y} {z} minecraft:trial_spawner{{normal_config:{{spawn_potentials:[{{weight:1,data:{{entity:{{id:\"minecraft:zombie\"}}}}}}]}}}}", x + 18),
        format!("summon minecraft:zombie {x} {} {} {{CustomName:'\"Bob\"',HandItems:[{{id:\"minecraft:iron_sword\",count:1,components:{{\"minecraft:damage\":2}}}},{{}}],ArmorItems:[{{}},{{}},{{}},{{id:\"minecraft:leather_helmet\",count:1}}],attributes:[{{id:\"minecraft:max_health\",base:30.0d}}],{HOLD}}}", y + 2, z + 3),
        format!("summon minecraft:villager {} {} {} {{VillagerData:{{profession:\"minecraft:farmer\",level:2,type:\"minecraft:plains\"}},Offers:{{Recipes:[{{buy:{{id:\"minecraft:emerald\",count:1}},sell:{{id:\"minecraft:bread\",count:3}},uses:0,maxUses:7}}]}},{HOLD}}}", x + 2, y + 2, z + 3),
        format!("summon minecraft:horse {} {} {} {{Tame:1b,SaddleItem:{{id:\"minecraft:saddle\",count:1}},body_armor_item:{{id:\"minecraft:iron_horse_armor\",count:1}},Variant:513,{HOLD}}}", x + 4, y + 2, z + 3),
        format!("summon minecraft:pig {} {} {} {{Saddle:1b,Passengers:[{{id:\"minecraft:skeleton\",HandItems:[{{id:\"minecraft:bow\",count:1}},{{}}]}}],{HOLD}}}", x + 6, y + 2, z + 3),
        format!("summon minecraft:chest_minecart {} {} {} {{Items:[{{Slot:0b,id:\"minecraft:coal\",count:9}}],NoGravity:1b}}", x + 8, y + 2, z + 3),
        format!("summon minecraft:item {} {} {} {{Item:{{id:\"minecraft:apple\",count:5}},PickupDelay:32767,Age:-32768,NoGravity:1b}}", x + 10, y + 2, z + 3),
        format!("summon minecraft:armor_stand {} {} {} {{ArmorItems:[{{id:\"minecraft:golden_boots\",count:1}},{{}},{{}},{{id:\"minecraft:carved_pumpkin\",count:1}}],HandItems:[{{id:\"minecraft:torch\",count:1}},{{}}],ShowArms:1b,NoGravity:1b}}", x + 12, y + 2, z + 3),
        format!("summon minecraft:cat {} {} {} {{variant:\"minecraft:jellie\",{HOLD}}}", x + 14, y + 2, z + 3),
        format!("summon minecraft:falling_block {} {} {} {{BlockState:{{Name:\"minecraft:red_wool\"}},Time:1,NoGravity:1b,DropItem:0b}}", x + 16, y + 2, z + 3),
        format!("summon minecraft:arrow {} {} {} {{NoGravity:1b,pickup:1b,item:{{id:\"minecraft:tipped_arrow\",count:1,components:{{\"minecraft:potion_contents\":{{potion:\"minecraft:healing\"}}}}}}}}", x + 18, y + 2, z + 3),
        format!("summon minecraft:wolf {} {} {} {{CollarColor:3b,variant:\"minecraft:snowy\",{HOLD}}}", x + 20, y + 2, z + 3),
        format!("summon minecraft:area_effect_cloud {} {} {} {{Radius:2.0f,Duration:999999,potion_contents:{{potion:\"minecraft:swiftness\"}}}}", x + 22, y + 2, z + 3),
        format!("summon minecraft:item_frame {} {} {} {{Facing:3b,Item:{{id:\"minecraft:compass\",count:1}},Fixed:1b}}", x + 24, y, z),
        format!("summon minecraft:llama {} {} {} {{body_armor_item:{{id:\"minecraft:red_carpet\",count:1}},Strength:3,{HOLD}}}", x + 26, y + 2, z + 3),
        format!("summon minecraft:armadillo {} {} {} {{{HOLD}}}", x + 28, y + 2, z + 3),
        format!("summon minecraft:bogged {} {} {} {{{HOLD}}}", x + 30, y + 2, z + 3),
    ]
}

//! Original clean-room Item, Liquid, and Energy Trash Cans (`MIT`, pure `horizon-mod-api`).

use mod_api::{
    Block, BlockEntityPart, BlockEntityTickEvent, BlockEntityTickPostEvent,
    BlockEntityTicksEvent, BlockPart, BlocksEvent, ClientHost, Direction, ENERGY, FLUIDS, Flow,
    GameMode, Hooks, Host, HostTransaction, Identifier, InteractionResult, ItemKey, ItemStack,
    MenuQuickMoveEvent, ModContainer, ModEnergyBuffer, ModFluidTanks, Registrar,
    RegistrationContext, Screen, ScreenDrawEvent, ScreenEvent, ScreenTooltipEvent, ServerHost,
    SoundSource, Tag, UseItemOnEvent, UseWithoutItemEvent,
};

const NBT_VOIDED_ITEMS: &str = "tc_voided_items";
const NBT_VOIDED_ENERGY: &str = "tc_voided_energy";
const NBT_ENERGY: &str = "energy";

const DATA_VOIDED_LO: usize = 0;
const DATA_VOIDED_HI: usize = 1;

fn split_u32(val: u32) -> (i32, i32) {
    ((val & 0xFFFF) as i32, ((val >> 16) & 0xFFFF) as i32)
}

fn join_u32(data: &[i32]) -> u32 {
    let lo = data.first().copied().unwrap_or(0).max(0) as u32;
    let hi = data.get(1).copied().unwrap_or(0).max(0) as u32;
    (hi << 16) | (lo & 0xFFFF)
}

fn get_nbt_int(nbt: &mod_api::Compound, key: &str) -> u32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(n)) => (*n).max(0) as u32,
        _ => 0,
    }
}

fn write_open_waila_line(nbt: &mut mod_api::Compound, line: String) {
    let mut ow = mod_api::Compound::new();
    ow.insert("lines".into(), Tag::List(vec![Tag::String(line.as_str().into())]));
    nbt.insert("open_waila".into(), Tag::Compound(ow));
}

fn item_key(host: &dyn Host, id: &str) -> Option<ItemKey> {
    let ident = Identifier::parse(id).ok()?;
    host.item_key(&ident)
}

pub fn is_fluid_bucket(item_id: &str) -> bool {
    matches!(
        item_id,
        "minecraft:water_bucket" | "minecraft:lava_bucket" | "minecraft:powder_snow_bucket"
    )
}

// ===========================================================================
// Item Trash Can (1-slot void container + GUI)
// ===========================================================================

pub struct ItemTrashCanPart;

#[mod_api::horizon_part]
impl BlockPart for ItemTrashCanPart {
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }

    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for ItemTrashCanPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.data.len() < 2 {
            event.entity.data.resize(2, 0);
        }
        let mut voided = get_nbt_int(&event.entity.nbt, NBT_VOIDED_ITEMS);
        if let Some(slot) = event.entity.items.first_mut()
            && let Some(stack) = slot.take()
        {
            voided = voided.saturating_add(stack.count());
            event
                .entity
                .nbt
                .insert(NBT_VOIDED_ITEMS.into(), Tag::Int(voided as i32));
            write_open_waila_line(&mut event.entity.nbt, format!("Voided items: {voided}"));
        } else if !event.entity.nbt.contains_key(&"open_waila".into()) {
            write_open_waila_line(&mut event.entity.nbt, format!("Voided items: {voided}"));
        }
        let (lo, hi) = split_u32(voided);
        event.entity.data[DATA_VOIDED_LO] = lo;
        event.entity.data[DATA_VOIDED_HI] = hi;
    }

    fn screen(&self, _host: &dyn Host, _event: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0,
            height: 150.0,
            slots: vec![Some([80.0, 35.0])],
            inventory_x: 8.0,
            inventory_y: 68.0,
            own_labels: true,
            own_background: false,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }

    fn screen_draw(&self, _host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [ox, oy] = event.origin;
        let voided = join_u32(event.data);
        event
            .draw
            .text("Item Trash Can", [ox + 8.0, oy + 6.0], 0xFF40_4040, false);
        event
            .draw
            .text(&format!("Voided: {voided}"), [ox + 8.0, oy + 20.0], 0xFF60_6060, false);
        event
            .draw
            .text("Inventory", [ox + 8.0, oy + 56.0], 0xFF40_4040, false);
    }

    fn screen_tooltip(&self, _host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        let [mx, my] = event.at;
        if (78.0..=98.0).contains(&mx) && (33.0..=53.0).contains(&my) {
            event.lines.push("Destroys inserted items".to_owned());
        }
    }

    fn menu_quick_move(
        &self,
        _host: &mut dyn ServerHost,
        _event: &mut MenuQuickMoveEvent<'_>,
    ) -> Flow {
        Flow::Continue
    }
}

// ===========================================================================
// Liquid Trash Can (FLUIDS capability + bucket right-click voiding)
// ===========================================================================

pub struct LiquidTrashCanPart;

#[mod_api::horizon_part]
impl BlockPart for LiquidTrashCanPart {
    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let held = event.click.stack.as_ref()?;
        let hid = held.item().id(host);
        if !is_fluid_bucket(&hid) {
            return None;
        }
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let pos = event.click.pos;
        if let Some(be) = host.block_entity(level, pos) {
            let mut data = be.data_slots(host).unwrap_or_default();
            if data.len() < 2 {
                data.resize(2, 0);
            }
            let voided = join_u32(&data).saturating_add(1000);
            let (lo, hi) = split_u32(voided);
            data[DATA_VOIDED_LO] = lo;
            data[DATA_VOIDED_HI] = hi;
            let _ = be.set_data_slots(host, data);
        }
        if player.game_mode(host) != Some(GameMode::Creative)
            && let Some(slot) = player.selected_slot(host)
            && let Some(bk) = item_key(host, "minecraft:bucket")
        {
            let _ = player.set_inventory_slot(host, slot as u32, ItemStack::new(bk, 1));
        }
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let sound = if hid == "minecraft:lava_bucket" {
            "minecraft:item.bucket.empty_lava"
        } else {
            "minecraft:item.bucket.empty"
        };
        level.play_sound(host, sound, at, SoundSource::Blocks, 0.9, 1.0);
        Some(InteractionResult::Consume)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for LiquidTrashCanPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick_post(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickPostEvent<'_>,
    ) {
        let Some(pos) = event.entity.position(host) else {
            return;
        };
        let Some(level) = event.entity.level(host) else {
            return;
        };
        if let Some(cap) = level.capability(host, &FLUIDS, pos, None) {
            let amt = cap.amount(host, 0);
            if amt > 0
                && let Some(res) = cap.resource(host, 0)
            {
                let drained = host
                    .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, 0, &res, amt)))
                    .unwrap_or(0);
                if drained > 0 {
                    let mut data = event.entity.data_slots(host).unwrap_or_default();
                    if data.len() < 2 {
                        data.resize(2, 0);
                    }
                    let next = join_u32(&data).saturating_add(drained);
                    let (lo, hi) = split_u32(next);
                    data[DATA_VOIDED_LO] = lo;
                    data[DATA_VOIDED_HI] = hi;
                    let _ = event.entity.set_data_slots(host, data);
                }
            }
        }
    }
}

// ===========================================================================
// Energy Trash Can (ENERGY capability — accepts & voids FE immediately)
// ===========================================================================

pub struct EnergyTrashCanPart;

#[mod_api::horizon_part]
impl BlockPart for EnergyTrashCanPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for EnergyTrashCanPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let cur = get_nbt_int(&event.entity.nbt, NBT_ENERGY);
        if cur > 0 {
            let voided = get_nbt_int(&event.entity.nbt, NBT_VOIDED_ENERGY).saturating_add(cur);
            event
                .entity
                .nbt
                .insert(NBT_VOIDED_ENERGY.into(), Tag::Int(voided as i32));
            event.entity.nbt.insert(NBT_ENERGY.into(), Tag::Int(0));
            write_open_waila_line(&mut event.entity.nbt, format!("Voided energy: {voided} FE"));
        } else if !event.entity.nbt.contains_key(&"open_waila".into()) {
            let voided = get_nbt_int(&event.entity.nbt, NBT_VOIDED_ENERGY);
            write_open_waila_line(&mut event.entity.nbt, format!("Voided energy: {voided} FE"));
        }
    }

    fn block_entity_tick_post(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickPostEvent<'_>,
    ) {
        let Some(pos) = event.entity.position(host) else {
            return;
        };
        let Some(level) = event.entity.level(host) else {
            return;
        };
        let offsets = [
            ([0, -1, 0], Direction::Up),
            ([0, 1, 0], Direction::Down),
            ([0, 0, -1], Direction::South),
            ([0, 0, 1], Direction::North),
            ([-1, 0, 0], Direction::East),
            ([1, 0, 0], Direction::West),
        ];
        let mut total_pulled = 0u32;
        for (off, face) in offsets {
            let npos = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
            if let Some(src) = level.capability(host, &ENERGY, npos, Some(face)) {
                let pulled = host
                    .transaction(|host, tx| Ok::<u32, ()>(src.extract(host, tx, 100_000)))
                    .unwrap_or(0);
                total_pulled = total_pulled.saturating_add(pulled);
            }
        }
        if total_pulled > 0 {
            let mut data = event.entity.data_slots(host).unwrap_or_default();
            if data.len() < 2 {
                data.resize(2, 0);
            }
            let next = join_u32(&data).saturating_add(total_pulled);
            let (lo, hi) = split_u32(next);
            data[DATA_VOIDED_LO] = lo;
            data[DATA_VOIDED_HI] = hi;
            let _ = event.entity.set_data_slots(host, data);
        }
    }
}

#[derive(Default)]
pub struct TrashCans;

#[mod_api::horizon_mod]
impl Hooks for TrashCans {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let item_be = r
            .block_entity_type("item_trash_can")
            .blocks(&["trashcans:item_trash_can"])
            .build();
        let _ = r.block_entity_part(&item_be, ItemTrashCanPart);
        let ik = r.block_key("trashcans:item_trash_can");
        r.block_container(
            &ik,
            ModContainer {
                slots: 1,
                faces: core::array::from_fn(|_| vec![0]),
                inputs: vec![0],
                outputs: vec![],
                menu: Some("trashcans:item_trash_can".to_owned()),
            },
        );

        let liquid_be = r
            .block_entity_type("liquid_trash_can")
            .blocks(&["trashcans:liquid_trash_can"])
            .build();
        let _ = r.block_entity_part(&liquid_be, LiquidTrashCanPart);
        let lk = r.block_key("trashcans:liquid_trash_can");
        let mut tanks = ModFluidTanks::default();
        tanks.tanks = vec![10_000];
        tanks.faces = [vec![0], vec![0], vec![0], vec![0], vec![0], vec![0]];
        tanks.inputs = vec![0];
        tanks.outputs = vec![];
        tanks.filters = vec![vec![]];
        r.block_fluids(&lk, tanks);

        let energy_be = r
            .block_entity_type("energy_trash_can")
            .blocks(&["trashcans:energy_trash_can"])
            .build();
        let _ = r.block_entity_part(&energy_be, EnergyTrashCanPart);
        let ek = r.block_key("trashcans:energy_trash_can");
        r.block_energy(
            &ek,
            ModEnergyBuffer {
                capacity: 100_000,
                max_insert: 100_000,
                max_extract: 0,
                insert_faces: [true; 6],
                extract_faces: [false; 6],
            },
        );
    }

    fn blocks(&self, _cx: &RegistrationContext, event: &mut BlocksEvent<'_>) {
        for path in ["item_trash_can", "liquid_trash_can", "energy_trash_can"] {
            let mut block = Block::new(format!("trashcans:{path}"), "minecraft:iron_block");
            block.properties.hardness = Some(2.5);
            block.properties.explosion_resistance = Some(6.0);
            event.blocks.push(block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_join_void_counter() {
        for val in [0u32, 1, 64, 65_535, 65_536, 123_456, 40_000_000] {
            let (lo, hi) = split_u32(val);
            assert_eq!(join_u32(&[lo, hi]), val);
        }
    }

    #[test]
    fn recognizes_fluid_buckets() {
        assert!(is_fluid_bucket("minecraft:water_bucket"));
        assert!(is_fluid_bucket("minecraft:lava_bucket"));
        assert!(!is_fluid_bucket("minecraft:bucket"));
        assert!(!is_fluid_bucket("minecraft:stone"));
    }
}

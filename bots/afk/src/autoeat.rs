use crate::protocol::packets::SlotItem;
use crate::world_data::{FoodInfo, VersionRegistry};

pub const HOTBAR_SLOTS: u8 = 9;
/// Player container (window 0) index of hotbar slot 0; https://minecraft.wiki/w/Java_Edition_protocol/Inventory#Player_Inventory
const HOTBAR_START: usize = 36;
const OFFHAND_SLOT: usize = 45;
const CONTAINER_SLOTS: usize = 46;
/// The offhand in SetPlayerInventory numbering, which counts the hotbar from 0
const INVENTORY_OFFHAND_SLOT: i32 = 40;
const MAIN_HAND: i32 = 0;
const OFF_HAND: i32 = 1;
const MAX_FOOD: i32 = 20;
const MAX_HEALTH: f32 = 20.0;
/// Ticks to wait after a meal ends before looking for food again (1 second)
const EAT_COOLDOWN_TICKS: u32 = 20;
/// Vanilla eats in 32 ticks, 16 for fast food; 4 more cover network lag
const EAT_TICKS: u32 = 36;
const FAST_EAT_TICKS: u32 = 20;

#[derive(Debug, Clone)]
pub struct AutoEatState {
    pub enabled: bool,
    pub threshold: i32,
    pub health: f32,
    pub food: i32,
    pub held_slot: u8,
    /// Player container (window_id = 0):
    ///   36..=44 = hotbar 0..=8
    ///   45      = offhand
    ///   9..=35  = main inventory
    pub slots: [SlotItem; CONTAINER_SLOTS],
    pub eating: Option<EatingProgress>,
    pub cooldown_ticks: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct EatingProgress {
    /// MAIN_HAND or OFF_HAND
    pub hand: i32,
    pub prev_hotbar_slot: u8,
    pub eat_hotbar_slot: u8,
    pub ticks_remaining: u32,
    pub item_id: i32,
}

impl EatingProgress {
    /// The hotbar slot to switch back to, when eating switched away from it
    fn restore_slot(&self) -> Option<u8> {
        (self.hand == MAIN_HAND && self.prev_hotbar_slot != self.eat_hotbar_slot)
            .then_some(self.prev_hotbar_slot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoEatAction {
    StartEating {
        switch_to_slot: Option<u8>,
        hand: i32,
        item_id: i32,
    },
    /// Release the use-item and restore the previous hotbar slot if it was switched.
    FinishEating { restore_slot: Option<u8> },
}

impl AutoEatState {
    pub fn new(enabled: bool, threshold: i32) -> Self {
        Self {
            enabled,
            threshold,
            health: MAX_HEALTH,
            food: MAX_FOOD,
            held_slot: 0,
            slots: [None; CONTAINER_SLOTS],
            eating: None,
            cooldown_ticks: 0,
        }
    }

    pub fn set_slot(&mut self, slot: usize, item: SlotItem) {
        if slot < self.slots.len() {
            self.slots[slot] = item.filter(|&(_, c)| c > 0);
        }
    }

    /// Update player inventory index from `SetPlayerInventory` packet (1.21.2+, 0..=8 hotbar, 9..=35 main, 40 offhand)
    pub fn set_player_inv_slot(&mut self, inv_slot: i32, item: SlotItem) {
        let container_idx = match inv_slot {
            0..=8 => HOTBAR_START + inv_slot as usize,
            9..=35 => inv_slot as usize,
            INVENTORY_OFFHAND_SLOT => OFFHAND_SLOT,
            _ => return,
        };
        self.set_slot(container_idx, item);
    }

    pub fn is_eating(&self) -> bool {
        self.eating.is_some()
    }

    fn hotbar(&self, slot: u8) -> SlotItem {
        self.slots[HOTBAR_START + slot as usize]
    }

    /// Find best available food in offhand (slot 45) or hotbar (slots 36..=44).
    /// Returns `(hand, hotbar_slot_if_main, item_id, food_info)`.
    pub fn find_best_food(&self, registry: &VersionRegistry) -> Option<(i32, u8, i32, FoodInfo)> {
        let food = |item: SlotItem| {
            let (id, count) = item?;
            Some((id, registry.food_info(id).filter(|_| count > 0)?))
        };
        // The offhand wins ties, since eating from it needs no slot switch
        let mut best =
            food(self.slots[OFFHAND_SLOT]).map(|(id, info)| (OFF_HAND, self.held_slot, id, info));
        for hb in 0..HOTBAR_SLOTS {
            if let Some((id, info)) = food(self.hotbar(hb)) {
                if best.is_none_or(|(_, _, _, cur)| {
                    info.effective_quality_x10 > cur.effective_quality_x10
                }) {
                    best = Some((MAIN_HAND, hb, id, info));
                }
            }
        }
        best
    }

    pub fn tick(&mut self, registry: &VersionRegistry) -> Option<AutoEatAction> {
        if !self.enabled {
            let ep = self.eating.take()?;
            return Some(AutoEatAction::FinishEating {
                restore_slot: ep.restore_slot(),
            });
        }

        if let Some(mut ep) = self.eating {
            let item = if ep.hand == OFF_HAND {
                self.slots[OFFHAND_SLOT]
            } else {
                self.hotbar(ep.eat_hotbar_slot)
            };
            let still_has_food = item.is_some_and(|(id, c)| id == ep.item_id && c > 0);

            if ep.ticks_remaining == 0
                || self.food >= MAX_FOOD
                || self.health <= 0.0
                || !still_has_food
            {
                self.eating = None;
                self.cooldown_ticks = EAT_COOLDOWN_TICKS;
                return Some(AutoEatAction::FinishEating {
                    restore_slot: ep.restore_slot(),
                });
            }

            ep.ticks_remaining -= 1;
            self.eating = Some(ep);
            return None;
        }

        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
            return None;
        }

        if self.health <= 0.0 || self.food > self.threshold || self.food >= MAX_FOOD {
            return None;
        }

        let (hand, hb_slot, item_id, info) = self.find_best_food(registry)?;
        let switch_to_slot = (hand == MAIN_HAND && hb_slot != self.held_slot).then_some(hb_slot);

        self.eating = Some(EatingProgress {
            hand,
            prev_hotbar_slot: self.held_slot,
            eat_hotbar_slot: hb_slot,
            ticks_remaining: if info.fast_eat {
                FAST_EAT_TICKS
            } else {
                EAT_TICKS
            },
            item_id,
        });

        Some(AutoEatAction::StartEating {
            switch_to_slot,
            hand,
            item_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_data::world_data;

    #[test]
    fn test_auto_eat_lifecycle() {
        let reg = world_data().for_protocol(777);
        // Pick any valid food item ID in 26.3
        let food_id = (0..2000i32)
            .find(|&id| reg.food_info(id).is_some_and(|f| !f.fast_eat))
            .expect("should find food item in 26.3");

        let mut ae = AutoEatState::new(true, 16);
        ae.held_slot = 0;
        ae.set_slot(38, Some((food_id, 16))); // hotbar slot 2
        ae.food = 18;
        assert_eq!(ae.tick(reg), None);

        ae.food = 14;
        assert_eq!(
            ae.tick(reg),
            Some(AutoEatAction::StartEating {
                switch_to_slot: Some(2),
                hand: 0,
                item_id: food_id,
            })
        );
        assert!(ae.is_eating());

        for _ in 0..36 {
            assert_eq!(ae.tick(reg), None);
        }
        assert_eq!(
            ae.tick(reg),
            Some(AutoEatAction::FinishEating {
                restore_slot: Some(0),
            })
        );
        assert!(!ae.is_eating());
    }
}

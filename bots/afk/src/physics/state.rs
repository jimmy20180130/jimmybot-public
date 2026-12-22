//! What the movement tick reads from the server and the packet it sends back

/// Player poses matching vanilla `net.minecraft.world.entity.Pose`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pose {
    #[default]
    Standing,
    Crouching,
    Swimming,
    FallFlying,
}

impl Pose {
    pub fn dimensions(self) -> (f64, f64) {
        match self {
            Pose::Standing => (0.6, 1.8),
            Pose::Crouching => (0.6, 1.5),
            Pose::Swimming | Pose::FallFlying => (0.6, 0.6),
        }
    }

    pub fn eye_height(self) -> f64 {
        match self {
            Pose::Standing => 1.62,
            Pose::Crouching => 1.27,
            Pose::Swimming | Pose::FallFlying => 0.4,
        }
    }
}

/// Player abilities synced from `ClientboundPlayerAbilitiesPacket`
#[derive(Debug, Clone, Copy)]
pub struct PlayerAbilities {
    pub flying: bool,
    pub flying_speed: f32,
}

impl Default for PlayerAbilities {
    fn default() -> Self {
        Self {
            flying: false,
            flying_speed: 0.05,
        }
    }
}

/// Active movement-relevant status effects (MobEffect IDs normalized by canonical effect kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum EffectKind {
    Speed = 0,
    Slowness = 1,
    JumpBoost = 2,
    Levitation = 3,
    SlowFalling = 4,
    DolphinsGrace = 5,
}

#[derive(Debug, Clone, Default)]
pub struct EffectMap {
    slots: [Option<u8>; 6],
}

impl EffectMap {
    pub fn insert(&mut self, k: EffectKind, amp: u8) {
        self.slots[k as usize] = Some(amp);
    }
    pub fn remove(&mut self, k: &EffectKind) {
        self.slots[*k as usize] = None;
    }
    pub fn clear(&mut self) {
        self.slots = [None; 6];
    }
    pub fn get(&self, k: &EffectKind) -> Option<&u8> {
        self.slots[*k as usize].as_ref()
    }
    pub fn contains_key(&self, k: &EffectKind) -> bool {
        self.slots[*k as usize].is_some()
    }
}

/// Player attributes synced from `ClientboundUpdateAttributesPacket`
#[derive(Debug, Clone)]
pub struct PlayerAttributes {
    pub movement_speed: f64,
    pub gravity: f64,
    pub step_height: f64,
    pub jump_strength: f64,
    pub water_movement_efficiency: f64,
    pub sneaking_speed: f64,
    pub scale: f64,
}

impl Default for PlayerAttributes {
    fn default() -> Self {
        Self {
            movement_speed: 0.1,
            gravity: 0.08,
            step_height: 0.6,
            jump_strength: 0.42,
            water_movement_efficiency: 0.0,
            sneaking_speed: 0.3,
            scale: 1.0,
        }
    }
}

/// Movement packet emitted by `LocalPlayer.sendPosition()` each tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MovePacket {
    PosRot {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
        horizontal_collision: bool,
    },
    Pos {
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
        horizontal_collision: bool,
    },
    Rot {
        yaw: f32,
        pitch: f32,
        on_ground: bool,
        horizontal_collision: bool,
    },
    StatusOnly {
        on_ground: bool,
        horizontal_collision: bool,
    },
}

/// Player keyboard/control inputs (AFK defaults to all false, extensible for anti-AFK or walking).
#[derive(Debug, Clone, Copy, Default)]
pub struct PlayerInput {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
}

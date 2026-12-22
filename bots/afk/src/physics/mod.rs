pub mod collision;
pub mod fluids;
pub mod math;
mod state;

pub use state::{
    EffectKind, EffectMap, MovePacket, PlayerAbilities, PlayerAttributes, PlayerInput, Pose,
};

use crate::windows_api::strbuf::{floor_f64, sqrt_f32};
use crate::world::World;
use crate::world_data::FluidKind;
use collision::{collide, contains_any_liquid, no_block_collision};
use fluids::check_fluid_and_push;
use math::{mth, Aabb, BlockPos, Vec3, EPSILON};

/// Full 1:1 vanilla Minecraft `LocalPlayer` / `LivingEntity` / `Entity` physics state.
#[derive(Debug, Clone)]
pub struct PlayerPhysics {
    pub pos: Vec3,
    pub old_pos: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,

    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub fall_distance: f64,

    pub was_touching_water: bool,
    pub water_fluid_height: f64,
    pub lava_fluid_height: f64,
    pub is_in_lava: bool,
    pub on_climbable: bool,
    pub stuck_speed_multiplier: Vec3,
    pub no_jump_delay: u32,

    pub pose: Pose,
    pub crouching: bool,
    pub sprinting: bool,
    pub fall_flying: bool,
    pub using_item: bool,
    pub spectator: bool,

    pub abilities: PlayerAbilities,
    pub attributes: PlayerAttributes,
    pub effects: EffectMap,
    pub input: PlayerInput,

    /// Server-side last sent state for exact `LocalPlayer.sendPosition()` parity
    pub last_sent_pos: Vec3,
    pub last_sent_yaw: f32,
    pub last_sent_pitch: f32,
    pub last_sent_on_ground: bool,
    pub position_reminder: u32,

    /// Set to true once the server sends the first `SynchronizePlayerPosition`
    pub position_synced: bool,
    /// Fast lava in Nether dimension (push factor 0.007 vs 0.0023333333333333335)
    pub fast_lava: bool,
}

impl Default for PlayerPhysics {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            old_pos: Vec3::ZERO,
            velocity: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            horizontal_collision: false,
            vertical_collision: false,
            fall_distance: 0.0,
            was_touching_water: false,
            water_fluid_height: 0.0,
            lava_fluid_height: 0.0,
            is_in_lava: false,
            on_climbable: false,
            stuck_speed_multiplier: Vec3::ZERO,
            no_jump_delay: 0,
            pose: Pose::Standing,
            crouching: false,
            sprinting: false,
            fall_flying: false,
            using_item: false,
            spectator: false,
            abilities: PlayerAbilities::default(),
            attributes: PlayerAttributes::default(),
            effects: EffectMap::default(),
            input: PlayerInput::default(),
            last_sent_pos: Vec3::ZERO,
            last_sent_yaw: 0.0,
            last_sent_pitch: 0.0,
            last_sent_on_ground: false,
            position_reminder: 0,
            position_synced: false,
            fast_lava: false,
        }
    }
}

impl PlayerPhysics {
    pub fn bounding_box(&self) -> Aabb {
        self.bounding_box_for(self.pose)
    }

    /// Vanilla clamps the `scale` attribute to 0.0625..=16 before sizing the hitbox
    fn bounding_box_for(&self, pose: Pose) -> Aabb {
        let (w, h) = pose.dimensions();
        let s = self.attributes.scale.clamp(0.0625, 16.0);
        Aabb::from_player(self.pos, w * s, h * s)
    }

    pub fn is_in_water(&self) -> bool {
        self.was_touching_water
    }

    pub fn fluid_jump_threshold(&self) -> f64 {
        if self.pose.eye_height() * self.attributes.scale < 0.4 {
            0.0
        } else {
            0.4
        }
    }

    /// Apply a server `SynchronizePlayerPosition` / `PlayerPosition` teleport.
    ///
    /// `rel_flags` bits follow vanilla `Relative`: 0x01..0x10 mark x, y, z, yaw and pitch as relative; from 1.21.2
    /// (`has_velocity_flags`) 0x20..0x80 do the same for the velocity.
    pub fn apply_server_teleport(
        &mut self,
        pos: Vec3,
        velocity: Vec3,
        yaw: f32,
        pitch: f32,
        rel_flags: u32,
        has_velocity_flags: bool,
    ) {
        let is_rel = |bit: u32| (rel_flags & bit) != 0;
        let (rel_x, rel_y, rel_z) = (is_rel(0x01), is_rel(0x02), is_rel(0x04));

        self.pos = Vec3::new(
            relative(rel_x, self.pos.x, pos.x),
            relative(rel_y, self.pos.y, pos.y),
            relative(rel_z, self.pos.z, pos.z),
        );
        self.old_pos = self.pos;
        self.yaw = relative(is_rel(0x08), self.yaw, yaw);
        self.pitch = relative(is_rel(0x10), self.pitch, pitch);

        if has_velocity_flags {
            // shortcut: the rotate-velocity flag (0x100) is ignored, harmless while the bot never walks; honor it
            // if active walking is added
            let v = self.velocity;
            self.velocity = Vec3::new(
                relative(is_rel(0x20), v.x, velocity.x),
                relative(is_rel(0x40), v.y, velocity.y),
                relative(is_rel(0x80), v.z, velocity.z),
            );
        } else {
            // Pre-1.21.2: absolute axis teleport resets that axis's velocity to 0
            if !rel_x {
                self.velocity.x = 0.0;
            }
            if !rel_y {
                self.velocity.y = 0.0;
            }
            if !rel_z {
                self.velocity.z = 0.0;
            }
        }

        self.fall_distance = 0.0;
        self.stuck_speed_multiplier = Vec3::ZERO;
        self.last_sent_pos = self.pos;
        self.last_sent_yaw = self.yaw;
        self.last_sent_pitch = self.pitch;
        self.position_reminder = 0;
        self.position_synced = true;
    }

    /// Execute one 50ms game tick (`LocalPlayer.tick` -> `aiStep` -> `travel` -> `sendPosition`).
    ///
    /// - When `physics_enabled == true`: runs the exact vanilla Minecraft client physics simulation.
    /// - When `physics_enabled == false`: skips gravity, collisions, and fluid pushing, staying locked
    ///   at the server-assigned coordinates while still sending vanilla heartbeat position packets so
    ///   the server keeps the player alive and synced.
    #[inline(never)]
    pub fn tick(&mut self, world: &World, physics_enabled: bool) -> Option<MovePacket> {
        if !self.position_synced {
            return None;
        }

        if !physics_enabled {
            self.velocity = Vec3::ZERO;
            return self.build_send_position();
        }

        // Wait until the chunk we stand in is loaded, matching vanilla `ClientChunkCache` behavior
        // (`Entity` does not fall through unloaded chunks into the void!)
        if !world.is_chunk_loaded_at(self.pos.x, self.pos.z) {
            return self.build_send_position();
        }

        // Order matches vanilla LocalPlayer.tick -> Entity.baseTick -> aiStep -> travel -> sendPosition.
        self.update_fluids(world);
        self.old_pos = self.pos;
        self.update_climbable(world);

        let (x_accel, z_accel) = self.compute_input_acceleration();
        self.ai_step(world);

        if self.spectator || self.abilities.flying {
            self.travel_flying(world, x_accel, z_accel);
        } else if self.is_in_water() || self.is_in_lava {
            self.travel_in_fluid(world, x_accel, z_accel);
        } else {
            self.travel_in_air(world, x_accel, z_accel);
        }

        self.apply_effects_from_blocks(world);
        self.update_pose(world);
        self.build_send_position()
    }

    fn update_fluids(&mut self, world: &World) {
        let bb = self.bounding_box();
        self.water_fluid_height = 0.0;
        self.lava_fluid_height = 0.0;

        let (in_water, water_h, water_push) =
            check_fluid_and_push(world, bb, self.velocity, FluidKind::Water, 0.014);
        self.water_fluid_height = water_h;
        if in_water {
            self.velocity += water_push;
            self.fall_distance = 0.0;
            self.was_touching_water = true;
        } else {
            self.was_touching_water = false;
        }

        let lava_factor = if self.fast_lava {
            0.007
        } else {
            0.0023333333333333335
        };
        let (in_lava, lava_h, lava_push) =
            check_fluid_and_push(world, bb, self.velocity, FluidKind::Lava, lava_factor);
        self.lava_fluid_height = lava_h;
        self.is_in_lava = in_lava;
        if in_lava {
            self.velocity += lava_push;
        }
    }

    fn update_climbable(&mut self, world: &World) {
        if self.spectator {
            self.on_climbable = false;
            return;
        }
        let feet = BlockPos::from_vec3_floor(self.pos);
        self.on_climbable = world.get_block_entry(feet).is_climbable();
    }

    fn compute_input_acceleration(&mut self) -> (f32, f32) {
        let mut forward = 0.0f32;
        let mut strafe = 0.0f32;
        if self.input.forward {
            forward += 1.0;
        }
        if self.input.backward {
            forward -= 1.0;
        }
        if self.input.left {
            strafe += 1.0;
        }
        if self.input.right {
            strafe -= 1.0;
        }

        // Normalize diagonal input just like vanilla `ClientInput` (1.21.2+) / `KeyboardInput`
        let len = sqrt_f32(strafe * strafe + forward * forward);
        if len > 1.0 {
            strafe /= len;
            forward /= len;
        }

        if strafe != 0.0 || forward != 0.0 {
            strafe *= 0.98;
            forward *= 0.98;
            if self.using_item {
                strafe *= 0.2;
                forward *= 0.2;
            }
            if self.crouching {
                let sneak = self.attributes.sneaking_speed as f32;
                strafe *= sneak;
                forward *= sneak;
            }
        }

        (strafe, forward)
    }

    /// Exact vanilla `LivingEntity.aiStep()` velocity threshold & jumping logic.
    fn ai_step(&mut self, world: &World) {
        if self.no_jump_delay > 0 {
            self.no_jump_delay -= 1;
        }

        // Vanilla 1.21.2+ `Player` horizontal threshold: lengthSq < 9.0E-6 (0.003^2), Y < 0.003
        if self.velocity.horizontal_distance_squared() < 9.0e-6 {
            self.velocity.x = 0.0;
            self.velocity.z = 0.0;
        }
        if self.velocity.y.abs() < 0.003 {
            self.velocity.y = 0.0;
        }

        if self.abilities.flying {
            let mut dy = 0i32;
            if self.input.sneak {
                dy -= 1;
            }
            if self.input.jump {
                dy += 1;
            }
            if dy != 0 {
                self.velocity.y += (dy as f32 * self.abilities.flying_speed * 3.0) as f64;
            }
            return;
        }

        if self.input.sneak && self.is_in_water() {
            self.velocity.y -= 0.04_f32 as f64;
        }

        if self.input.jump {
            let fluid_height = if self.is_in_lava {
                self.lava_fluid_height
            } else if self.is_in_water() {
                self.water_fluid_height
            } else {
                0.0
            };
            let in_water = self.is_in_water() && fluid_height > 0.0;
            let threshold = self.fluid_jump_threshold();

            if !in_water || (self.on_ground && fluid_height <= threshold) {
                if !self.is_in_lava || (self.on_ground && fluid_height <= threshold) {
                    if (self.on_ground || (in_water && fluid_height <= threshold))
                        && self.no_jump_delay == 0
                    {
                        self.jump_from_ground(world);
                        self.no_jump_delay = 10;
                    }
                } else {
                    self.velocity.y += 0.04_f32 as f64;
                }
            } else {
                self.velocity.y += 0.04_f32 as f64;
            }
        } else {
            self.no_jump_delay = 0;
        }
    }

    fn jump_from_ground(&mut self, world: &World) {
        let base_jump = self.attributes.jump_strength as f32 * self.block_jump_factor(world);
        let boost = self
            .effects
            .get(&EffectKind::JumpBoost)
            .map(|&amp| 0.1_f32 * (amp as f32 + 1.0))
            .unwrap_or(0.0);
        let jump_power = base_jump + boost;
        if jump_power <= 1.0e-5 {
            return;
        }

        self.velocity.y = (jump_power as f64).max(self.velocity.y);
        if self.sprinting {
            let rad = self.yaw * 0.017453292_f32;
            self.velocity.x += (-mth::sin(rad) * 0.2_f32) as f64;
            self.velocity.z += (mth::cos(rad) * 0.2_f32) as f64;
        }
    }

    /// Exact vanilla `LivingEntity.getEffectiveGravity()` (respects `generic.gravity` and `SlowFalling`).
    fn effective_gravity(&self) -> f64 {
        let base = self.attributes.gravity;
        if self.velocity.y <= 0.0 && self.effects.contains_key(&EffectKind::SlowFalling) {
            base.min(0.01)
        } else {
            base
        }
    }

    fn effective_movement_speed(&self) -> f32 {
        let mut speed = self.attributes.movement_speed;
        if let Some(&amp) = self.effects.get(&EffectKind::Speed) {
            speed *= 1.0 + 0.2 * (amp as f64 + 1.0);
        }
        if let Some(&amp) = self.effects.get(&EffectKind::Slowness) {
            speed *= (1.0 - 0.15 * (amp as f64 + 1.0)).max(0.0);
        }
        if self.sprinting {
            speed *= 1.3;
        }
        speed as f32
    }

    fn move_relative(&mut self, speed: f32, x_accel: f32, y_accel: f32, z_accel: f32) {
        let input = Vec3::new(x_accel as f64, y_accel as f64, z_accel as f64);
        let len_sq = input.length_squared();
        if len_sq < 1.0e-7 {
            return;
        }
        let scaled = if len_sq > 1.0 {
            input.normalize() * speed as f64
        } else {
            input * speed as f64
        };
        let rad = self.yaw * 0.017453292_f32;
        let sin = mth::sin(rad) as f64;
        let cos = mth::cos(rad) as f64;
        self.velocity.x += scaled.x * cos - scaled.z * sin;
        self.velocity.y += scaled.y;
        self.velocity.z += scaled.z * cos + scaled.x * sin;
    }

    fn block_pos_below_affecting_movement(&self) -> BlockPos {
        BlockPos::new(
            floor_f64(self.pos.x) as i32,
            floor_f64(self.pos.y - 0.500001) as i32,
            floor_f64(self.pos.z) as i32,
        )
    }

    fn block_jump_factor(&self, world: &World) -> f32 {
        let at_pos = world
            .get_block_entry(BlockPos::from_vec3_floor(self.pos))
            .jump_factor();
        if (at_pos - 1.0).abs() > 1e-6 {
            return at_pos;
        }
        world
            .get_block_entry(self.block_pos_below_affecting_movement())
            .jump_factor()
    }

    fn block_speed_factor(&self, world: &World) -> f32 {
        let at_pos = world.get_block_entry(BlockPos::from_vec3_floor(self.pos));
        if at_pos.is_air() || !at_pos.fluid().is_empty() {
            return world
                .get_block_entry(self.block_pos_below_affecting_movement())
                .speed_factor();
        }
        let f = at_pos.speed_factor();
        if (f - 1.0).abs() > 1e-6 {
            f
        } else {
            world
                .get_block_entry(self.block_pos_below_affecting_movement())
                .speed_factor()
        }
    }

    /// Exact vanilla `Player.travel` when `abilities.flying == true`.
    fn travel_flying(&mut self, world: &World, x_accel: f32, z_accel: f32) {
        let prev_vy = self.velocity.y;
        let fly_speed = if self.sprinting {
            self.abilities.flying_speed * 2.0
        } else {
            self.abilities.flying_speed
        };
        self.move_relative(fly_speed, x_accel, 0.0, z_accel);
        if self.spectator {
            self.pos += self.velocity;
        } else {
            self.move_colliding(world, self.velocity);
        }
        self.velocity.x *= 0.91;
        self.velocity.y = prev_vy * 0.6;
        self.velocity.z *= 0.91;
        self.fall_distance = 0.0;
    }

    /// Exact vanilla `LivingEntity.travelInAir` (default ground/air movement).
    fn travel_in_air(&mut self, world: &World, x_accel: f32, z_accel: f32) {
        let gravity = self.effective_gravity();
        let block_below = world.get_block_entry(self.block_pos_below_affecting_movement());
        let block_friction = block_below.friction();
        let inertia = if self.on_ground {
            block_friction * 0.91_f32
        } else {
            0.91_f32
        };

        let friction_speed = if self.on_ground {
            self.effective_movement_speed()
                * (0.21600002_f32 / (block_friction * block_friction * block_friction))
        } else if self.sprinting {
            0.025999999_f32
        } else {
            0.02_f32
        };

        self.move_relative(friction_speed, x_accel, 0.0, z_accel);

        // Climbable clamping (`LivingEntity.handleOnClimbable`)
        if self.on_climbable {
            self.fall_distance = 0.0;
            const CLIMB: f64 = 0.15_f32 as f64;
            self.velocity.x = self.velocity.x.clamp(-CLIMB, CLIMB);
            self.velocity.z = self.velocity.z.clamp(-CLIMB, CLIMB);
            self.velocity.y = self.velocity.y.max(-CLIMB);
            if self.velocity.y < 0.0
                && self.crouching
                && !world
                    .get_block_entry(BlockPos::from_vec3_floor(self.pos))
                    .is_scaffolding()
            {
                self.velocity.y = 0.0;
            }
        }

        self.move_colliding(world, self.velocity);

        if (self.horizontal_collision || self.input.jump)
            && (self.on_climbable
                || world
                    .get_block_entry(BlockPos::from_vec3_floor(self.pos))
                    .is_powder_snow())
        {
            self.velocity.y = 0.2;
        }

        let mut vy = self.velocity.y;
        if let Some(&amp) = self.effects.get(&EffectKind::Levitation) {
            vy += (0.05 * (amp as f64 + 1.0) - vy) * 0.2;
            self.fall_distance = 0.0;
        } else {
            vy -= gravity;
        }

        self.velocity = Vec3::new(
            self.velocity.x * inertia as f64,
            vy * 0.9800000190734863_f64,
            self.velocity.z * inertia as f64,
        );
    }

    /// Exact vanilla `LivingEntity.travelInFluid` (water & lava).
    fn travel_in_fluid(&mut self, world: &World, x_accel: f32, z_accel: f32) {
        let moving_down = self.velocity.y <= 0.0;
        let start_y = self.pos.y;
        let gravity = self.effective_gravity();

        if self.was_touching_water {
            let mut water_drag = if self.sprinting { 0.9_f32 } else { 0.8_f32 };
            let mut speed = 0.02_f32;
            let mut eff = self.attributes.water_movement_efficiency as f32;
            if !self.on_ground {
                eff *= 0.5;
            }
            if eff > 0.0 {
                water_drag += (0.54600006_f32 - water_drag) * eff;
                speed += (self.effective_movement_speed() - speed) * eff;
            }
            if self.effects.contains_key(&EffectKind::DolphinsGrace) {
                water_drag = 0.96_f32;
            }

            self.move_relative(speed, x_accel, 0.0, z_accel);
            self.move_colliding(world, self.velocity);

            let mut vel = self.velocity;
            if self.horizontal_collision && self.on_climbable {
                vel.y = 0.2;
            }
            vel.x *= water_drag as f64;
            vel.y *= 0.8;
            vel.z *= water_drag as f64;
            self.velocity = self.fluid_falling_adjusted(gravity, moving_down, vel);
        } else {
            self.move_relative(0.02_f32, x_accel, 0.0, z_accel);
            self.move_colliding(world, self.velocity);

            if self.lava_fluid_height <= self.fluid_jump_threshold() {
                self.velocity.x *= 0.5;
                self.velocity.y *= 0.8;
                self.velocity.z *= 0.5;
                self.velocity = self.fluid_falling_adjusted(gravity, moving_down, self.velocity);
            } else {
                self.velocity *= 0.5;
            }

            if gravity != 0.0 {
                self.velocity.y -= gravity / 4.0;
            }
        }

        // Jump out of fluid onto ledge (`isFree`)
        if self.horizontal_collision {
            let check_delta = Vec3::new(
                self.velocity.x,
                self.velocity.y + 0.6 - self.pos.y + start_y,
                self.velocity.z,
            );
            let test_box = self.bounding_box().move_by(check_delta);
            if no_block_collision(world, &test_box) && !contains_any_liquid(world, &test_box) {
                self.velocity.y = 0.3;
            }
        }
    }

    fn fluid_falling_adjusted(&self, gravity: f64, moving_down: bool, vel: Vec3) -> Vec3 {
        if gravity != 0.0 && !self.sprinting {
            let new_y = if moving_down
                && (vel.y - 0.005).abs() >= 0.003
                && (vel.y - gravity / 16.0).abs() < 0.003
            {
                -0.003
            } else {
                vel.y - gravity / 16.0
            };
            Vec3::new(vel.x, new_y, vel.z)
        } else {
            vel
        }
    }

    /// Exact vanilla `Entity.move(MoverType.SELF, Vec3)`.
    fn move_colliding(&mut self, world: &World, mut movement: Vec3) {
        if self.stuck_speed_multiplier.length_squared() > 1.0e-7 {
            movement = movement.multiply(
                self.stuck_speed_multiplier.x,
                self.stuck_speed_multiplier.y,
                self.stuck_speed_multiplier.z,
            );
            self.stuck_speed_multiplier = Vec3::ZERO;
            self.velocity = Vec3::ZERO;
        }

        // Edge back-off when crouching on ground
        if !self.abilities.flying && movement.y <= 0.0 && self.crouching && self.on_ground {
            movement = self.maybe_back_off_from_edge(world, movement);
        }

        let bb = self.bounding_box();
        let res = collide(
            movement,
            &bb,
            world,
            self.on_ground,
            self.attributes.step_height,
        );

        let moved_sq = res.length_squared();
        if moved_sq > EPSILON || movement.length_squared() - moved_sq < EPSILON {
            self.pos += res;
        }

        let x_coll = !mth::equal(movement.x, res.x);
        let z_coll = !mth::equal(movement.z, res.z);
        self.horizontal_collision = x_coll || z_coll;

        let y_coll = movement.y != res.y;
        self.vertical_collision = y_coll;
        let new_on_ground = y_coll && movement.y < 0.0;
        self.on_ground = new_on_ground;

        if !self.is_in_water() && res.y < 0.0 {
            self.fall_distance -= res.y as f32 as f64;
        }
        if self.on_ground {
            self.fall_distance = 0.0;
        }

        if self.horizontal_collision {
            if x_coll {
                self.velocity.x = 0.0;
            }
            if z_coll {
                self.velocity.z = 0.0;
            }
        }

        if self.vertical_collision {
            // Vanilla `Block.updateEntityAfterFallOn` (SlimeBlock / BedBlock bounce!)
            let on_pos = BlockPos::new(
                floor_f64(self.pos.x) as i32,
                floor_f64(self.pos.y - 0.2) as i32,
                floor_f64(self.pos.z) as i32,
            );
            let below = world.get_block_entry(on_pos);
            if below.is_slime_block() && !self.crouching && self.velocity.y < 0.0 {
                self.velocity.y = -self.velocity.y;
            } else if below.is_bed() && !self.crouching && self.velocity.y < 0.0 {
                self.velocity.y = -self.velocity.y * 0.66;
            } else {
                self.velocity.y = 0.0;
            }
        }

        // Vanilla `Entity.move`: apply block speed factor (Soul Sand / Honey Block = 0.4)
        let speed_factor = self.block_speed_factor(world) as f64;
        if (speed_factor - 1.0).abs() > 1e-6 {
            self.velocity.x *= speed_factor;
            self.velocity.z *= speed_factor;
        }
    }

    fn maybe_back_off_from_edge(&self, world: &World, mut movement: Vec3) -> Vec3 {
        let step = self.attributes.step_height;
        let can_fall = |dx: f64, dz: f64| -> bool {
            let bb = self.bounding_box();
            let check = Aabb::new(
                bb.min_x + EPSILON + dx,
                bb.min_y - step - EPSILON,
                bb.min_z + EPSILON + dz,
                bb.max_x - EPSILON + dx,
                bb.min_y,
                bb.max_z - EPSILON + dz,
            );
            no_block_collision(world, &check)
        };
        if can_fall(0.0, 0.0) {
            return movement;
        }
        let min_m = 0.05;
        let sx = movement.x.signum() * min_m;
        let sz = movement.z.signum() * min_m;

        while movement.x != 0.0 && can_fall(movement.x, 0.0) {
            if movement.x.abs() <= min_m {
                movement.x = 0.0;
                break;
            }
            movement.x -= sx;
        }
        while movement.z != 0.0 && can_fall(0.0, movement.z) {
            if movement.z.abs() <= min_m {
                movement.z = 0.0;
                break;
            }
            movement.z -= sz;
        }
        while movement.x != 0.0 && movement.z != 0.0 && can_fall(movement.x, movement.z) {
            movement.x = if movement.x.abs() <= min_m {
                0.0
            } else {
                movement.x - sx
            };
            movement.z = if movement.z.abs() <= min_m {
                0.0
            } else {
                movement.z - sz
            };
        }
        movement
    }

    /// Vanilla `Entity.checkInsideBlocks` (Cobweb, Sweet Berry Bush, Powder Snow, Bubble Columns).
    fn apply_effects_from_blocks(&mut self, world: &World) {
        let bb = self.bounding_box().deflate_all(1.0e-5);
        let min_x = floor_f64(bb.min_x) as i32;
        let min_y = floor_f64(bb.min_y) as i32;
        let min_z = floor_f64(bb.min_z) as i32;
        let max_x = floor_f64(bb.max_x) as i32;
        let max_y = floor_f64(bb.max_y) as i32;
        let max_z = floor_f64(bb.max_z) as i32;

        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let pos = BlockPos::new(x, y, z);
                    let entry = world.get_block_entry(pos);
                    if entry.is_air() {
                        continue;
                    }
                    if entry.is_cobweb() {
                        self.fall_distance = 0.0;
                        self.stuck_speed_multiplier = Vec3::new(0.25, 0.05, 0.25);
                    } else if entry.is_sweet_berry_bush() {
                        self.fall_distance = 0.0;
                        self.stuck_speed_multiplier = Vec3::new(0.8, 0.75, 0.8);
                    } else if entry.is_powder_snow() {
                        self.fall_distance = 0.0;
                        self.stuck_speed_multiplier = Vec3::new(0.9, 1.5, 0.9);
                    } else if entry.is_bubble_up() || entry.is_bubble_down() {
                        let above = world.get_block_entry(pos.up(1));
                        let above_empty = above.is_empty_shape() && above.fluid().is_empty();
                        let drag_down = entry.is_bubble_down();
                        if above_empty {
                            self.velocity.y = if drag_down {
                                (-0.9_f64).max(self.velocity.y - 0.03)
                            } else {
                                (1.8_f64).min(self.velocity.y + 0.1)
                            };
                        } else {
                            self.velocity.y = if drag_down {
                                (-0.3_f64).max(self.velocity.y - 0.03)
                            } else {
                                (0.7_f64).min(self.velocity.y + 0.06)
                            };
                            self.fall_distance = 0.0;
                        }
                    }
                }
            }
        }
    }

    fn update_pose(&mut self, world: &World) {
        let can_fit = |pose: Pose| {
            no_block_collision(world, &self.bounding_box_for(pose).deflate_all(EPSILON))
        };

        let desired = if self.input.sneak && !self.abilities.flying {
            Pose::Crouching
        } else if self.fall_flying {
            Pose::FallFlying
        } else {
            Pose::Standing
        };

        let next = if self.spectator || can_fit(desired) {
            desired
        } else if can_fit(Pose::Crouching) {
            Pose::Crouching
        } else {
            Pose::Swimming
        };

        self.pose = next;
        self.crouching = next == Pose::Crouching;
    }

    /// Exact vanilla `LocalPlayer.sendPosition()` packet decision logic!
    fn build_send_position(&mut self) -> Option<MovePacket> {
        let dx = self.pos.x - self.last_sent_pos.x;
        let dy = self.pos.y - self.last_sent_pos.y;
        let dz = self.pos.z - self.last_sent_pos.z;
        let dyaw = (self.yaw - self.last_sent_yaw) as f64;
        let dpitch = (self.pitch - self.last_sent_pitch) as f64;

        self.position_reminder += 1;
        let moved_enough = (dx * dx + dy * dy + dz * dz) > (2.0e-4_f64 * 2.0e-4_f64);
        let send_pos = moved_enough || self.position_reminder >= 20;
        let send_rot = dyaw != 0.0 || dpitch != 0.0;

        let pkt = if send_pos && send_rot {
            Some(MovePacket::PosRot {
                x: self.pos.x,
                y: self.pos.y,
                z: self.pos.z,
                yaw: self.yaw,
                pitch: self.pitch,
                on_ground: self.on_ground,
                horizontal_collision: self.horizontal_collision,
            })
        } else if send_pos {
            Some(MovePacket::Pos {
                x: self.pos.x,
                y: self.pos.y,
                z: self.pos.z,
                on_ground: self.on_ground,
                horizontal_collision: self.horizontal_collision,
            })
        } else if send_rot {
            Some(MovePacket::Rot {
                yaw: self.yaw,
                pitch: self.pitch,
                on_ground: self.on_ground,
                horizontal_collision: self.horizontal_collision,
            })
        } else if self.last_sent_on_ground != self.on_ground {
            Some(MovePacket::StatusOnly {
                on_ground: self.on_ground,
                horizontal_collision: self.horizontal_collision,
            })
        } else {
            None
        };

        if send_pos {
            self.last_sent_pos = self.pos;
            self.position_reminder = 0;
        }
        if send_rot {
            self.last_sent_yaw = self.yaw;
            self.last_sent_pitch = self.pitch;
        }
        self.last_sent_on_ground = self.on_ground;

        pkt
    }
}

/// One axis of a server teleport: `value` is an offset when the axis is relative, else the new value
fn relative<T: core::ops::Add<Output = T>>(is_relative: bool, current: T, value: T) -> T {
    if is_relative {
        current + value
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    fn flat_stone_world(proto: i32, floor_y: i32) -> World {
        let mut w = World::new(proto);
        for x in -4..=4 {
            for z in -4..=4 {
                // State 1 is stone across all 1.20..26.3
                w.set_block_state(BlockPos::new(x, floor_y, z), 1);
            }
        }
        w
    }

    #[test]
    fn test_vanilla_free_fall_exact_math() {
        let mut w = World::new(777);
        // Load chunk (0,0) with all air
        w.set_block_state(BlockPos::new(0, -64, 0), 1);

        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(0.5, 100.0, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );

        // Tick 1: move(0) -> pos stays 100.0, then vy = (0 - 0.08) * 0.9800000190734863
        p.tick(&w, true);
        assert!((p.pos.y - 100.0).abs() < 1e-12);
        let expected_v1 = -0.08_f64 * 0.9800000190734863_f64;
        assert!((p.velocity.y - expected_v1).abs() < 1e-12);

        // Tick 2: pos moves by v1, then vy = (v1 - 0.08) * 0.9800000190734863
        p.tick(&w, true);
        assert!((p.pos.y - (100.0 + expected_v1)).abs() < 1e-12);
        let expected_v2 = (expected_v1 - 0.08_f64) * 0.9800000190734863_f64;
        assert!((p.velocity.y - expected_v2).abs() < 1e-12);

        // After 500 ticks approaches vanilla terminal velocity (-3.92)
        for _ in 0..500 {
            p.pos.y = 100.0; // keep in air
            p.tick(&w, true);
        }
        assert!((p.velocity.y - (-3.92)).abs() < 1e-3, "vy={}", p.velocity.y);
    }

    #[test]
    fn test_land_on_solid_floor_and_stay_grounded() {
        let w = flat_stone_world(777, 63);
        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(0.5, 66.0, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );

        for _ in 0..40 {
            p.tick(&w, true);
        }
        assert!((p.pos.y - 64.0).abs() < 1e-9, "pos.y={}", p.pos.y);
        assert!(p.on_ground);
        assert!(p.vertical_collision);
    }

    #[test]
    fn test_physics_disabled_locks_position_and_sends_heartbeat() {
        let mut w = World::new(777);
        w.set_block_state(BlockPos::new(0, -64, 0), 1);

        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(10.5, 120.0, -5.5),
            Vec3::new(0.0, 0.0, 0.0),
            45.0,
            10.0,
            0,
            true,
        );

        let mut pos_packets = 0;
        for _ in 0..60 {
            if let Some(MovePacket::Pos { y, .. }) = p.tick(&w, false) {
                assert_eq!(y, 120.0);
                pos_packets += 1;
            }
        }
        assert_eq!(p.pos, Vec3::new(10.5, 120.0, -5.5));
        assert_eq!(p.velocity, Vec3::ZERO);
        // 60 ticks / 20 tick position reminder = 3 Pos packets
        assert_eq!(pos_packets, 3);
    }

    #[test]
    fn test_step_up_half_slab() {
        // Find a bottom oak_slab state in 26.3 (non-full cube with max_y == 0.5)
        let reg = crate::world_data::world_data().for_protocol(777);
        let slab_state = (1..reg.total_block_states() as u32)
            .find(|&sid| {
                let e = reg.block_entry(sid);
                let boxes = reg.shape_boxes(e.shape_id);
                boxes.len() == 1
                    && (boxes[0][1] - 0.0).abs() < 1e-6
                    && (boxes[0][4] - 0.5).abs() < 1e-6
                    && (boxes[0][0] - 0.0).abs() < 1e-6
                    && (boxes[0][3] - 1.0).abs() < 1e-6
            })
            .expect("should find a 0.5-height slab in 26.3");

        let mut w = flat_stone_world(777, 63);
        w.set_block_state(BlockPos::new(1, 64, 0), slab_state);

        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(0.5, 64.0, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            -90.0,
            0.0,
            0,
            true,
        );
        p.on_ground = true;
        // Walk toward +X (yaw = -90 faces +X in Minecraft)
        p.input.forward = true;
        for _ in 0..12 {
            p.tick(&w, true);
        }
        assert!(
            p.pos.x > 1.0 && (p.pos.y - 64.5).abs() < 1e-6,
            "expected step-up onto slab: pos={:?}",
            p.pos
        );
    }

    #[test]
    fn test_ice_vs_stone_knockback_friction() {
        let reg = crate::world_data::world_data().for_protocol(777);
        let ice_state = (1..reg.total_block_states() as u32)
            .find(|&sid| {
                reg.block_entry(sid).is_ice()
                    && (reg.block_entry(sid).friction() - 0.98).abs() < 1e-4
            })
            .expect("should find ice block");

        let w_stone = flat_stone_world(777, 63);
        let mut w_ice = World::new(777);
        for x in -4..=4 {
            for z in -4..=4 {
                w_ice.set_block_state(BlockPos::new(x, 63, z), ice_state);
            }
        }

        let mut p_stone = PlayerPhysics::default();
        p_stone.apply_server_teleport(
            Vec3::new(0.5, 64.0, 0.5),
            Vec3::new(0.5, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        p_stone.on_ground = true;

        let mut p_ice = PlayerPhysics::default();
        p_ice.apply_server_teleport(
            Vec3::new(0.5, 64.0, 0.5),
            Vec3::new(0.5, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        p_ice.on_ground = true;

        for _ in 0..10 {
            p_stone.tick(&w_stone, true);
            p_ice.tick(&w_ice, true);
        }

        assert!(
            p_ice.pos.x > p_stone.pos.x + 1.0,
            "ice slide ({}) should be much farther than stone ({})",
            p_ice.pos.x,
            p_stone.pos.x
        );
    }

    #[test]
    fn test_slow_falling_and_slime_bounce() {
        let reg = crate::world_data::world_data().for_protocol(777);
        let slime_state = (1..reg.total_block_states() as u32)
            .find(|&sid| reg.block_entry(sid).is_slime_block())
            .expect("should find slime block");

        // Slow falling gravity = 0.01 instead of 0.08
        let mut w = World::new(777);
        w.set_block_state(BlockPos::new(0, -64, 0), 1);
        let mut p_sf = PlayerPhysics::default();
        p_sf.apply_server_teleport(
            Vec3::new(0.5, 100.0, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        p_sf.effects.insert(EffectKind::SlowFalling, 0);
        p_sf.tick(&w, true);
        let expected_sf = -0.01_f64 * 0.9800000190734863_f64;
        assert!((p_sf.velocity.y - expected_sf).abs() < 1e-12);

        // Slime bounce
        let mut w_slime = World::new(777);
        w_slime.set_block_state(BlockPos::new(0, 63, 0), slime_state);
        let mut p_slime = PlayerPhysics::default();
        p_slime.apply_server_teleport(
            Vec3::new(0.5, 64.2, 0.5),
            Vec3::new(0.0, -0.8, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        p_slime.tick(&w_slime, true);
        assert!(
            p_slime.velocity.y > 0.5,
            "expected upward bounce off slime, got vy={}",
            p_slime.velocity.y
        );
    }

    #[test]
    fn test_water_slows_fall_and_resets_fall_distance() {
        let reg = crate::world_data::world_data().for_protocol(777);
        let water_state = (1..reg.total_block_states() as u32)
            .find(|&sid| {
                let fl = reg.block_entry(sid).fluid();
                fl.kind == FluidKind::Water && fl.amount == 8 && !fl.falling
            })
            .expect("should find water source");

        let mut w = World::new(777);
        for y in 60..=66 {
            w.set_block_state(BlockPos::new(0, y, 0), water_state);
        }

        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(0.5, 65.0, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        p.fall_distance = 12.0;
        p.tick(&w, true);
        assert!(p.is_in_water());
        assert_eq!(p.fall_distance, 0.0);
        assert!(
            p.velocity.y > -0.9,
            "water drag should slow fall: {}",
            p.velocity.y
        );
    }

    #[test]
    fn test_flowing_water_pushes_player_downstream_26_2() {
        let reg = crate::world_data::world_data().for_protocol(776);
        let mut water_by_amount = [0u32; 9];
        for sid in 1..reg.total_block_states() as u32 {
            let fl = reg.block_entry(sid).fluid();
            if fl.kind == FluidKind::Water
                && !fl.falling
                && (1..=8).contains(&fl.amount)
                && water_by_amount[fl.amount as usize] == 0
            {
                water_by_amount[fl.amount as usize] = sid;
            }
        }
        for (amt, &sid) in water_by_amount.iter().enumerate().skip(1) {
            assert_ne!(sid, 0, "missing water state for amount={amt}");
        }

        let mut w = flat_stone_world(776, 63);
        // Flowing water channel along +X: x=0 source (amount 8), x=1..4 decreasing (7, 6, 5, 4)
        w.set_block_state(BlockPos::new(0, 64, 0), water_by_amount[8]);
        w.set_block_state(BlockPos::new(1, 64, 0), water_by_amount[7]);
        w.set_block_state(BlockPos::new(2, 64, 0), water_by_amount[6]);
        w.set_block_state(BlockPos::new(3, 64, 0), water_by_amount[5]);
        w.set_block_state(BlockPos::new(4, 64, 0), water_by_amount[4]);

        let mut p = PlayerPhysics::default();
        p.apply_server_teleport(
            Vec3::new(1.5, 64.0, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            0,
            true,
        );
        for _ in 0..40 {
            p.tick(&w, true);
        }
        assert!(p.is_in_water());
        assert!(
            p.pos.x > 2.5,
            "flowing water should push player along +X, got x={}",
            p.pos.x
        );
    }

    use proptest::prelude::*;

    const FLOOR_Y: i32 = 59;

    fn block_box(&(x, y, z): &(i32, i32, i32)) -> Aabb {
        let (x, y, z) = (x as f64, y as f64, z as f64);
        Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0)
    }

    fn arb_input() -> impl Strategy<Value = PlayerInput> {
        any::<[bool; 6]>().prop_map(
            |[forward, backward, left, right, jump, sneak]| PlayerInput {
                forward,
                backward,
                left,
                right,
                jump,
                sneak,
            },
        )
    }

    proptest! {
        #[test]
        fn prop_player_never_ends_a_tick_inside_a_block(
            blocks in prop::collection::vec((-2i32..=2, FLOOR_Y + 1..=FLOOR_Y + 7, -2i32..=2), 0..30),
            start in (-1.5f64..1.5, (FLOOR_Y + 1) as f64..(FLOOR_Y + 7) as f64, -1.5f64..1.5),
            velocity in (-3.0f64..3.0, -3.0f64..3.0, -3.0f64..3.0),
            yaw in 0.0f32..360.0,
            input in arb_input(),
        ) {
            let start = Vec3::new(start.0, start.1, start.2);
            let start_box = Aabb::from_player(start, 0.6, 1.8);
            let mut world = flat_stone_world(777, FLOOR_Y);
            let mut solid: Vec<(i32, i32, i32)> = (-4..=4)
                .flat_map(|x| (-4..=4).map(move |z| (x, FLOOR_Y, z)))
                .collect();
            for b in blocks.into_iter().filter(|b| !block_box(b).intersects(&start_box)) {
                world.set_block_state(BlockPos::new(b.0, b.1, b.2), 1);
                solid.push(b);
            }

            let mut p = PlayerPhysics::default();
            p.input = input;
            p.apply_server_teleport(start, Vec3::new(velocity.0, velocity.1, velocity.2), yaw, 0.0, 0, true);
            for tick in 0..40 {
                p.tick(&world, true);
                prop_assert!(p.pos.x.is_finite() && p.pos.y.is_finite() && p.pos.z.is_finite(), "tick {tick}: pos {:?}", p.pos);
                prop_assert!(p.velocity.x.is_finite() && p.velocity.y.is_finite() && p.velocity.z.is_finite(), "tick {tick}: velocity {:?}", p.velocity);
                // Collision stops the box exactly on a face, so a margin far under one step keeps touching faces legal
                let body = p.bounding_box().deflate_all(1e-6);
                for b in &solid {
                    prop_assert!(!body.intersects(&block_box(b)), "tick {tick}: {:?} inside block {:?}", p.pos, b);
                }
            }
        }
    }
}

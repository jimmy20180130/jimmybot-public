use alloc::vec::Vec;

use super::math::{Aabb, BlockPos, Vec3, EPSILON};
use crate::windows_api::strbuf::{ceil_f64, floor_f64};
use crate::world::World;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// Collect all block collision AABBs intersecting `query_box` in `world`,
/// matching vanilla `BlockCollisions.computeNext` (including the 1-block border around `query_box`
/// for fences/walls with height 1.5 and skipping corner iterations).
pub fn collect_block_collisions(world: &World, query_box: &Aabb) -> Vec<Aabb> {
    let min_x = floor_f64(query_box.min_x - EPSILON) as i32 - 1;
    let min_y = floor_f64(query_box.min_y - EPSILON) as i32 - 1;
    let min_z = floor_f64(query_box.min_z - EPSILON) as i32 - 1;
    let max_x = floor_f64(query_box.max_x + EPSILON) as i32 + 1;
    let max_y = floor_f64(query_box.max_y + EPSILON) as i32 + 1;
    let max_z = floor_f64(query_box.max_z + EPSILON) as i32 + 1;

    let mut out = Vec::with_capacity(16);

    for x in min_x..=max_x {
        let on_x_edge = x == min_x || x == max_x;
        for y in min_y..=max_y {
            let on_y_edge = y == min_y || y == max_y;
            for z in min_z..=max_z {
                let on_z_edge = z == min_z || z == max_z;
                // Vanilla Cursor3d skips Corner (all 3 coordinates on boundary)
                let edges =
                    usize::from(on_x_edge) + usize::from(on_y_edge) + usize::from(on_z_edge);
                if edges == 3 {
                    continue;
                }

                let state_id = world.get_block_state(BlockPos::new(x, y, z));
                if state_id == 0 {
                    continue;
                }
                let entry = world.registry().block_entry(state_id);
                if entry.is_air() || entry.is_empty_shape() {
                    continue;
                }

                let fx = x as f64;
                let fy = y as f64;
                let fz = z as f64;

                if entry.is_full_cube() {
                    let b = Aabb::new(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0);
                    if b.intersects(query_box) {
                        out.push(b);
                    }
                    continue;
                }

                for box_coords in world.registry().shape_boxes(entry.shape_id) {
                    let b = Aabb::new(
                        fx + box_coords[0],
                        fy + box_coords[1],
                        fz + box_coords[2],
                        fx + box_coords[3],
                        fy + box_coords[4],
                        fz + box_coords[5],
                    );
                    if b.intersects(query_box) {
                        out.push(b);
                    }
                }
            }
        }
    }

    out
}

/// Exact vanilla `VoxelShape.collide` for an AABB moving along `axis` by `desired_offset`
/// against a slice of world-space collision AABBs.
pub fn collide_axis(axis: Axis, entity_box: &Aabb, boxes: &[Aabb], mut offset: f64) -> f64 {
    if offset.abs() < EPSILON {
        return 0.0;
    }

    for b in boxes {
        match axis {
            Axis::Y => {
                if entity_box.max_x > b.min_x + EPSILON
                    && entity_box.min_x < b.max_x - EPSILON
                    && entity_box.max_z > b.min_z + EPSILON
                    && entity_box.min_z < b.max_z - EPSILON
                {
                    if offset > 0.0 && entity_box.max_y <= b.min_y + EPSILON {
                        let d = b.min_y - entity_box.max_y;
                        if d < offset {
                            offset = d;
                        }
                    } else if offset < 0.0 && entity_box.min_y >= b.max_y - EPSILON {
                        let d = b.max_y - entity_box.min_y;
                        if d > offset {
                            offset = d;
                        }
                    }
                }
            }
            Axis::X => {
                if entity_box.max_y > b.min_y + EPSILON
                    && entity_box.min_y < b.max_y - EPSILON
                    && entity_box.max_z > b.min_z + EPSILON
                    && entity_box.min_z < b.max_z - EPSILON
                {
                    if offset > 0.0 && entity_box.max_x <= b.min_x + EPSILON {
                        let d = b.min_x - entity_box.max_x;
                        if d < offset {
                            offset = d;
                        }
                    } else if offset < 0.0 && entity_box.min_x >= b.max_x - EPSILON {
                        let d = b.max_x - entity_box.min_x;
                        if d > offset {
                            offset = d;
                        }
                    }
                }
            }
            Axis::Z => {
                if entity_box.max_x > b.min_x + EPSILON
                    && entity_box.min_x < b.max_x - EPSILON
                    && entity_box.max_y > b.min_y + EPSILON
                    && entity_box.min_y < b.max_y - EPSILON
                {
                    if offset > 0.0 && entity_box.max_z <= b.min_z + EPSILON {
                        let d = b.min_z - entity_box.max_z;
                        if d < offset {
                            offset = d;
                        }
                    } else if offset < 0.0 && entity_box.min_z >= b.max_z - EPSILON {
                        let d = b.max_z - entity_box.min_z;
                        if d > offset {
                            offset = d;
                        }
                    }
                }
            }
        }
    }

    offset
}

/// Vanilla `Entity.collideWithShapes` (Y first, then larger horizontal axis first, then smaller).
pub fn collide_with_boxes(mut movement: Vec3, mut entity_box: Aabb, boxes: &[Aabb]) -> Vec3 {
    if boxes.is_empty() {
        return movement;
    }

    if movement.y != 0.0 {
        movement.y = collide_axis(Axis::Y, &entity_box, boxes, movement.y);
        if movement.y != 0.0 {
            entity_box = entity_box.move_by(Vec3::new(0.0, movement.y, 0.0));
        }
    }

    let more_z = movement.x.abs() < movement.z.abs();

    if more_z && movement.z != 0.0 {
        movement.z = collide_axis(Axis::Z, &entity_box, boxes, movement.z);
        if movement.z != 0.0 {
            entity_box = entity_box.move_by(Vec3::new(0.0, 0.0, movement.z));
        }
    }

    if movement.x != 0.0 {
        movement.x = collide_axis(Axis::X, &entity_box, boxes, movement.x);
        if movement.x != 0.0 {
            entity_box = entity_box.move_by(Vec3::new(movement.x, 0.0, 0.0));
        }
    }

    if !more_z && movement.z != 0.0 {
        movement.z = collide_axis(Axis::Z, &entity_box, boxes, movement.z);
    }

    movement
}

pub fn collide_bounding_box(movement: Vec3, entity_box: &Aabb, world: &World) -> Vec3 {
    let query_box = entity_box.expand_towards(movement);
    let boxes = collect_block_collisions(world, &query_box);
    collide_with_boxes(movement, *entity_box, &boxes)
}

/// Exact vanilla `Entity.collide(Vec3)` including `maxUpStep` (step height, default 0.6).
pub fn collide(
    movement: Vec3,
    entity_box: &Aabb,
    world: &World,
    was_on_ground: bool,
    max_up_step: f64,
) -> Vec3 {
    let collided_delta = if movement.length_squared() == 0.0 {
        movement
    } else {
        collide_bounding_box(movement, entity_box, world)
    };

    let x_collision = movement.x != collided_delta.x;
    let y_collision = movement.y != collided_delta.y;
    let z_collision = movement.z != collided_delta.z;

    let on_ground = was_on_ground || (y_collision && movement.y < 0.0);

    if max_up_step > 0.0 && on_ground && (x_collision || z_collision) {
        let mut step_to_delta = collide_bounding_box(
            Vec3::new(movement.x, max_up_step, movement.z),
            entity_box,
            world,
        );
        let directly_up_delta = collide_bounding_box(
            Vec3::new(0.0, max_up_step, 0.0),
            &entity_box.expand_towards(Vec3::new(movement.x, 0.0, movement.z)),
            world,
        );
        if directly_up_delta.y < max_up_step {
            let target_movement = collide_bounding_box(
                Vec3::new(movement.x, 0.0, movement.z),
                &entity_box.move_by(directly_up_delta),
                world,
            ) + directly_up_delta;
            if target_movement.horizontal_distance_squared()
                > step_to_delta.horizontal_distance_squared()
            {
                step_to_delta = target_movement;
            }
        }

        if step_to_delta.horizontal_distance_squared()
            > collided_delta.horizontal_distance_squared()
        {
            let drop_back = collide_bounding_box(
                Vec3::new(0.0, -step_to_delta.y + movement.y, 0.0),
                &entity_box.move_by(step_to_delta),
                world,
            );
            return step_to_delta + drop_back;
        }
    }

    collided_delta
}

pub fn no_block_collision(world: &World, aabb: &Aabb) -> bool {
    collect_block_collisions(world, aabb).is_empty()
}

pub fn contains_any_liquid(world: &World, aabb: &Aabb) -> bool {
    let min_x = floor_f64(aabb.min_x) as i32;
    let min_y = floor_f64(aabb.min_y) as i32;
    let min_z = floor_f64(aabb.min_z) as i32;
    let max_x = ceil_f64(aabb.max_x) as i32;
    let max_y = ceil_f64(aabb.max_y) as i32;
    let max_z = ceil_f64(aabb.max_z) as i32;

    for x in min_x..max_x {
        for y in min_y..max_y {
            for z in min_z..max_z {
                if !world.get_fluid_state(BlockPos::new(x, y, z)).is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

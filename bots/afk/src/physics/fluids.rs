use super::math::{Aabb, BlockPos, Vec3};
use crate::windows_api::strbuf::{ceil_f64, floor_f64};
use crate::world::World;
use crate::world_data::{FluidInfo, FluidKind};

const HORIZONTAL_DIRS: [(i32, i32); 4] = [
    (0, -1), // North
    (0, 1),  // South
    (-1, 0), // West
    (1, 0),  // East
];

/// Exact vanilla `Entity.updateFluidHeightAndDoFluidPushing`.
/// Returns `(touching_fluid, max_fluid_height_in_aabb, push_velocity_delta)`.
pub fn check_fluid_and_push(
    world: &World,
    bounding_box: Aabb,
    current_velocity: Vec3,
    target_fluid: FluidKind,
    fluid_push_factor: f64,
) -> (bool, f64, Vec3) {
    let box_shrunk = bounding_box.deflate_all(0.001);

    let min_x = floor_f64(box_shrunk.min_x) as i32;
    let min_y = floor_f64(box_shrunk.min_y) as i32;
    let min_z = floor_f64(box_shrunk.min_z) as i32;
    let max_x = ceil_f64(box_shrunk.max_x) as i32;
    let max_y = ceil_f64(box_shrunk.max_y) as i32;
    let max_z = ceil_f64(box_shrunk.max_z) as i32;

    let mut max_height = 0.0f64;
    let mut touching = false;
    let mut flow_sum = Vec3::ZERO;
    let mut fluid_count = 0i32;

    for x in min_x..max_x {
        for y in min_y..max_y {
            for z in min_z..max_z {
                let pos = BlockPos::new(x, y, z);
                let fluid = world.get_fluid_state(pos);
                if fluid.kind != target_fluid {
                    continue;
                }
                let fluid_height = get_fluid_height(world, pos, fluid);
                let fluid_top_y = y as f64 + fluid_height as f64;
                if fluid_top_y < box_shrunk.min_y {
                    continue;
                }
                touching = true;
                max_height = max_height.max(fluid_top_y - box_shrunk.min_y);

                let mut flow = get_fluid_flow(world, pos, fluid);
                if max_height < 0.4 {
                    flow *= max_height;
                }
                flow_sum += flow;
                fluid_count += 1;
            }
        }
    }

    let mut delta = Vec3::ZERO;
    if flow_sum.length() > 0.0 && fluid_count > 0 {
        let mut push = flow_sum * (1.0 / fluid_count as f64);
        push *= fluid_push_factor;

        const MIN_PUSH: f64 = 0.003;
        const MIN_PUSH_LEN: f64 = MIN_PUSH * 1.5;

        if current_velocity.x.abs() < MIN_PUSH
            && current_velocity.z.abs() < MIN_PUSH
            && push.length() < MIN_PUSH_LEN
        {
            push = push.normalize() * MIN_PUSH_LEN;
        }
        delta = push;
    }

    (touching, max_height, delta)
}

/// Vanilla `FluidState.getHeight(BlockGetter, BlockPos)`:
/// If the block directly above has the same fluid kind, height is 1.0; otherwise `own_height()`.
pub fn get_fluid_height(world: &World, pos: BlockPos, fluid: FluidInfo) -> f32 {
    if fluid.is_empty() {
        return 0.0;
    }
    let above = world.get_fluid_state(pos.up(1));
    if above.kind == fluid.kind {
        1.0
    } else {
        fluid.own_height()
    }
}

/// Exact vanilla `FlowingFluid.getFlow(BlockGetter, BlockPos, FluidState)`.
pub fn get_fluid_flow(world: &World, pos: BlockPos, fluid: FluidInfo) -> Vec3 {
    let mut x_flow = 0.0f64;
    let mut z_flow = 0.0f64;
    let cur_height = fluid.own_height();

    for (dx, dz) in HORIZONTAL_DIRS {
        let adj_pos = pos.offset(dx, 0, dz);
        let adj_entry = world.get_block_entry(adj_pos);
        let adj_fluid = adj_entry.fluid();

        if !fluid.affects_flow(adj_fluid) {
            continue;
        }

        let mut adj_height = adj_fluid.own_height();
        let mut diff = 0.0f32;

        if adj_height == 0.0 {
            if !adj_entry.blocks_motion() {
                let below_fluid = world.get_fluid_state(adj_pos.down(1));
                if fluid.affects_flow(below_fluid) {
                    adj_height = below_fluid.own_height();
                    if adj_height > 0.0 {
                        diff = cur_height - (adj_height - 0.8888889_f32);
                    }
                }
            }
        } else if adj_height > 0.0 {
            diff = cur_height - adj_height;
        }

        if diff != 0.0 {
            x_flow += (dx as f32 * diff) as f64;
            z_flow += (dz as f32 * diff) as f64;
        }
    }

    let mut flow = Vec3::new(x_flow, 0.0, z_flow);
    if fluid.falling {
        for (dx, dz) in HORIZONTAL_DIRS {
            let adj_pos = pos.offset(dx, 0, dz);
            if is_solid_face(world, adj_pos, fluid) || is_solid_face(world, adj_pos.up(1), fluid) {
                flow = flow.normalize() + Vec3::new(0.0, -6.0, 0.0);
                break;
            }
        }
    }

    flow.normalize()
}

fn is_solid_face(world: &World, pos: BlockPos, fluid: FluidInfo) -> bool {
    let entry = world.get_block_entry(pos);
    if entry.fluid().kind == fluid.kind {
        return false;
    }
    if entry.is_ice() {
        return false;
    }
    entry.is_full_cube()
}

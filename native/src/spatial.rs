use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::model::{DevicePlacement, LedComponent, Transform};

pub type Vec3 = [f64; 3];

fn rotate_x([x, y, z]: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [x, y * c - z * s, y * s + z * c]
}
fn rotate_y([x, y, z]: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [x * c + z * s, y, -x * s + z * c]
}
fn rotate_z([x, y, z]: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    [x * c - y * s, x * s + y * c, z]
}
fn translate(point: Vec3, offset: Vec3) -> Vec3 {
    [
        point[0] + offset[0],
        point[1] + offset[1],
        point[2] + offset[2],
    ]
}

pub fn transformed_points(
    points: &[[f64; 2]],
    width: f64,
    height: f64,
    transform: &Transform,
) -> Vec<[f64; 2]> {
    let center_x = (width - 1.0) / 2.0;
    let center_y = (height - 1.0) / 2.0;
    let (s, c) = (transform.rotation as f64).to_radians().sin_cos();
    points
        .iter()
        .map(|[raw_x, raw_y]| {
            let x = (if transform.flipped {
                width - 1.0 - raw_x
            } else {
                *raw_x
            } - center_x)
                * transform.scale.x;
            let y = (if transform.flipped_v {
                height - 1.0 - raw_y
            } else {
                *raw_y
            } - center_y)
                * transform.scale.y;
            [transform.x + x * c - y * s, transform.y + x * s + y * c]
        })
        .collect()
}

pub fn led_world_positions(component: &LedComponent) -> Vec<[f64; 2]> {
    transformed_points(
        &component.led_coordinates,
        component.width as f64,
        component.height as f64,
        &component.transform,
    )
}
pub fn device_world_positions(
    device: &DevicePlacement,
    points: &[[i32; 2]],
    width: f64,
    height: f64,
) -> Vec<[f64; 2]> {
    let converted: Vec<[f64; 2]> = points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    transformed_points(&converted, width, height, &device.transform)
}

fn fan_points(component: &LedComponent) -> Vec<Vec3> {
    let label = component.label.to_ascii_lowercase();
    let (width, height, position, face_rotation, face_flip_y, mount_x, mount_y) =
        if label == "zb-360" && component.transform.y < 100.0 {
            (3.62, 1.23, [0.0, 1.69, 0.08], PI, false, FRAC_PI_2, 0.0)
        } else if label == "zb-360" {
            (3.62, 1.23, [0.0, -1.03, 0.2], PI, true, -FRAC_PI_2, 0.0)
        } else if label == "zb-240" {
            (1.23, 2.42, [1.67, 0.35, -0.32], 0.0, true, 0.0, 0.0)
        } else {
            (
                1.2,
                1.2,
                [-1.98, 0.52, -0.36],
                PI * 1.5,
                true,
                0.0,
                FRAC_PI_2,
            )
        };
    let cx = (component.width as f64 - 1.0) / 2.0;
    let cy = (component.height as f64 - 1.0) / 2.0;
    let (s, c) = (component.transform.rotation as f64).to_radians().sin_cos();
    let normalized: Vec<[f64; 2]> = component
        .led_coordinates
        .iter()
        .map(|[raw_x, raw_y]| {
            let x = (if component.transform.flipped {
                component.width as f64 - 1.0 - raw_x
            } else {
                *raw_x
            }) - cx;
            let y = (if component.transform.flipped_v {
                component.height as f64 - 1.0 - raw_y
            } else {
                *raw_y
            }) - cy;
            [x * c - y * s, x * s + y * c]
        })
        .collect();
    let min_x = normalized
        .iter()
        .map(|p| p[0])
        .fold(f64::INFINITY, f64::min);
    let max_x = normalized
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = normalized
        .iter()
        .map(|p| p[1])
        .fold(f64::INFINITY, f64::min);
    let max_y = normalized
        .iter()
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max);
    normalized
        .into_iter()
        .map(|[raw_x, raw_y]| {
            let x = ((raw_x - min_x) / (max_x - min_x).max(0.001) - 0.5) * (width - 0.13);
            let y = (0.5 - (raw_y - min_y) / (max_y - min_y).max(0.001)) * (height - 0.13);
            let mut point = [x, if face_flip_y { -y } else { y }, 0.232];
            point = rotate_z(point, face_rotation);
            point = rotate_x(point, mount_x);
            point = rotate_y(point, mount_y);
            translate(point, position)
        })
        .collect()
}

fn nf2_points(component: &LedComponent) -> Vec<Vec3> {
    (0..component.led_count)
        .map(|index| {
            let slot = (index + component.led_count - 1) % component.led_count;
            let top_angle = -FRAC_PI_2 + slot as f64 / component.led_count as f64 * TAU;
            let bottom_angle = FRAC_PI_2 - slot as f64 / component.led_count as f64 * TAU;
            let top = [top_angle.cos() * 0.245, 0.36 + top_angle.sin() * 0.245];
            let bottom = [
                bottom_angle.cos() * 0.245,
                -0.36 + bottom_angle.sin() * 0.245,
            ];
            [
                0.57 + (top[0] + bottom[0]) / 2.0,
                0.44 + (top[1] + bottom[1]) / 2.0,
                -0.125,
            ]
        })
        .collect()
}

fn strip_slot(component: &LedComponent) -> (Vec3, Vec3, usize, bool) {
    let (x, y) = (component.transform.x, component.transform.y);
    if y < 30.0 && x < 100.0 {
        ([0.0, 2.105, 1.19], [4.16, 0.035, 0.035], 2, true)
    } else if y < 30.0 {
        ([2.395, 2.105, 0.0], [0.035, 0.035, 1.88], 0, false)
    } else if y < 80.0 && x < 42.0 {
        ([-0.95, 1.08, -0.43], [0.17, 0.06, 0.035], 2, true)
    } else if y < 80.0 {
        ([-0.68, 1.08, -0.43], [0.17, 0.06, 0.035], 2, true)
    } else if y < 130.0 {
        ([0.92, 0.25, -0.43], [0.055, 0.62, 0.035], 2, false)
    } else if x < 100.0 {
        ([-0.72, -1.235, 1.19], [2.75, 0.035, 0.035], 2, false)
    } else {
        ([2.395, -1.235, 0.0], [0.035, 0.035, 1.84], 0, false)
    }
}
fn strip_points(component: &LedComponent) -> Vec<Vec3> {
    let (position, size, normal, physical_reverse) = strip_slot(component);
    let axis = (0..3)
        .max_by(|a, b| size[*a].partial_cmp(&size[*b]).unwrap())
        .unwrap();
    let layout_reverse = if axis == 1 {
        component.transform.flipped_v
    } else {
        component.transform.flipped
    };
    let reverse = layout_reverse != physical_reverse;
    (0..component.led_count)
        .map(|index| {
            let raw = (index as f64 + 0.5) / component.led_count as f64;
            let progress = if reverse { 1.0 - raw } else { raw };
            let mut point = position;
            point[axis] += (progress - 0.5) * size[axis];
            point[normal] += 0.018;
            point
        })
        .collect()
}
fn pump_points(component: &LedComponent) -> Vec<Vec3> {
    (0..component.led_count)
        .map(|index| {
            let angle = index as f64 / component.led_count as f64 * TAU;
            [-0.42 + angle.cos() * 0.39, 0.34 + angle.sin() * 0.39, 0.63]
        })
        .collect()
}

fn thermal_lcd_border_points(component: &LedComponent) -> Vec<Vec3> {
    let width = (component.width.saturating_sub(1)).max(1) as f64;
    let height = (component.height.saturating_sub(1)).max(1) as f64;
    let angle = (component.transform.rotation as f64).to_radians();
    let (s, c) = angle.sin_cos();
    component
        .led_coordinates
        .iter()
        .map(|[raw_x, raw_y]| {
            let source_x = if component.transform.flipped {
                width - raw_x
            } else {
                *raw_x
            };
            let source_y = if component.transform.flipped_v {
                height - raw_y
            } else {
                *raw_y
            };
            let x = (source_x / width - 0.5) * 2.5;
            let y = (0.5 - source_y / height) * 0.57;
            [0.73 + x * c - y * s, -1.76 + x * s + y * c, 1.226]
        })
        .collect()
}

pub fn led_model_positions(component: &LedComponent) -> Vec<Vec3> {
    if component.id == "tl-m10-lcd-border" {
        thermal_lcd_border_points(component)
    } else if component.id == "hydroshift-ii-led-ring" {
        pump_points(component)
    } else if component.kind.eq_ignore_ascii_case("fan") {
        fan_points(component)
    } else if component.kind.eq_ignore_ascii_case("strip") && component.channel == 5 {
        nf2_points(component)
    } else if component.kind.eq_ignore_ascii_case("strip") {
        strip_points(component)
    } else {
        led_world_positions(component)
            .into_iter()
            .map(|[x, y]| [(x / 320.0 - 0.5) * 4.76, (0.5 - y / 200.0) * 3.55, 0.0])
            .collect()
    }
}

use std::collections::BTreeMap;

use anyhow::{Result, anyhow};

use crate::{
    effects::{EffectContext, EffectEngine, Rgb},
    model::{DevicePlacement, LayoutSnapshot, LedComponent},
    spatial::{device_world_positions, led_model_positions, led_world_positions},
};

fn reverse_loop(address: usize, start: usize, stop: usize) -> usize {
    if address == start || !(start..stop).contains(&address) {
        address
    } else {
        start + stop - address
    }
}
pub fn component_wire_mapping(component: &LedComponent) -> Vec<usize> {
    if component.brand.eq_ignore_ascii_case("jonsbo")
        && component.label.eq_ignore_ascii_case("zb-360")
        && component.led_count == 68
    {
        component
            .led_mapping
            .iter()
            .map(|physical| {
                if *physical < 8 {
                    reverse_loop(*physical, 0, 8)
                } else {
                    reverse_loop(*physical, 8, 68)
                }
            })
            .collect()
    } else {
        component.led_mapping.clone()
    }
}

fn spatial_colors(
    component: &LedComponent,
    effect: &EffectEngine,
    context: EffectContext,
) -> Vec<Rgb> {
    if effect.spatial_3d() {
        led_model_positions(component)
            .into_iter()
            .map(|[x, y, z]| effect.color_at_3d(x, y, z, context))
            .collect()
    } else {
        led_world_positions(component)
            .into_iter()
            .map(|[x, y]| effect.color_at(x, y, context))
            .collect()
    }
}

pub fn render_nollie_channels(
    layout: &LayoutSnapshot,
    effect: &EffectEngine,
    context: EffectContext,
) -> BTreeMap<u8, Vec<Rgb>> {
    let mut channels: BTreeMap<u8, Vec<Rgb>> = BTreeMap::new();
    for component in &layout.components {
        if !component
            .controller_id
            .to_ascii_lowercase()
            .starts_with("3061:4716:")
        {
            continue;
        }
        let mut colors = spatial_colors(component, effect, context);
        let brightness = component.transform.brightness.clamp(0, 100) as f64 / 100.0;
        for color in &mut colors {
            *color = color.map(|v| (v as f64 * brightness).round().clamp(0.0, 255.0) as u8)
        }
        let mut mapped = vec![[0, 0, 0]; component.led_count];
        for (logical, physical) in component_wire_mapping(component).into_iter().enumerate() {
            if logical < colors.len() && physical < mapped.len() {
                mapped[physical] = colors[logical]
            }
        }
        channels
            .entry(component.channel)
            .or_default()
            .extend(mapped)
    }
    channels
}

pub fn render_component(
    layout: &LayoutSnapshot,
    id: &str,
    effect: &EffectEngine,
    context: EffectContext,
) -> Result<Vec<Rgb>> {
    let component = layout
        .components
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| anyhow!("component not found: {id}"))?;
    let mut colors = spatial_colors(component, effect, context);
    let brightness = component.transform.brightness.clamp(0, 100) as f64 / 100.0;
    for color in &mut colors {
        *color = color.map(|v| (v as f64 * brightness).round().clamp(0.0, 255.0) as u8)
    }
    let mut mapped = vec![[0, 0, 0]; component.led_count];
    for (logical, physical) in component_wire_mapping(component).into_iter().enumerate() {
        if logical < colors.len() && physical < mapped.len() {
            mapped[physical] = colors[logical]
        }
    }
    Ok(mapped)
}

pub fn find_device<'a>(
    layout: &'a LayoutSnapshot,
    text: &str,
) -> Result<(usize, &'a DevicePlacement)> {
    let query = text.to_ascii_lowercase();
    layout
        .devices
        .iter()
        .enumerate()
        .find(|(_, item)| item.name.to_ascii_lowercase().contains(&query))
        .ok_or_else(|| anyhow!("device not found: {text}"))
}

pub fn render_device_zones(
    device: &DevicePlacement,
    points: &[[i32; 2]],
    width: f64,
    height: f64,
    effect: &EffectEngine,
    context: EffectContext,
    _device_index: usize,
) -> Vec<Rgb> {
    let level = device.transform.brightness.clamp(0, 100) as f64 / 100.0;
    device_world_positions(device, points, width, height)
        .into_iter()
        .map(|[x, y]| {
            effect
                .color_at(x, y, context)
                .map(|v| (v as f64 * level).round().clamp(0.0, 255.0) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Scale, Transform};
    #[test]
    fn zb360_mapping_reverses_both_loops() {
        let component = LedComponent {
            id: "x".into(),
            controller_id: "3061:4716:x".into(),
            channel: 1,
            label: "zb-360".into(),
            product_name: "zb-360".into(),
            brand: "jonsbo".into(),
            kind: "Fan".into(),
            width: 10,
            height: 28,
            led_count: 68,
            led_coordinates: vec![[0.0, 0.0]; 68],
            led_mapping: (0..68).collect(),
            transform: Transform {
                scale: Scale::default(),
                ..Default::default()
            },
        };
        let mapping = component_wire_mapping(&component);
        assert_eq!(&mapping[..8], &[0, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(mapping[8], 8);
        assert_eq!(mapping[9], 67);
        assert_eq!(mapping[67], 9);
    }
}

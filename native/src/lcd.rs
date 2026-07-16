use std::{collections::BTreeMap, fs, path::Path, sync::OnceLock};

use ab_glyph::{FontArc, PxScale};
use anyhow::Result;
use image::{DynamicImage, Rgb, RgbImage, imageops::FilterType};
use imageproc::{
    drawing::{
        draw_filled_circle_mut, draw_filled_rect_mut, draw_hollow_circle_mut, draw_hollow_rect_mut,
        draw_line_segment_mut, draw_text_mut, text_size,
    },
    rect::Rect,
};

use crate::{
    effects::{EffectContext, EffectEngine, parse_hex},
    model::LcdProfile,
    telemetry::TelemetryDatum,
};

static UI_FONT_REGULAR: OnceLock<FontArc> = OnceLock::new();
static UI_FONT_BOLD: OnceLock<FontArc> = OnceLock::new();
static DISPLAY_FONT: OnceLock<FontArc> = OnceLock::new();

fn load_ui_font(bold: bool) -> FontArc {
    let bundled: &'static [u8] = if bold {
        include_bytes!("../../assets/fonts/Rajdhani-Bold.ttf")
    } else {
        include_bytes!("../../assets/fonts/Rajdhani-Regular.ttf")
    };
    if let Ok(font) = FontArc::try_from_slice(bundled) {
        return font;
    }
    let names = if bold {
        [
            "C:\\Windows\\Fonts\\segoeuib.ttf",
            "C:\\Windows\\Fonts\\arialbd.ttf",
        ]
    } else {
        [
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
        ]
    };
    for path in names {
        if let Ok(bytes) = fs::read(path)
            && let Ok(font) = FontArc::try_from_vec(bytes)
        {
            return font;
        }
    }
    panic!("Windows UI font was not found")
}

fn ui_font(bold: bool) -> Result<&'static FontArc> {
    Ok(if bold {
        UI_FONT_BOLD.get_or_init(|| load_ui_font(true))
    } else {
        UI_FONT_REGULAR.get_or_init(|| load_ui_font(false))
    })
}

fn display_font() -> Result<&'static FontArc> {
    Ok(DISPLAY_FONT.get_or_init(|| {
        FontArc::try_from_slice(include_bytes!("../../assets/fonts/Orbitron-Variable.ttf"))
            .unwrap_or_else(|_| load_ui_font(true))
    }))
}

fn ink(rgb: [u8; 3]) -> Rgb<u8> {
    Rgb(rgb)
}

fn dim(rgb: [u8; 3], amount: f64) -> Rgb<u8> {
    Rgb(rgb.map(|value| (value as f64 * amount).round().clamp(0.0, 255.0) as u8))
}

fn fit_text(
    image: &mut RgbImage,
    text: &str,
    x: i32,
    y: i32,
    max_width: u32,
    preferred: f32,
    color: Rgb<u8>,
    bold: bool,
) -> Result<()> {
    let font = ui_font(bold)?;
    let mut size = preferred;
    while size > 10.0 && text_size(PxScale::from(size), font, text).0 > max_width {
        size -= 2.0;
    }
    draw_text_mut(image, color, x, y, PxScale::from(size), font, text);
    Ok(())
}

fn fit_display_text(
    image: &mut RgbImage,
    text: &str,
    x: i32,
    y: i32,
    max_width: u32,
    preferred: f32,
    color: Rgb<u8>,
) -> Result<()> {
    let font = display_font()?;
    let mut size = preferred;
    while size > 10.0 && text_size(PxScale::from(size), font, text).0 > max_width {
        size -= 2.0;
    }
    draw_text_mut(image, color, x, y, PxScale::from(size), font, text);
    Ok(())
}

fn centered_text(
    image: &mut RgbImage,
    text: &str,
    y: i32,
    max_width: u32,
    preferred: f32,
    color: Rgb<u8>,
) -> Result<()> {
    let font = ui_font(true)?;
    let mut size = preferred;
    while size > 10.0 && text_size(PxScale::from(size), font, text).0 > max_width {
        size -= 2.0;
    }
    let (width, _) = text_size(PxScale::from(size), font, text);
    draw_text_mut(
        image,
        color,
        ((image.width() - width) / 2) as i32,
        y,
        PxScale::from(size),
        font,
        text,
    );
    Ok(())
}

fn background(
    width: u32,
    height: u32,
    effect: &EffectEngine,
    context: EffectContext,
    strength: f64,
) -> RgbImage {
    let mut image = RgbImage::from_pixel(width, height, Rgb([4, 7, 10]));
    for index in 0..72 {
        let x0 = index * width / 72;
        let x1 = (index + 1) * width / 72;
        let sample = effect.color_at(
            index as f64 * context.width / 72.0,
            context.height * (0.3 + 0.28 * ((index % 5) as f64 / 4.0)),
            context,
        );
        draw_filled_rect_mut(
            &mut image,
            Rect::at(x0 as i32, 0).of_size((x1 - x0 + 1).max(1), height),
            dim(sample, strength),
        );
    }
    image
}

fn metric(
    image: &mut RgbImage,
    datum: &TelemetryDatum,
    rect: Rect,
    accent: Rgb<u8>,
    large: bool,
    align_left: bool,
) -> Result<()> {
    let label_size = (rect.height() as f32 * 0.13).max(11.0);
    let value_size = rect.height() as f32 * if large { 0.43 } else { 0.31 };
    let label_y = rect.top() + (rect.height() as f32 * 0.12) as i32;
    let value_y = rect.top() + (rect.height() as f32 * 0.38) as i32;
    if align_left {
        let x = rect.left() + (rect.width() as f32 * 0.05) as i32;
        fit_text(
            image,
            &datum.label,
            x,
            label_y,
            (rect.width() as f32 * 0.9) as u32,
            label_size,
            accent,
            true,
        )?;
        fit_display_text(
            image,
            &datum.text(),
            x,
            value_y,
            (rect.width() as f32 * 0.9) as u32,
            value_size,
            Rgb([245, 250, 255]),
        )?;
    } else {
        let label_font = ui_font(true)?;
        let value_font = display_font()?;
        let mut draw_centered = |text: &str, y: i32, preferred: f32, color, display: bool| {
            let font = if display { value_font } else { label_font };
            let mut size = preferred;
            while size > 10.0
                && text_size(PxScale::from(size), font, text).0 > (rect.width() as f32 * 0.9) as u32
            {
                size -= 2.0;
            }
            let (width, _) = text_size(PxScale::from(size), font, text);
            draw_text_mut(
                image,
                color,
                rect.left() + (rect.width() - width) as i32 / 2,
                y,
                PxScale::from(size),
                font,
                text,
            );
        };
        draw_centered(&datum.label, label_y, label_size, accent, false);
        draw_centered(
            &datum.text(),
            value_y,
            value_size,
            Rgb([245, 250, 255]),
            true,
        );
    }
    Ok(())
}

fn card(image: &mut RgbImage, rect: Rect, accent: Rgb<u8>) {
    draw_filled_rect_mut(image, rect, Rgb([7, 14, 21]));
    draw_hollow_rect_mut(image, rect, accent);
}

fn datum<'a>(telemetry: &'a BTreeMap<String, TelemetryDatum>, key: &str) -> &'a TelemetryDatum {
    telemetry
        .get(key)
        .or_else(|| telemetry.get("clock"))
        .expect("telemetry includes clock")
}

fn datum_ratio(item: &TelemetryDatum) -> f64 {
    let raw = item.value.replace(',', "").parse::<f64>().unwrap_or(68.0);
    let denominator = if item.unit.contains('%')
        || item.unit.contains('C')
        || item.label.to_ascii_lowercase().contains("temp")
    {
        100.0
    } else if item.unit.to_ascii_lowercase().contains("rpm")
        || item.label.to_ascii_lowercase().contains("pump")
    {
        3000.0
    } else {
        100.0
    };
    (raw / denominator).clamp(0.03, 1.0)
}

fn polar(center: (i32, i32), radius: f64, degrees: f64) -> (f32, f32) {
    let angle = degrees.to_radians();
    (
        center.0 as f32 + (radius * angle.cos()) as f32,
        center.1 as f32 + (radius * angle.sin()) as f32,
    )
}

fn progress_ring(
    image: &mut RgbImage,
    center: (i32, i32),
    radius: i32,
    ratio: f64,
    color: Rgb<u8>,
    thickness: i32,
) {
    draw_hollow_circle_mut(image, center, radius, Rgb([25, 34, 42]));
    let steps = (ratio * 240.0).round() as i32;
    for step in 0..steps {
        let angle = 135.0 + step as f64 * 270.0 / 240.0;
        let point = polar(center, radius as f64, angle);
        draw_filled_circle_mut(
            image,
            (point.0.round() as i32, point.1.round() as i32),
            thickness,
            color,
        );
    }
}

fn segment_meter(image: &mut RgbImage, rect: Rect, ratio: f64, color: Rgb<u8>, vertical: bool) {
    let segments = if vertical { 12 } else { 18 };
    let active = (ratio * segments as f64).ceil() as usize;
    for index in 0..segments {
        let cell = if vertical {
            let height = (rect.height() / segments as u32).max(2);
            Rect::at(
                rect.left(),
                rect.bottom() - (index as i32 + 1) * height as i32,
            )
            .of_size(rect.width(), height.saturating_sub(2).max(1))
        } else {
            let width = (rect.width() / segments as u32).max(2);
            Rect::at(rect.left() + index as i32 * width as i32, rect.top())
                .of_size(width.saturating_sub(3).max(1), rect.height())
        };
        draw_filled_rect_mut(
            image,
            cell,
            if index < active {
                color
            } else {
                Rgb([18, 27, 34])
            },
        );
    }
}

fn grid_lines(image: &mut RgbImage, color: Rgb<u8>, spacing: u32) {
    let spacing = spacing.max(12) as usize;
    for x in (0..image.width()).step_by(spacing) {
        draw_line_segment_mut(
            image,
            (x as f32, 0.0),
            (x as f32, image.height() as f32),
            color,
        );
    }
    for y in (0..image.height()).step_by(spacing) {
        draw_line_segment_mut(
            image,
            (0.0, y as f32),
            (image.width() as f32, y as f32),
            color,
        );
    }
}

fn draw_led_border_mut(image: &mut RgbImage, colors: &[[u8; 3]], circular: bool) {
    if colors.is_empty() {
        return;
    }
    if circular {
        let center = (image.width() as i32 / 2, image.height() as i32 / 2);
        let radius = image.width().min(image.height()) as f64 / 2.0 - 18.0;
        for (index, color) in colors.iter().enumerate() {
            let start = -90.0 + index as f64 / colors.len() as f64 * 360.0;
            let end = -90.0 + (index + 1) as f64 / colors.len() as f64 * 360.0;
            for offset in -4..=4 {
                draw_line_segment_mut(
                    image,
                    polar(center, radius + offset as f64, start),
                    polar(center, radius + offset as f64, end),
                    ink(*color),
                );
            }
        }
        return;
    }

    let inset = 14.0_f64;
    let left = inset;
    let top = inset;
    let right = image.width() as f64 - inset;
    let bottom = image.height() as f64 - inset;
    let horizontal = right - left;
    let vertical = bottom - top;
    let perimeter = 2.0 * (horizontal + vertical);
    let point_at = |distance: f64| -> (f32, f32) {
        let distance = distance.rem_euclid(perimeter);
        if distance < horizontal {
            ((left + distance) as f32, top as f32)
        } else if distance < horizontal + vertical {
            (right as f32, (top + distance - horizontal) as f32)
        } else if distance < horizontal * 2.0 + vertical {
            (
                (right - (distance - horizontal - vertical)) as f32,
                bottom as f32,
            )
        } else {
            (
                left as f32,
                (bottom - (distance - horizontal * 2.0 - vertical)) as f32,
            )
        }
    };
    for (index, color) in colors.iter().enumerate() {
        let start = point_at(index as f64 / colors.len() as f64 * perimeter);
        let end = point_at((index + 1) as f64 / colors.len() as f64 * perimeter);
        for offset in -4..=4 {
            let shift = offset as f32;
            draw_line_segment_mut(
                image,
                (start.0, start.1 + shift),
                (end.0, end.1 + shift),
                ink(*color),
            );
            draw_line_segment_mut(
                image,
                (start.0 + shift, start.1),
                (end.0 + shift, end.1),
                ink(*color),
            );
        }
    }
}

pub fn apply_led_border(image: DynamicImage, colors: &[[u8; 3]], circular: bool) -> DynamicImage {
    let mut image = image.to_rgb8();
    draw_led_border_mut(&mut image, colors, circular);
    if circular {
        let size = image.width().min(image.height());
        round_mask(DynamicImage::ImageRgb8(image), size)
    } else {
        DynamicImage::ImageRgb8(image)
    }
}

fn circular_sensor_theme(
    image: &mut RgbImage,
    style: &str,
    primary: &TelemetryDatum,
    secondary: &TelemetryDatum,
    tertiary: &TelemetryDatum,
    color_a: [u8; 3],
    color_b: [u8; 3],
) -> Result<bool> {
    let width = image.width();
    let height = image.height();
    let center = (width as i32 / 2, height as i32 / 2);
    let a = ink(color_a);
    let b = ink(color_b);
    match style {
        "aida-core" => {
            centered_text(image, "CORE MONITOR", 66, width - 160, 17.0, a)?;
            let main = Rect::at(102, 105).of_size(width - 204, 142);
            card(image, main, dim(color_a, 0.7));
            metric(image, primary, main, a, true, false)?;
            let left = Rect::at(76, 278).of_size(158, 104);
            let right = Rect::at(246, 278).of_size(158, 104);
            card(image, left, dim(color_b, 0.65));
            card(image, right, dim(color_a, 0.65));
            metric(image, secondary, left, b, false, false)?;
            metric(image, tertiary, right, a, false, false)?;
        }
        "race-dash" => {
            for angle in (140..=400).step_by(10) {
                let outer = polar(center, 177.0, angle as f64);
                let inner = polar(
                    center,
                    if angle % 30 == 0 { 158.0 } else { 166.0 },
                    angle as f64,
                );
                draw_line_segment_mut(image, inner, outer, if angle < 270 { a } else { b });
            }
            metric(
                image,
                primary,
                Rect::at(116, 128).of_size(width - 232, 154),
                a,
                true,
                false,
            )?;
            segment_meter(
                image,
                Rect::at(91, 306).of_size(width - 182, 18),
                datum_ratio(primary),
                b,
                false,
            );
            metric(
                image,
                secondary,
                Rect::at(86, 326).of_size(145, 70),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(249, 326).of_size(145, 70),
                a,
                false,
                false,
            )?;
        }
        "neon-grid" => {
            grid_lines(image, dim(color_a, 0.09), 40);
            draw_hollow_rect_mut(
                image,
                Rect::at(92, 88).of_size(width - 184, 286),
                dim(color_a, 0.8),
            );
            draw_line_segment_mut(
                image,
                (94.0, 268.0),
                (width as f32 - 94.0, 268.0),
                dim(color_b, 0.8),
            );
            metric(
                image,
                primary,
                Rect::at(105, 100).of_size(width - 210, 162),
                a,
                true,
                false,
            )?;
            metric(
                image,
                secondary,
                Rect::at(102, 276).of_size(135, 89),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(243, 276).of_size(135, 89),
                a,
                false,
                false,
            )?;
        }
        "industrial" => {
            for y in [88, 98, 372, 382] {
                draw_line_segment_mut(
                    image,
                    (88.0, y as f32),
                    (392.0, y as f32),
                    dim(color_a, 0.75),
                );
            }
            fit_text(
                image,
                "SYS / SENSOR ARRAY",
                108,
                82,
                width - 216,
                16.0,
                a,
                true,
            )?;
            metric(
                image,
                primary,
                Rect::at(104, 126).of_size(width - 208, 150),
                a,
                true,
                true,
            )?;
            for (index, (item, accent)) in [(secondary, b), (tertiary, a)].into_iter().enumerate() {
                let y = 287 + index as i32 * 42;
                fit_text(image, &item.label, 108, y, 135, 14.0, accent, true)?;
                fit_text(
                    image,
                    &item.text(),
                    260,
                    y - 4,
                    112,
                    22.0,
                    Rgb([245, 250, 255]),
                    true,
                )?;
            }
            segment_meter(
                image,
                Rect::at(108, 360).of_size(264, 11),
                datum_ratio(primary),
                b,
                false,
            );
        }
        "cyberpunk" => {
            draw_line_segment_mut(image, (72.0, 140.0), (170.0, 72.0), b);
            draw_line_segment_mut(image, (310.0, 72.0), (408.0, 140.0), a);
            draw_line_segment_mut(image, (72.0, 340.0), (170.0, 408.0), a);
            draw_line_segment_mut(image, (310.0, 408.0), (408.0, 340.0), b);
            draw_hollow_rect_mut(
                image,
                Rect::at(112, 112).of_size(width - 224, 180),
                dim(color_b, 0.75),
            );
            metric(
                image,
                primary,
                Rect::at(122, 120).of_size(width - 244, 166),
                b,
                true,
                false,
            )?;
            metric(
                image,
                secondary,
                Rect::at(80, 306).of_size(152, 84),
                a,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(248, 306).of_size(152, 84),
                b,
                false,
                false,
            )?;
        }
        "thermal-rings" => {
            progress_ring(image, center, 160, datum_ratio(primary), a, 3);
            progress_ring(image, center, 137, datum_ratio(secondary), b, 3);
            progress_ring(
                image,
                center,
                114,
                datum_ratio(tertiary),
                dim(color_a, 0.75),
                2,
            );
            metric(
                image,
                primary,
                Rect::at(135, 146).of_size(width - 270, 142),
                a,
                true,
                false,
            )?;
            fit_text(image, &secondary.text(), 88, 355, 125, 20.0, b, true)?;
            fit_text(image, &tertiary.text(), 282, 355, 112, 20.0, a, true)?;
        }
        "spectrum" => {
            centered_text(image, "LIVE SPECTRUM", 68, width - 180, 16.0, a)?;
            metric(
                image,
                primary,
                Rect::at(108, 92).of_size(width - 216, 135),
                a,
                true,
                false,
            )?;
            let phase = datum_ratio(primary) as f32 * std::f32::consts::TAU;
            for index in 0..28 {
                let x = 78 + index * 12;
                let wave = ((index as f32 * 0.67 + phase).sin() * 0.5 + 0.5) * 104.0;
                draw_filled_rect_mut(
                    image,
                    Rect::at(x, 344 - wave as i32).of_size(7, wave as u32 + 8),
                    if index % 3 == 0 {
                        b
                    } else {
                        dim(color_a, 0.82)
                    },
                );
            }
            metric(
                image,
                secondary,
                Rect::at(82, 354).of_size(145, 62),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(253, 354).of_size(145, 62),
                a,
                false,
                false,
            )?;
        }
        "blueprint" => {
            grid_lines(image, dim(color_a, 0.12), 32);
            for radius in [72, 118, 164] {
                draw_hollow_circle_mut(image, center, radius, dim(color_a, 0.35));
            }
            draw_line_segment_mut(image, (70.0, 240.0), (410.0, 240.0), dim(color_b, 0.6));
            draw_line_segment_mut(image, (240.0, 70.0), (240.0, 410.0), dim(color_b, 0.6));
            metric(
                image,
                primary,
                Rect::at(130, 138).of_size(width - 260, 132),
                a,
                true,
                false,
            )?;
            metric(
                image,
                secondary,
                Rect::at(74, 306).of_size(152, 78),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(254, 306).of_size(152, 78),
                a,
                false,
                false,
            )?;
        }
        "stealth" => {
            centered_text(
                image,
                "SYSTEM NOMINAL",
                86,
                width - 180,
                15.0,
                dim(color_a, 0.85),
            )?;
            metric(
                image,
                primary,
                Rect::at(108, 126).of_size(width - 216, 165),
                a,
                true,
                false,
            )?;
            draw_line_segment_mut(image, (112.0, 304.0), (368.0, 304.0), dim(color_b, 0.65));
            metric(
                image,
                secondary,
                Rect::at(92, 312).of_size(140, 80),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(248, 312).of_size(140, 80),
                a,
                false,
                false,
            )?;
        }
        "hex-monitor" => {
            let points = [
                (240.0, 75.0),
                (383.0, 158.0),
                (383.0, 322.0),
                (240.0, 405.0),
                (97.0, 322.0),
                (97.0, 158.0),
            ];
            for index in 0..points.len() {
                draw_line_segment_mut(
                    image,
                    points[index],
                    points[(index + 1) % points.len()],
                    if index % 2 == 0 { a } else { b },
                );
            }
            progress_ring(image, center, 117, datum_ratio(primary), b, 2);
            metric(
                image,
                primary,
                Rect::at(133, 145).of_size(width - 266, 140),
                a,
                true,
                false,
            )?;
            metric(
                image,
                secondary,
                Rect::at(76, 304).of_size(150, 78),
                b,
                false,
                false,
            )?;
            metric(
                image,
                tertiary,
                Rect::at(254, 304).of_size(150, 78),
                a,
                false,
                false,
            )?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn wide_sensor_theme(
    image: &mut RgbImage,
    style: &str,
    primary: &TelemetryDatum,
    secondary: &TelemetryDatum,
    tertiary: &TelemetryDatum,
    color_a: [u8; 3],
    color_b: [u8; 3],
) -> Result<bool> {
    let width = image.width();
    let height = image.height();
    let a = ink(color_a);
    let b = ink(color_b);
    let data = [primary, secondary, tertiary];
    match style {
        "aida-core" | "neon-grid" | "cyberpunk" => {
            if style == "neon-grid" {
                grid_lines(image, dim(color_a, 0.1), 52);
            }
            let gap = 28;
            let side = 62;
            let cell = (width - side * 2 - gap * 2) / 3;
            for (index, item) in data.into_iter().enumerate() {
                let rect = Rect::at((side + index as u32 * (cell + gap)) as i32, 84)
                    .of_size(cell, height - 168);
                let accent = if index == 1 { b } else { a };
                card(
                    image,
                    rect,
                    dim(if index == 1 { color_b } else { color_a }, 0.68),
                );
                if style == "cyberpunk" {
                    draw_line_segment_mut(
                        image,
                        (rect.left() as f32, rect.top() as f32),
                        ((rect.left() + 74) as f32, (rect.top() - 24) as f32),
                        accent,
                    );
                }
                metric(image, item, rect, accent, index == 0, false)?;
                segment_meter(
                    image,
                    Rect::at(rect.left() + 30, rect.bottom() - 36).of_size(rect.width() - 60, 12),
                    datum_ratio(item),
                    accent,
                    false,
                );
            }
        }
        "race-dash" | "thermal-rings" | "hex-monitor" => {
            for (index, item) in data.into_iter().enumerate() {
                let center = (
                    (width as f32 * (0.18 + index as f32 * 0.32)) as i32,
                    height as i32 / 2,
                );
                let radius = 154;
                progress_ring(
                    image,
                    center,
                    radius,
                    datum_ratio(item),
                    if index == 1 { b } else { a },
                    4,
                );
                metric(
                    image,
                    item,
                    Rect::at(center.0 - 112, center.1 - 86).of_size(224, 176),
                    if index == 1 { b } else { a },
                    index == 0,
                    false,
                )?;
                if style == "hex-monitor" {
                    for angle in (0..360).step_by(60) {
                        let p1 = polar(center, 169.0, angle as f64);
                        let p2 = polar(center, 169.0, (angle + 60) as f64);
                        draw_line_segment_mut(image, p1, p2, dim(color_b, 0.45));
                    }
                }
            }
        }
        "industrial" | "stealth" | "blueprint" => {
            if style == "blueprint" {
                grid_lines(image, dim(color_a, 0.12), 44);
            }
            fit_text(
                image,
                if style == "industrial" {
                    "SYSTEM SENSOR ARRAY // DIRECT USB"
                } else {
                    "REALTIME HARDWARE MONITOR"
                },
                68,
                72,
                width - 144,
                24.0,
                a,
                true,
            )?;
            let main = Rect::at(72, 118).of_size((width as f32 * 0.47) as u32, 266);
            if style != "stealth" {
                card(image, main, dim(color_a, 0.65));
            }
            metric(image, primary, main, a, true, true)?;
            let right_x = (width as f32 * 0.54) as i32;
            for (index, item) in [secondary, tertiary].into_iter().enumerate() {
                let rect = Rect::at(right_x, 110 + index as i32 * 142)
                    .of_size(width - right_x as u32 - 76, 118);
                if style != "stealth" {
                    card(
                        image,
                        rect,
                        dim(if index == 0 { color_b } else { color_a }, 0.58),
                    );
                }
                metric(
                    image,
                    item,
                    rect,
                    if index == 0 { b } else { a },
                    false,
                    true,
                )?;
                segment_meter(
                    image,
                    Rect::at(rect.left() + rect.width() as i32 / 2, rect.bottom() - 28)
                        .of_size(rect.width() / 2 - 28, 10),
                    datum_ratio(item),
                    if index == 0 { b } else { a },
                    false,
                );
            }
        }
        "spectrum" => {
            for (index, item) in data.into_iter().enumerate() {
                metric(
                    image,
                    item,
                    Rect::at(72 + index as i32 * 360, 70).of_size(324, 130),
                    if index == 1 { b } else { a },
                    index == 0,
                    true,
                )?;
            }
            let phase = datum_ratio(primary) as f32 * std::f32::consts::TAU;
            for index in 0..84 {
                let x = 72 + index * 21;
                let height_px = 35.0 + (((index as f32 * 0.51 + phase).sin() * 0.5 + 0.5) * 165.0);
                draw_filled_rect_mut(
                    image,
                    Rect::at(x, 390 - height_px as i32).of_size(12, height_px as u32),
                    if index % 4 == 0 { b } else { dim(color_a, 0.8) },
                );
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub fn render_dashboard(
    width: u32,
    height: u32,
    effect: &EffectEngine,
    context: EffectContext,
    profile: &LcdProfile,
    telemetry: &BTreeMap<String, TelemetryDatum>,
    circular: bool,
    border_colors: Option<&[[u8; 3]]>,
) -> Result<DynamicImage> {
    let primary = datum(telemetry, &profile.primary_info);
    let secondary = datum(telemetry, &profile.secondary_info);
    let tertiary = datum(telemetry, &profile.tertiary_info);
    let (color_a, color_b) = if profile.follow_effect {
        (
            effect.color_at(context.width * 0.25, context.height * 0.35, context),
            effect.color_at(context.width * 0.76, context.height * 0.68, context),
        )
    } else {
        let value = parse_hex(&profile.accent).unwrap_or([0, 232, 255]);
        (value, [value[2], value[0], value[1]])
    };
    let mut image = if circular && profile.style != "ambient" {
        RgbImage::from_pixel(width, height, Rgb([4, 7, 10]))
    } else {
        background(
            width,
            height,
            effect,
            context,
            if profile.style == "ambient" {
                0.58
            } else {
                0.13
            },
        )
    };

    if circular {
        let center = (width as i32 / 2, height as i32 / 2);
        for radius in width as i32 / 2 - 30..=width as i32 / 2 - 26 {
            draw_hollow_circle_mut(&mut image, center, radius, ink(color_a));
        }
        if !circular_sensor_theme(
            &mut image,
            &profile.style,
            primary,
            secondary,
            tertiary,
            color_a,
            color_b,
        )? {
            match profile.style.as_str() {
                "minimal" => {
                    metric(
                        &mut image,
                        primary,
                        Rect::at(72, 105).of_size(width - 144, height - 220),
                        ink(color_a),
                        true,
                        false,
                    )?;
                    metric(
                        &mut image,
                        secondary,
                        Rect::at(88, height as i32 - 142).of_size(width - 176, 84),
                        ink(color_b),
                        false,
                        false,
                    )?;
                }
                "terminal" => {
                    draw_filled_circle_mut(
                        &mut image,
                        center,
                        width as i32 / 2 - 54,
                        Rgb([2, 8, 6]),
                    );
                    centered_text(
                        &mut image,
                        "SYSTEM // RUST NATIVE",
                        96,
                        width - 180,
                        17.0,
                        ink(color_a),
                    )?;
                    for (index, item) in [primary, secondary, tertiary].into_iter().enumerate() {
                        fit_text(
                            &mut image,
                            &format!("> {}   {}", item.label, item.text()),
                            100,
                            170 + index as i32 * 62,
                            width - 200,
                            15.0,
                            if index == 1 {
                                ink(color_b)
                            } else {
                                ink(color_a)
                            },
                            true,
                        )?;
                    }
                }
                "waveform" => {
                    metric(
                        &mut image,
                        primary,
                        Rect::at(96, 54).of_size(width - 192, 101),
                        ink(color_a),
                        true,
                        false,
                    )?;
                    let phase = primary.value.parse::<f32>().unwrap_or(68.0) / 100.0
                        * std::f32::consts::TAU;
                    let mut previous = (72.0, 244.0);
                    for index in 1..=80 {
                        let progress = index as f32 / 80.0;
                        let next = (
                            72.0 + (width as f32 - 144.0) * progress,
                            158.0
                                + 172.0
                                    * (0.5
                                        + (progress * std::f32::consts::TAU * 2.2 + phase).sin()
                                            * 0.22
                                        + (progress * std::f32::consts::TAU * 5.3 - phase * 0.7)
                                            .sin()
                                            * 0.08),
                        );
                        draw_line_segment_mut(&mut image, previous, next, ink(color_b));
                        previous = next;
                    }
                }
                "gauge" => {
                    for (index, (item, accent)) in [
                        (primary, color_a),
                        (secondary, color_b),
                        (tertiary, color_a),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let radius = width as i32 / 2 - 52 - index as i32 * 28;
                        draw_hollow_circle_mut(&mut image, center, radius, Rgb([27, 39, 48]));
                        let ratio = item.value.replace(',', "").parse::<f64>().unwrap_or(68.0)
                            / if item.unit == "%" || item.unit == "°C" {
                                100.0
                            } else {
                                3000.0
                            };
                        for step in 0..(ratio.clamp(0.04, 1.0) * 180.0) as i32 {
                            let angle = (135.0 + step as f64 * 1.5).to_radians();
                            let point = (
                                center.0 + (radius as f64 * angle.cos()) as i32,
                                center.1 + (radius as f64 * angle.sin()) as i32,
                            );
                            draw_filled_circle_mut(&mut image, point, 3, ink(accent));
                        }
                    }
                    metric(
                        &mut image,
                        primary,
                        Rect::at(140, 145).of_size(width - 280, height - 290),
                        ink(color_a),
                        true,
                        false,
                    )?;
                }
                _ => {
                    metric(
                        &mut image,
                        primary,
                        Rect::at(96, 70).of_size(width - 192, 202),
                        ink(color_a),
                        true,
                        false,
                    )?;
                    let left = Rect::at(72, 290).of_size(width / 2 - 80, 108);
                    let right = Rect::at((width / 2 + 8) as i32, 290).of_size(width / 2 - 80, 108);
                    card(&mut image, left, dim(color_b, 0.75));
                    card(&mut image, right, dim(color_a, 0.75));
                    metric(&mut image, secondary, left, ink(color_b), false, false)?;
                    metric(&mut image, tertiary, right, ink(color_a), false, false)?;
                }
            }
        }
        if let Some(colors) = border_colors {
            draw_led_border_mut(&mut image, colors, true);
        }
        return Ok(round_mask(
            DynamicImage::ImageRgb8(image),
            width.min(height),
        ));
    }

    let margin_x = (width as f32 * 0.025).round().max(24.0) as i32;
    let margin_y = (height as f32 * 0.09).round().max(18.0) as i32;
    let outer = Rect::at(margin_x, margin_y)
        .of_size(width - 2 * margin_x as u32, height - 2 * margin_y as u32);
    card(&mut image, outer, ink(color_a));
    let sensor_theme = wide_sensor_theme(
        &mut image,
        &profile.style,
        primary,
        secondary,
        tertiary,
        color_a,
        color_b,
    )?;
    if !sensor_theme {
        match profile.style.as_str() {
            "minimal" => {
                metric(
                    &mut image,
                    primary,
                    Rect::at(margin_x * 2, margin_y).of_size(
                        (width as f32 * 0.63) as u32 - (margin_x * 2) as u32,
                        height - 2 * margin_y as u32,
                    ),
                    ink(color_a),
                    true,
                    true,
                )?;
                metric(
                    &mut image,
                    secondary,
                    Rect::at((width as f32 * 0.65) as i32, margin_y + 8).of_size(
                        (width as f32 * 0.35) as u32 - (margin_x * 2) as u32,
                        height / 2 - margin_y as u32,
                    ),
                    ink(color_b),
                    false,
                    true,
                )?;
                metric(
                    &mut image,
                    tertiary,
                    Rect::at((width as f32 * 0.65) as i32, (height / 2) as i32).of_size(
                        (width as f32 * 0.35) as u32 - (margin_x * 2) as u32,
                        height / 2 - margin_y as u32,
                    ),
                    ink(color_a),
                    false,
                    true,
                )?;
            }
            "terminal" => {
                fit_text(
                    &mut image,
                    "SYSTEM TELEMETRY // RUST NATIVE",
                    margin_x * 2,
                    (height as f32 * 0.11) as i32,
                    width - 4 * margin_x as u32,
                    height as f32 * 0.055,
                    ink(color_a),
                    true,
                )?;
                for (index, item) in [primary, secondary, tertiary].into_iter().enumerate() {
                    fit_text(
                        &mut image,
                        &format!("> {}   {}", item.label, item.text()),
                        margin_x * 2,
                        (height as f32 * (0.28 + index as f32 * 0.2)) as i32,
                        width - 4 * margin_x as u32,
                        height as f32 * 0.06,
                        if index == 1 {
                            ink(color_b)
                        } else {
                            ink(color_a)
                        },
                        true,
                    )?;
                }
            }
            "split" | "gauge" => {
                let gap = (width as f32 * 0.012) as u32;
                let left = (margin_x * 2) as u32;
                let cell = (width - left * 2 - gap * 2) / 3;
                for (index, (item, accent)) in [
                    (primary, color_a),
                    (secondary, color_b),
                    (tertiary, color_a),
                ]
                .into_iter()
                .enumerate()
                {
                    let rect = Rect::at(
                        (left + index as u32 * (cell + gap)) as i32,
                        (height as f32 * 0.17) as i32,
                    )
                    .of_size(cell, (height as f32 * 0.66) as u32);
                    card(&mut image, rect, dim(accent, 0.65));
                    metric(&mut image, item, rect, ink(accent), index == 0, false)?;
                }
            }
            _ => {
                let primary_right = (width as f32 * 0.52) as u32;
                metric(
                    &mut image,
                    primary,
                    Rect::at(margin_x * 2, margin_y).of_size(
                        primary_right - (margin_x * 2) as u32,
                        height - 2 * margin_y as u32,
                    ),
                    ink(color_a),
                    true,
                    true,
                )?;
                let card_left = primary_right + (width as f32 * 0.025) as u32;
                let card_width = width - card_left - (margin_x * 2) as u32;
                let top = Rect::at(card_left as i32, margin_y * 2)
                    .of_size(card_width, height / 2 - (margin_y * 2) as u32 - 8);
                let bottom = Rect::at(card_left as i32, (height / 2 + 8) as i32)
                    .of_size(card_width, height / 2 - (margin_y * 2) as u32 - 8);
                card(&mut image, top, dim(color_b, 0.55));
                card(&mut image, bottom, dim(color_a, 0.55));
                metric(&mut image, secondary, top, ink(color_b), false, true)?;
                metric(&mut image, tertiary, bottom, ink(color_a), false, true)?;
            }
        }
    }
    if let Some(colors) = border_colors {
        draw_led_border_mut(&mut image, colors, false);
    }
    Ok(DynamicImage::ImageRgb8(image))
}

pub fn round_mask(image: DynamicImage, size: u32) -> DynamicImage {
    let fitted = image
        .resize_to_fill(size, size, FilterType::Lanczos3)
        .to_rgb8();
    let mut output = RgbImage::from_pixel(size, size, Rgb([0, 0, 0]));
    let center = (size as f64 - 1.0) / 2.0;
    for y in 0..size {
        for x in 0..size {
            if ((x as f64 - center).powi(2) + (y as f64 - center).powi(2)).sqrt() <= center {
                output.put_pixel(x, y, *fitted.get_pixel(x, y));
            }
        }
    }
    DynamicImage::ImageRgb8(output)
}

pub fn load_custom(path: &Path, circular: bool, width: u32, height: u32) -> Option<DynamicImage> {
    let image = image::open(path).ok()?;
    Some(if circular {
        round_mask(image, width.min(height))
    } else {
        image.resize_to_fill(width, height, FilterType::Lanczos3)
    })
}

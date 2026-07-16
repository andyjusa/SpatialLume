from __future__ import annotations

from collections import defaultdict

from .devices.base import Rgb
from .effects import Effect, EffectContext
from .layout_math import led_world_positions
from .model import LayoutSnapshot, LedComponent
from .spatial import led_model_positions


JONSBO_ZB360_FAN_LED_COUNT = 8


def _reverse_loop_address(address: int, start: int, stop: int) -> int:
    """Reverse a closed LED chase while keeping its first LED as the anchor."""

    if not start <= address < stop or address == start:
        return address
    return start + stop - address


def component_wire_mapping(component: LedComponent) -> list[int]:
    """Return the logical-to-wire map, including known physical direction fixes."""

    mapping = list(component.led_mapping)
    if (
        component.brand.casefold() == "jonsbo"
        and component.label.casefold() == "zb-360"
        and component.led_count == 68
    ):
        # ZB-360 uses two independent address loops: 0..7 are shared by all
        # three fan rotors and 8..67 drive the outer frame. Both loops run in
        # the opposite direction to the TL-M10 case strips on this installation.
        return [
            _reverse_loop_address(physical_index, 0, JONSBO_ZB360_FAN_LED_COUNT)
            if physical_index < JONSBO_ZB360_FAN_LED_COUNT
            else _reverse_loop_address(
                physical_index,
                JONSBO_ZB360_FAN_LED_COUNT,
                component.led_count,
            )
            for physical_index in mapping
        ]
    return mapping


def _spatial_colors(
    component: LedComponent,
    effect: Effect,
    context: EffectContext,
) -> list[Rgb]:
    if effect.spatial_3d:
        return [
            effect.color_at_3d(x, y, z, context)
            for x, y, z in led_model_positions(component)
        ]
    return [
        effect.color_at(x, y, context)
        for x, y in led_world_positions(component)
    ]


def render_nollie_channels(
    layout: LayoutSnapshot,
    effect: Effect,
    context: EffectContext,
) -> dict[int, list[Rgb]]:
    """Render a spatial effect into Nollie channel wire order."""

    channels: defaultdict[int, list[Rgb]] = defaultdict(list)
    for component_index, component in enumerate(layout.components):
        if not component.controller_id.lower().startswith("3061:4716:"):
            continue
        colors = effect.colors_for_component(component_index, component.led_count)
        if colors is None:
            colors = _spatial_colors(component, effect, context)
        brightness = max(0, min(100, component.transform.brightness)) / 100
        colors = [
            (
                round(red * brightness),
                round(green * brightness),
                round(blue * brightness),
            )
            for red, green, blue in colors
        ]
        mapped: list[Rgb] = [(0, 0, 0)] * component.led_count
        for logical_index, physical_index in enumerate(
            component_wire_mapping(component)
        ):
            if logical_index < len(colors) and physical_index < len(mapped):
                mapped[physical_index] = colors[logical_index]
        channels[component.channel].extend(mapped)
    return dict(channels)


def render_component(
    layout: LayoutSnapshot,
    component_id: str,
    effect: Effect,
    context: EffectContext,
) -> list[Rgb]:
    component_index = next(
        (index for index, item in enumerate(layout.components) if item.id == component_id),
        None,
    )
    component = (
        layout.components[component_index]
        if component_index is not None
        else None
    )
    if component is None:
        raise KeyError(component_id)
    brightness = max(0, min(100, component.transform.brightness)) / 100
    logical = effect.colors_for_component(component_index, component.led_count)
    if logical is None:
        logical = [
            tuple(round(channel * brightness) for channel in color)
            for color in _spatial_colors(component, effect, context)
        ]
    else:
        logical = [
            tuple(round(channel * brightness) for channel in color)
            for color in logical
        ]
    mapped: list[Rgb] = [(0, 0, 0)] * component.led_count
    for logical_index, physical_index in enumerate(component_wire_mapping(component)):
        if logical_index < len(logical) and physical_index < len(mapped):
            mapped[physical_index] = logical[logical_index]  # type: ignore[assignment]
    return mapped

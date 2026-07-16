import pytest

from signalrgb_for_me.effects import EffectContext, Perlin3D, perlin3
from signalrgb_for_me.rendering import effect_from_settings
from signalrgb_for_me.scene import component_wire_mapping, render_nollie_channels
from signalrgb_for_me.spatial import led_model_positions
from signalrgb_for_me.state import EffectSettings, RuntimeState


def test_perlin_is_deterministic_and_uses_depth_and_time() -> None:
    assert perlin3(0.125, 0.25, 0.5) == perlin3(0.125, 0.25, 0.5)
    effect = Perlin3D()
    context = EffectContext(time=0)

    origin = effect.color_at_3d(0, 0, 0, context)
    depth = effect.color_at_3d(0, 0, 1, context)
    later = effect.color_at_3d(0, 0, 0, EffectContext(time=1))

    assert depth != origin
    assert later != origin
    assert all(
        0 <= channel <= 255
        for color in (origin, depth, later)
        for channel in color
    )


def test_every_case_led_has_a_model_coordinate() -> None:
    state = RuntimeState()

    positions = [led_model_positions(component) for component in state.layout.components]

    assert sum(map(len, positions)) == state.layout.led_count == 325
    assert all(
        len(component_positions) == component.led_count
        for component, component_positions in zip(
            state.layout.components, positions, strict=True
        )
    )


def test_perlin_pattern_renders_distinct_physical_led_colors() -> None:
    state = RuntimeState()
    settings = EffectSettings(
        name="perlin-3d",
        color1="#8B4DFF",
        color2="#00E8FF",
        speed=4,
    )
    effect = effect_from_settings(settings)

    channels = render_nollie_channels(
        state.layout,
        effect,
        EffectContext(
            width=state.layout.canvas_width,
            height=state.layout.canvas_height,
            time=1.25,
        ),
    )
    colors = [color for channel in channels.values() for color in channel]

    assert len(colors) == 301
    assert len(set(colors)) > 20


def test_jonsbo_three_fan_output_runs_in_the_case_led_direction() -> None:
    state = RuntimeState()
    three_fan_banks = [
        component
        for component in state.layout.components
        if component.brand.casefold() == "jonsbo"
        and component.label.casefold() == "zb-360"
    ]

    assert len(three_fan_banks) == 2
    for component in three_fan_banks:
        mapping = component_wire_mapping(component)
        assert mapping[:8] == [0, 7, 6, 5, 4, 3, 2, 1]
        assert mapping[8:] == [8, *range(67, 8, -1)]


@pytest.mark.parametrize("name", ["wave-3d", "radial-3d", "helix-3d", "vortex-3d"])
def test_model_space_patterns_use_all_three_axes(name: str) -> None:
    settings = EffectSettings(
        name=name,
        color1="#FF174F",
        color2="#00E8FF",
        speed=4,
    )
    effect = effect_from_settings(settings)
    context = EffectContext(time=0.7)

    samples = {
        effect.color_at_3d(0.2, 0.1, 0.0, context),
        effect.color_at_3d(0.2, 0.1, 1.1, context),
        effect.color_at_3d(1.0, -0.8, 0.2, context),
        effect.color_at_3d(-1.2, 0.7, -0.6, context),
    }

    assert effect.spatial_3d is True
    assert len(samples) >= 3

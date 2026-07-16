from types import SimpleNamespace
from unittest.mock import patch

from signalrgb_for_me.state import RuntimeState


def test_all_competing_controller_processes_are_reported() -> None:
    tasklist = "\n".join(
        (
            '"SignalRgbService.exe","100","Services","0","10,000 K"',
            '"L-Connect 3.exe","101","Console","1","20,000 K"',
            '"TRCC.exe","102","Console","1","30,000 K"',
        )
    )
    completed = SimpleNamespace(stdout=tasklist)
    with patch("signalrgb_for_me.state.subprocess.run", return_value=completed):
        assert RuntimeState.controller_processes() == [
            "SignalRGB Service",
            "L-Connect 3",
            "Thermalright LCD",
        ]

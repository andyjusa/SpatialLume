from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Sequence

def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="signalrgb-for-me")
    subparsers = parser.add_subparsers(dest="command", required=True)
    import_parser = subparsers.add_parser(
        "import-layout", help="One-time migration of the current SignalRGB layout"
    )
    import_parser.add_argument(
        "--output", type=Path, help="Optional JSON output path; stdout by default"
    )
    serve_parser = subparsers.add_parser("serve", help="Run the local control API")
    serve_parser.add_argument("--host", default="127.0.0.1")
    serve_parser.add_argument("--port", type=int, default=8765)
    serve_parser.add_argument(
        "--fps",
        type=float,
        default=45.0,
        help="Target frame rate for case, fan, and strip LEDs (default: 45)",
    )
    serve_parser.add_argument(
        "--live",
        action="store_true",
        help="Open direct hardware backends and start rendering immediately",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    if args.command == "import-layout":
        from .signalrgb import SignalRgbLayoutImporter

        payload = json.dumps(
            SignalRgbLayoutImporter().import_current().to_dict(),
            ensure_ascii=False,
            indent=2,
        )
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(payload + "\n", encoding="utf-8")
        else:
            print(payload)
        return 0
    if args.command == "serve":
        import uvicorn

        if not 1 <= args.fps <= 60:
            raise ValueError("--fps must be between 1 and 60")

        if not args.live:
            uvicorn.run("signalrgb_for_me.server:app", host=args.host, port=args.port)
            return 0

        from .hardware import HardwareController
        from .server import create_app
        from .state import RuntimeState

        runtime = RuntimeState()
        active = runtime.controller_processes()
        if active:
            raise RuntimeError(
                f"Other RGB controllers are still running: {', '.join(active)}"
            )
        controller = HardwareController(runtime, fps=args.fps)
        controller.start()
        try:
            uvicorn.run(
                create_app(runtime, controller),
                host=args.host,
                port=args.port,
            )
        finally:
            controller.stop()
        return 0
    return 2


if __name__ == "__main__":
    raise SystemExit(main())

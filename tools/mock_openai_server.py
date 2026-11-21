"""Dev-only mock of an OpenAI-compatible endpoint, for trying "Test connection" by hand.

Standard library only. Listens on loopback and answers POST /v1/chat/completions
with a streamed reply, one SSE event at a time with a pause between events so the
streaming is visible in the UI.

  - A request that carries `tools` (the tool-call probe) gets the recorded
    tool-call stream tests/fixtures/sse/openai-vllm.txt.
  - Any other request (the "pong" test prompt) gets a short text reply.

Usage: python tools/mock_openai_server.py [--port 8765] [--delay 0.4]
Endpoint to add in Serux: protocol OpenAI-compatible, base URL http://127.0.0.1:8765/v1
"""

import argparse
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FIXTURE = Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "sse" / "openai-vllm.txt"


def chunk(content: str, finish: str | None = None) -> str:
    delta = {"content": content} if content else {}
    body = {
        "id": "mock",
        "object": "chat.completion.chunk",
        "model": "mock",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
    }
    return "data: " + json.dumps(body) + "\n\n"


def text_events() -> list[str]:
    events = [chunk(piece) for piece in ("Streaming ", "from ", "the ", "mock ", "server: ", "pong.")]
    events.append(chunk("", "stop"))
    events.append("data: [DONE]\n\n")
    return events


def fixture_events() -> list[str]:
    raw = FIXTURE.read_text(encoding="utf-8").replace("\r\n", "\n")
    return [block + "\n\n" for block in raw.split("\n\n") if block.strip()]


class Handler(BaseHTTPRequestHandler):
    delay = 0.4

    def do_POST(self) -> None:
        if not self.path.rstrip("/").endswith("/chat/completions"):
            self.send_error(404)
            return
        length = int(self.headers.get("content-length", "0"))
        request = json.loads(self.rfile.read(length) or b"{}")
        has_tools = bool(request.get("tools"))
        events = fixture_events() if has_tools else text_events()
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("cache-control", "no-cache")
        self.end_headers()
        print(f"{'probe (tools)' if has_tools else 'text'}: {len(events)} events", flush=True)
        for event in events:
            self.wfile.write(event.encode("utf-8"))
            self.wfile.flush()
            time.sleep(self.delay)

    def log_message(self, *_args) -> None:
        pass


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--delay", type=float, default=0.4)
    args = parser.parse_args()
    Handler.delay = args.delay
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    print(f"mock endpoint on http://127.0.0.1:{args.port}/v1  (Ctrl+C to stop)", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()

"""Collect network request headers for a few seconds after reload."""
import asyncio
import json
import urllib.request

import websockets

PORT = 9445


async def main():
    with urllib.request.urlopen(
        f"http://127.0.0.1:{PORT}/json/list", timeout=5
    ) as fh:
        tabs = json.load(fh)
    url = [t for t in tabs if t.get("type") == "page"][0]["webSocketDebuggerUrl"]
    async with websockets.connect(url, max_size=40_000_000) as ws:
        mid = 0

        async def call(method, **params):
            nonlocal mid
            mid += 1
            await ws.send(json.dumps({"id": mid, "method": method,
                                      "params": params}))
            while True:
                msg = json.loads(await ws.recv())
                if msg.get("id") == mid:
                    return msg

        await call("Network.enable")
        await call("Page.enable")
        await call("Page.reload")
        end = asyncio.get_event_loop().time() + 12
        seen = []
        while asyncio.get_event_loop().time() < end:
            try:
                msg = json.loads(await asyncio.wait_for(ws.recv(), 1.0))
            except asyncio.TimeoutError:
                continue
            if msg.get("method") == "Network.requestWillBeSent":
                p = msg["params"]
                if "3838" in p["request"]["url"] or "6015" in p["request"]["url"]:
                    seen.append({
                        "url": p["request"]["url"],
                        "method": p["request"]["method"],
                        "headers": p["request"]["headers"],
                        "postData": p.get("request", {}).get("postData"),
                    })
        print(json.dumps(seen, indent=1)[:8000])


asyncio.run(main())

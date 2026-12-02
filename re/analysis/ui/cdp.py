#!/usr/bin/env python3
"""CDP eval helper for the vendor app (port 9444)."""
import asyncio
import base64
import json
import sys
import urllib.request

import websockets

PORT = 9445


def ws_url():
    with urllib.request.urlopen(
        f"http://127.0.0.1:{PORT}/json/list", timeout=5
    ) as fh:
        tabs = json.load(fh)
    for t in tabs:
        if t.get("type") == "page":
            return t["webSocketDebuggerUrl"]
    raise SystemExit("no page target")


async def run(expr, shot=None):
    async with websockets.connect(ws_url(), max_size=40_000_000) as ws:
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

        await call("Runtime.enable")
        if shot:
            r = await call("Page.captureScreenshot", format="png",
                           captureBeyondViewport=False)
            data = r.get("result", {}).get("data")
            if data:
                with open(shot, "wb") as out:
                    out.write(base64.b64decode(data))
                print("screenshot:", shot)
        r = await call("Runtime.evaluate", expression=expr,
                       returnByValue=True, awaitPromise=True,
                       userGesture=True)
        res = r.get("result", {})
        if "exceptionDetails" in res:
            print("EXCEPTION:", json.dumps(res["exceptionDetails"])[:1500])
        val = res.get("result", {}).get("value")
        if isinstance(val, (dict, list)):
            print(json.dumps(val, indent=1, ensure_ascii=False)[:12000])
        else:
            print(val)


if __name__ == "__main__":
    args = sys.argv[1:]
    shot = None
    if "--file" in args:
        i = args.index("--file")
        expr = open(args[i + 1]).read()
        del args[i:i + 2]
        args.insert(0, expr)
    if "--shot" in args:
        i = args.index("--shot")
        shot = args[i + 1]
        del args[i:i + 2]
    asyncio.run(run(args[0], shot=shot))

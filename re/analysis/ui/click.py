"""Click a visible element by its exact text via CDP."""
import asyncio
import json
import sys
import urllib.request

import websockets

PORT = 9445


async def main(label):
    with urllib.request.urlopen(
        f"http://127.0.0.1:{PORT}/json/list", timeout=5
    ) as fh:
        tabs = json.load(fh)
    url = [t for t in tabs if t.get("type") == "page"][0]["webSocketDebuggerUrl"]
    expr = """(() => {
      const want = %s;
      const norm = s => s.replace(/\\s+/g, ' ').trim();
      const els = [...document.querySelectorAll('div,span,p,li,a,button')];
      const hits = els.filter(e => e.offsetParent !== null
                                  && norm(e.textContent).includes(want));
      if (!hits.length) return 'NOT FOUND';
      hits.sort((a, b) => a.textContent.length - b.textContent.length);
      const el = hits[0];
      el.click();
      return 'clicked ' + el.tagName + ' ' + el.className + ' :: ' + norm(el.textContent).slice(0,60);
    })()""" % json.dumps(label)
    async with websockets.connect(url, max_size=40_000_000) as ws:
        await ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate",
                                  "params": {"expression": expr,
                                             "returnByValue": True,
                                             "awaitPromise": True}}))
        while True:
            msg = json.loads(await ws.recv())
            if msg.get("id") == 1:
                print(msg["result"]["result"].get("value"))
                return


asyncio.run(main(sys.argv[1]))

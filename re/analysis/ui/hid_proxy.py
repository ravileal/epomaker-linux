"""Minimal gRPC-web (text) HID service backed by the real keyboard's hidraw.

Replaces the vendor's common_hid_rs.exe (which cannot issue HID feature ioctls
under Wine) with a transparent proxy to /dev/hidraw7, so the official Electron
UI can continue past "Searching for Devices..." for design capture.

Read-only in spirit: every frame is logged; nothing is cached.
"""

import base64
import fcntl
import json
import os
import struct
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HIDRAW = os.environ.get("HIDRAW", "/dev/hidraw7")
_FD = None
_LOCK = threading.Lock()


def hid_fd():
    global _FD
    if _FD is None:
        _FD = os.open(HIDRAW, os.O_RDWR)
    return _FD
LOG = os.environ.get("FRAME_LOG", "/tmp/frames.log")
SESSION = "11111111-2222-3333-4444-555555555555"

VID = 0x3151
PID = 0x5030

# hidraw ioctls are _IOC(dir, 'H', nr, size) with dir=RW=3
def _ioc(dir_, type_, nr, size):
    return (dir_ << 30) | (size << 16) | (ord(type_) << 8) | nr


def HIDIOCSFEATURE(size):
    return _ioc(3, "H", 0x06, size)


def HIDIOCGFEATURE(size):
    return _ioc(3, "H", 0x07, size)


def log_event(kind, payload):
    with open(LOG, "a") as fh:
        fh.write(json.dumps({"t": time.time(), "kind": kind,
                             "hex": payload.hex()}) + "\n")


BUF = 65  # report id + 64-byte payload (kernel rejects 64)


def hid_set(fd, frame):
    payload = frame[:64]
    buf = b"\x00" + payload + b"\x00" * (64 - len(payload))
    fcntl.ioctl(fd, HIDIOCSFEATURE(BUF), buf)


def hid_get(fd):
    buf = bytearray(BUF)
    fcntl.ioctl(fd, HIDIOCGFEATURE(BUF), buf)
    return bytes(buf)


# ---------- protobuf helpers ----------
def varint(n):
    out = b""
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out += bytes([b | 0x80])
        else:
            out += bytes([b])
            return out


def tag(field, wire):
    return varint((field << 3) | wire)


def f_varint(field, value):
    return tag(field, 0) + varint(value)


def f_bytes(field, data):
    return tag(field, 2) + varint(len(data)) + data


def f_string(field, text):
    return f_bytes(field, text.encode())


def parse_fields(buf):
    """Return list of (field, wire, value bytes/int)."""
    out = []
    i = 0
    while i < len(buf):
        key = 0
        shift = 0
        while True:
            b = buf[i]
            i += 1
            key |= (b & 0x7F) << shift
            shift += 7
            if not b & 0x80:
                break
        field, wire = key >> 3, key & 7
        if wire == 0:
            val = 0
            shift = 0
            while True:
                b = buf[i]
                i += 1
                val |= (b & 0x7F) << shift
                shift += 7
                if not b & 0x80:
                    break
            out.append((field, wire, val))
        elif wire == 2:
            ln = 0
            shift = 0
            while True:
                b = buf[i]
                i += 1
                ln |= (b & 0x7F) << shift
                shift += 7
                if not b & 0x80:
                    break
            out.append((field, wire, buf[i:i + ln]))
            i += ln
        else:
            raise ValueError(f"wire {wire}")
    return out


def frame(msg):
    return bytes([0]) + struct.pack(">I", len(msg)) + msg


def trailer(status=0, message=""):
    meta = f"grpc-status:{status}\r\ngrpc-message:{message}\r\n"
    return bytes([0x80]) + struct.pack(">I", len(meta)) + meta.encode()


def device_message():
    path = "\\\\?\\hid#vid_3151&pid_5030&mi_02#7&1f2e3d4c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
    hid = f_string(1, path)
    hid += f_varint(2, VID)
    hid += f_varint(3, PID)
    hid += f_string(4, "HE65 V2")
    hid += f_string(5, "EPOMAKER")
    hid += f_varint(6, 2)
    hid += f_varint(7, 0xFFFF)
    hid += f_varint(8, 2)
    hid += f_varint(9, 0)
    hid += f_varint(10, 0x0100)
    # report_infos: id 0, 64-byte feature
    info = f_varint(1, 0) + f_varint(2, 64) + f_varint(3, 64) + f_varint(4, 64)
    hid += f_bytes(11, info)
    hid += f_string(12, "SN000000")
    event = f_varint(1, 1) + f_bytes(2, hid)       # CONNECT
    return f_bytes(2, f_bytes(1, event))            # MonitoringResponse.deviceEventList.events


def client_info():
    ci = f_varint(1, 1) + f_string(2, SESSION)
    return f_bytes(1, ci)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_a):
        pass

    def _read_body(self):
        n = int(self.headers.get("content-length", "0"))
        raw = self.rfile.read(n) if n else b""
        if self.headers.get("content-type", "").startswith(
            "application/grpc-web-text"
        ):
            raw = base64.b64decode(raw)
        return raw

    def _frames(self, raw):
        out = []
        i = 0
        while i + 5 <= len(raw):
            flags = raw[i]
            ln = struct.unpack(">I", raw[i + 1:i + 5])[0]
            out.append((flags, raw[i + 5:i + 5 + ln]))
            i += 5 + ln
        return out

    def _start(self, ctype="application/grpc-web-text"):
        self.send_response(200)
        self.send_header("content-type", ctype)
        self.send_header("access-control-allow-origin", "*")
        self.send_header("access-control-expose-headers",
                         "grpc-status,grpc-message")
        self.send_header("transfer-encoding", "chunked")
        self.send_header("trailer", "grpc-status,grpc-message")
        self.end_headers()

    def _chunk(self, data, b64=True):
        payload = base64.b64encode(data) if b64 else data
        self.wfile.write(f"{len(payload):X}\r\n".encode() + payload + b"\r\n")
        self.wfile.flush()

    def _end(self):
        self.wfile.write(b"0\r\n\r\n")
        self.wfile.flush()

    def _unary(self, msg):
        self._start()
        self._chunk(frame(msg) + trailer())
        self._end()

    def do_POST(self):
        path = self.path.split("?")[0]
        raw = self._read_body()
        msgs = self._frames(raw)
        body = msgs[0][1] if msgs else b""
        try:
            if path.endswith("/StartDeviceMonitoring"):
                self._start()
                self._chunk(frame(client_info()))
                time.sleep(0.2)
                if os.environ.get("NO_DEVICE") != "1":
                    self._chunk(frame(device_message()))
                # keep the stream open like the real daemon
                for _ in range(600):
                    time.sleep(1)
                self._chunk(trailer())
                self._end()
                return
            if path.endswith("/GetFeatureReport"):
                data = b""
                for f, w, v in parse_fields(body):
                    if f == 2 and w == 2:
                        data = v
                if len(data) == 65 and data[0] == 0:
                    data = data[1:]
                log_event("get", data)
                with _LOCK:
                    fd = hid_fd()
                    if data and any(data):
                        hid_set(fd, data)
                        time.sleep(0.03)
                    resp = b""
                    for _ in range(30):
                        resp = hid_get(fd)
                        if any(resp[1:]):
                            break
                        time.sleep(0.01)
                log_event("get-resp", resp)
                self._unary(f_bytes(1, resp))
                return
            if path.endswith("/SendFeatureReport"):
                data = b""
                for f, w, v in parse_fields(body):
                    if f == 2 and w == 2:
                        data = v
                if len(data) == 65 and data[0] == 0:
                    data = data[1:]
                log_event("send", data)
                with _LOCK:
                    hid_set(hid_fd(), data)
                self._unary(b"")
                return
            if path.endswith(("/ListenToReports", "/ListenManyReports")):
                self._start()
                self._chunk(frame(client_info()))
                for _ in range(600):
                    time.sleep(1)
                self._chunk(trailer())
                self._end()
                return
            # generic success
            self._unary(b"")
        except BrokenPipeError:
            pass
        except Exception as exc:  # keep the service alive
            sys.stderr.write(f"ERR {path}: {exc}\n")
            try:
                self._start()
                self._chunk(trailer(13, str(exc)))
                self._end()
            except Exception:
                pass

    def do_OPTIONS(self):
        self.send_response(204)
        self.send_header("access-control-allow-origin", "*")
        self.send_header("access-control-allow-headers", "*")
        self.send_header("access-control-allow-methods", "POST,OPTIONS")
        self.send_header("content-length", "0")
        self.end_headers()


if __name__ == "__main__":
    port = int(os.environ.get("PORT", "3838"))
    srv = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"listening on {port}, hidraw={HIDRAW}", flush=True)
    srv.serve_forever()

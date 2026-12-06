#!/usr/bin/env python3
"""Overterm's egress for an agent's container (docs/architecture.md, Agent
containers, "The network").

The agent's container is on an internal Docker network: no route out, and
Docker's DNS answers only container names there. This process runs in a
second container, on that network and on Docker's default one, and is the
only way out:

- an HTTP proxy (`proxy_port`) for HTTPS_PROXY/HTTP_PROXY: CONNECT, and
  plain HTTP with an absolute URL. The name is checked against the mode —
  "internet": any host; "allowed": the allow list, ports 80 and 443 only —
  then resolved here, and only public addresses are dialled (never the
  Mac's loopback through host.docker.internal, a private range, a link-local
  or a shared one): the address checked is the address connected to.
- one forward to Overterm's bridge (`bridge_port` inside, the bridge's
  current port on host.docker.internal, read from the config at each
  connection): its token is still the bridge's check.
- the task's port block: each port published on the Mac by this container
  and forwarded to the agent's container, as publishing would.

Each refusal is one line on stdout (the container's log): `refused
<host>:<port> <why>`. The config is a JSON file Overterm writes and mounts
read-only; it is read again whenever it changes, so a new allow list or a
new bridge port applies to the next connection. Standard library only.

`--decide MODE HOST PORT ADDRESS...` prints what the proxy would do with a
request whose name resolved to those addresses, and exits: Overterm's tests
run it so, without a network.
"""

import asyncio
import ipaddress
import json
import os
import socket
import sys

PROXY_PORT = 3128
BRIDGE_PORT = 8765
ALLOWED_PORTS = (80, 443)
READ_LIMIT = 64 * 1024


def normalized(host):
    host = (host or "").strip().lower().rstrip(".")
    if host.startswith("[") and host.endswith("]"):
        host = host[1:-1]
    return host


def matches(host, pattern):
    """A name as written, `*.name` any name under it (not the name itself),
    `*` every host — the browser's agent hosts' rule (AgentHosts)."""
    pattern = normalized(pattern)
    if not pattern or not host:
        return False
    if pattern == "*":
        return True
    if pattern.startswith("*."):
        suffix = pattern[1:]
        return host.endswith(suffix) and len(host) > len(suffix)
    return host == pattern


def public(address):
    try:
        ip = ipaddress.ip_address(address.split("%")[0])
    except ValueError:
        return False
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return ip.is_global and not ip.is_multicast


def refusal(mode, allow, host, port):
    """Why a request for host:port is refused before it is resolved, or None."""
    if not host:
        return "no host"
    if not 0 < port < 65536:
        return "not a port"
    if mode == "allowed":
        if port not in ALLOWED_PORTS:
            return "port %d: only 80 and 443 for allowed hosts" % port
        if not any(matches(host, pattern) for pattern in allow):
            return "not an allowed host"
    elif mode != "internet":
        return "no network policy"
    return None


def dialable(addresses):
    """Of a name's addresses, those that may be dialled: public ones only."""
    return [a for a in addresses if public(a)]


class Config:
    def __init__(self, path):
        self.path = path
        self.stamp = None
        self.data = {}

    def get(self):
        try:
            stamp = os.stat(self.path).st_mtime_ns
        except OSError:
            return self.data
        if stamp != self.stamp:
            try:
                with open(self.path, "rb") as f:
                    self.data = json.loads(f.read(1 << 20))
                self.stamp = stamp
            except (OSError, ValueError):
                pass
        return self.data


def log(line):
    sys.stdout.write(line + "\n")
    sys.stdout.flush()


async def pipe(reader, writer):
    try:
        while True:
            data = await reader.read(READ_LIMIT)
            if not data:
                break
            writer.write(data)
            await writer.drain()
    except (ConnectionError, OSError):
        pass
    finally:
        try:
            writer.close()
        except Exception:
            pass


async def splice(a_reader, a_writer, b_reader, b_writer):
    await asyncio.gather(pipe(a_reader, b_writer), pipe(b_reader, a_writer))


async def answer(writer, status, text):
    body = (text + "\n").encode()
    writer.write(
        ("HTTP/1.1 %s\r\nContent-Type: text/plain\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % (status, len(body))).encode() + body
    )
    try:
        await writer.drain()
    finally:
        writer.close()


async def open_checked(config, host, port):
    """A connection to host:port as the policy allows it, or raises PermissionError."""
    data = config.get()
    mode = data.get("mode", "")
    why = refusal(mode, data.get("allow", []), host, port)
    if why:
        raise PermissionError(why)
    loop = asyncio.get_running_loop()
    try:
        infos = await loop.getaddrinfo(host, port, type=socket.SOCK_STREAM)
    except socket.gaierror:
        raise PermissionError("does not resolve")
    addresses = []
    for info in infos:
        if info[4][0] not in addresses:
            addresses.append(info[4][0])
    good = dialable(addresses)
    if not good:
        raise PermissionError("resolves to a local or private address (%s)" % ", ".join(addresses[:3]))
    last = None
    for address in good:
        try:
            return await asyncio.wait_for(asyncio.open_connection(address, port), 15)
        except (OSError, asyncio.TimeoutError) as error:
            last = error
    raise ConnectionError(str(last))


def split_host_port(text, default):
    text = text.strip()
    if text.startswith("["):
        end = text.find("]")
        host, rest = text[1:end], text[end + 1 :]
        port = rest[1:] if rest.startswith(":") else ""
    elif text.count(":") == 1:
        host, port = text.split(":")
    else:
        host, port = text, ""
    try:
        return normalized(host), int(port) if port else default
    except ValueError:
        return normalized(host), -1


async def proxy(config, reader, writer):
    try:
        head = await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 30)
    except Exception:
        writer.close()
        return
    lines = head.decode("latin-1").split("\r\n")
    parts = lines[0].split(" ")
    if len(parts) != 3:
        return await answer(writer, "400 Bad Request", "Overterm's egress: not a proxy request")
    method, target, version = parts
    if method.upper() == "CONNECT":
        host, port = split_host_port(target, 443)
        rest = b""
    else:
        if not target.lower().startswith("http://"):
            return await answer(writer, "400 Bad Request", "Overterm's egress: only CONNECT and http:// URLs")
        after = target[7:]
        slash = after.find("/")
        authority, path = (after, "/") if slash < 0 else (after[:slash], after[slash:])
        if "@" in authority:
            authority = authority.split("@", 1)[1]
        host, port = split_host_port(authority, 80)
        kept = [l for l in lines[1:] if l and not l.lower().startswith(("proxy-", "connection:", "keep-alive:"))]
        rest = ("\r\n".join(["%s %s %s" % (method, path, version)] + kept + ["Connection: close", "", ""])).encode("latin-1")
    try:
        upstream_reader, upstream_writer = await open_checked(config, host, port)
    except PermissionError as why:
        log("refused %s:%s %s" % (host, port, why))
        return await answer(writer, "403 Forbidden", "Overterm's egress refused %s:%s: %s" % (host, port, why))
    except Exception as error:
        return await answer(writer, "502 Bad Gateway", "Overterm's egress couldn't reach %s:%s: %s" % (host, port, error))
    if method.upper() == "CONNECT":
        writer.write(b"HTTP/1.1 200 Connection established\r\n\r\n")
        await writer.drain()
    else:
        upstream_writer.write(rest)
        await upstream_writer.drain()
    await splice(reader, writer, upstream_reader, upstream_writer)


async def forward(host_port, reader, writer):
    host, port = host_port()
    if not host or not port:
        writer.close()
        return
    try:
        upstream_reader, upstream_writer = await asyncio.wait_for(asyncio.open_connection(host, port), 10)
    except Exception:
        writer.close()
        return
    await splice(reader, writer, upstream_reader, upstream_writer)


async def main(path):
    config = Config(path)
    data = config.get()
    servers = [await asyncio.start_server(lambda r, w: proxy(config, r, w), "0.0.0.0", int(data.get("proxyPort", PROXY_PORT)))]

    def bridge():
        now = config.get()
        return now.get("bridgeHost", "host.docker.internal"), now.get("bridgePort")

    servers.append(await asyncio.start_server(lambda r, w: forward(bridge, r, w), "0.0.0.0", int(data.get("bridgeListen", BRIDGE_PORT))))
    target = data.get("target", "")
    for port in data.get("ports", []):
        servers.append(await asyncio.start_server(lambda r, w, p=int(port): forward(lambda: (target, p), r, w), "0.0.0.0", int(port)))
    log("egress ready: %s" % data.get("mode", ""))
    await asyncio.gather(*(server.serve_forever() for server in servers))


def decide(mode, host, port, addresses, allow):
    why = refusal(mode, allow, normalized(host), port)
    if why:
        return "refused " + why
    if not dialable(addresses):
        return "refused resolves to a local or private address"
    return "allowed " + ",".join(dialable(addresses))


if __name__ == "__main__":
    if len(sys.argv) >= 5 and sys.argv[1] == "--decide":
        allow = [h for h in os.environ.get("OVERTERM_EGRESS_ALLOW", "").split(",") if h]
        print(decide(sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5:], allow))
        sys.exit(0)
    if len(sys.argv) != 2:
        sys.stderr.write("usage: egress.py CONFIG\n")
        sys.exit(2)
    try:
        asyncio.run(main(sys.argv[1]))
    except KeyboardInterrupt:
        pass

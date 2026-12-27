#!/bin/bash
# Only for the disposable GitHub macOS runner. Refuse local / self-hosted runs.
set -euo pipefail
if [[ "${GITHUB_ACTIONS:-}" != true || "${RUNNER_OS:-}" != macOS || "${RUNNER_ENVIRONMENT:-}" != github-hosted ]]; then
    echo "Requires an ephemeral GitHub-hosted macOS runner." >&2
    exit 2
fi
bin="${1:?absolute path to macrdp}"
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d "$RUNNER_TEMP/bitmap-live.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT
export PKG_CONFIG_PATH="$(brew --prefix freerdp)/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
pkg-config --modversion freerdp3 winpr3
clang -std=c11 -D_DARWIN_C_SOURCE -O2 "$here/client.c" -o "$work/client" $(pkg-config --cflags --libs freerdp3 winpr3)
swiftc "$here/board.swift" -o "$work/board"
if [[ "${OBSERVE_CAPTURE:-}" == true ]]; then
    swiftc -swift-version 5 "$here/witness.swift" -o "$work/witness"
fi

# Never change TCC. Distinguish lack of screen capture on the runner from
# a client, server or pixel failure. No Accessibility permission is required.
probe=0
"$bin" --permission-probe || probe=$?
echo "Passive permission probe exit: $probe"
case $probe in
    81|83|85) ;;
    80|82|84) echo "::error::Screen Recording unavailable on this runner. No live capture attempted."; exit 3 ;;
    *) echo "::error::Unexpected probe result."; exit 1 ;;
esac

python3 - "$bin" "$work" <<'PY'
import contextlib, os, pathlib, socket, subprocess, sys, threading, time

binary, root = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])

@contextlib.contextmanager
def background(args, folder):
    proc = subprocess.Popen(args, cwd=folder, env={**os.environ, "MACRDP_HEALTHCHECK": "0"})
    try:
        yield proc
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=7)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()

def wait_for(proc, predicate):
    for _ in range(160):
        if proc.poll() is not None:
            raise RuntimeError(f"{proc.args[0]} exited {proc.returncode}")
        if predicate():
            return
        time.sleep(.125)
    raise TimeoutError(f"{proc.args[0]} did not become ready")

@contextlib.contextmanager
def client_port(port, paced, path):
    # Throttle just this synthetic session. No changes to host networking,
    # no TLS termination, no content inspection and no external connections.
    if not paced:
        yield port
        return
    bytes_per_second = 500_000
    sent = 0
    def relay(source, dest, limit):
        nonlocal sent
        try:
            while data := source.recv(4096):
                # Keep CredSSP and display activation independent of pacing.
                throttle = limit and (path / "scroll").exists()
                if throttle:
                    time.sleep(len(data) / bytes_per_second)
                dest.sendall(data)
                if throttle:
                    sent += len(data)
        except OSError:
            pass  # The client closes the socket once it sees a stable frame.
        finally:
            with contextlib.suppress(OSError):
                dest.shutdown(socket.SHUT_WR)
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        listener.settimeout(10)
        def serve():
            connection, _ = listener.accept()
            with connection, socket.create_connection(("127.0.0.1", port)) as upstream:
                for endpoint in (connection, upstream):
                    endpoint.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                uploads = threading.Thread(target=relay, args=(connection, upstream, False), daemon=True)
                uploads.start()
                relay(upstream, connection, True)
        worker = threading.Thread(target=serve, daemon=True)
        worker.start()
        yield listener.getsockname()[1]
        worker.join(timeout=2)
        print(f"4 Mbit/s downstream ceiling, {sent} encrypted bytes delivered", flush=True)
        if sent == 0:
            raise RuntimeError("the paced session received no traffic")

def test(kind, port):
    path = root / f"{port}-{kind}"
    path.mkdir()
    print(f"::group::FreeRDP legacy {kind}", flush=True)
    try:
        with background([root / "board"], path) as board:
            ready = path / "ready"
            wait_for(board, ready.exists)
            native = tuple(map(int, ready.read_text().split()))
            # Keep the product's normal display wake assertion on this hosted VM.
            args = [binary, "--bind", f"127.0.0.1:{port}", "--skip-auth",
                    "--username", "boardtest", "--password", "loopback-only", "--no-h264",
                    "--cert-dir", path / "certs", "--log-dir", path]
            if os.environ.get("FAST_CAPTURE") == "true":
                args += ["--fps", "60"]
            if kind == "native":
                width, height = native
                args += ["--no-client-resolution"]
            else:
                width, height = {"virtual": (1920, 1080), "scaled-large": (1600, 1200)}.get(kind, (1200, 590))
                args += ["--width", str(width), "--height", str(height)]
                if kind.startswith("virtual"):
                    args += ["--virtual-display", "--no-client-resolution"]
            print(f"Native {native}, target {width}x{height}, --no-h264", flush=True)
            with contextlib.ExitStack() as processes:
                if os.environ.get("OBSERVE_CAPTURE") == "true":
                    witness = processes.enter_context(background([root / "witness"], path))
                    wait_for(witness, (path / "witness-ready").exists)
                server = processes.enter_context(background(args, path))
                def listening():
                    with socket.socket() as sock:
                        sock.settimeout(.25)
                        return sock.connect_ex(("127.0.0.1", port)) == 0
                wait_for(server, listening)
                with client_port(port, kind.endswith("-paced"), path) as client:
                    subprocess.run([root / "client", str(client), str(width), str(height)],
                                   cwd=path, timeout=90, check=True)
                if board.poll() is not None or not (path / "idle").exists():
                    raise RuntimeError("fixture did not reach the static final frame")
        log = (path / "macrdp.log").read_text(errors="replace")
        if "video codec: legacy bitmap path" not in log:
            raise RuntimeError("server did not confirm the legacy bitmap path")
        scaled = "SCK scales the capture" in log or "configured size != native points or backing" in log
        if scaled and (os.environ.get("PAIRED") == "true" or binary.name == "stock-main"):
            expected = "configured size != native points or backing" if binary.name in ("stock-main","main-macrdp") else "SCK scales the capture"
            if expected not in log:
                raise RuntimeError("binary did not identify the expected scaling policy")
        if scaled != kind.startswith("scaled"):
            raise RuntimeError("unexpected scaling mode")
    finally:
        for log in path.glob("macrdp.log*"):
            print("\n".join(log.read_text(errors="replace").splitlines()[-55:]))
        print("::endgroup::", flush=True)

failed = []
cases = ("scaled", "native", "virtual", "virtual-ios-1x", "scaled-large")
if os.environ.get("MIRROR_ONLY") == "true":
    cases = ("scaled", "native", "scaled-large")
if os.environ.get("PACED_CASES") == "true":
    cases = ("scaled-paced", "virtual-ios-1x-paced")
if os.environ.get("PAIRED") == "true":
    upstream = pathlib.Path(os.environ["UPSTREAM_BIN"])
    candidate = binary
    offset = 0
    for kind in ("scaled", "scaled-large", "native"):
        for i, binary in enumerate((upstream, candidate, candidate, upstream)):
            os.environ["PULSE"] = "true" if i >= 2 else "false"
            label = f"{kind} {'main' if binary == upstream else '391'} pulse={os.environ['PULSE']}"
            print("RUN", label, flush=True)
            try:
                test(kind, 3395 + offset)
            except Exception as exc:
                print(f"::warning::{label}: {exc}", flush=True)
                failed.append(label)
            offset += 1
    cases = ()
for offset, kind in enumerate(cases):
    try:
        test(kind, 3395 + offset)
    except Exception as exc:
        print(f"::error::{kind}: {exc}", flush=True)
        failed.append(kind)
if failed:
    sys.exit(f"Failed live bitmap cases: {failed}")
PY
